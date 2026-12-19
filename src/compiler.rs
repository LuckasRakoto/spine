//! LaTeX compilation. Uses a locally installed TeX toolchain — a portable
//! `tex/` folder shipped next to the app, a system TeX Live / MacTeX / MiKTeX,
//! or Tectonic — so compiling never needs the internet.
//!
//! Pipelines:
//! * `latexmk` (preferred): handles bibtex/biber and reruns itself; then
//!   makeglossaries and latexmk again if the glossaries changed.
//! * manual: engine → bibtex/biber → engine → makeglossaries → engine (×2 if
//!   needed), each tool only when the document uses it.
//! * `tectonic`: self-contained engine, optionally restricted to its offline
//!   cache. It can't make glossaries.

use crate::logparse::{self, Diagnostic, Severity};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant, SystemTime};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Engine {
    /// latexmk if available, else the manual pipeline, else tectonic.
    #[default]
    Auto,
    Latexmk,
    Manual,
    Tectonic,
}

impl Engine {
    pub const ALL: [Engine; 4] = [Engine::Auto, Engine::Latexmk, Engine::Manual, Engine::Tectonic];
    pub fn label(self) -> &'static str {
        match self {
            Engine::Auto => "Automatic",
            Engine::Latexmk => "latexmk",
            Engine::Manual => "Engine + BibTeX/Biber",
            Engine::Tectonic => "Tectonic",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[allow(clippy::enum_variant_names)] // names mirror the TeX programs
pub enum TexFlavor {
    #[default]
    PdfLatex,
    XeLatex,
    LuaLatex,
}

impl TexFlavor {
    pub const ALL: [TexFlavor; 3] = [TexFlavor::PdfLatex, TexFlavor::XeLatex, TexFlavor::LuaLatex];
    pub fn program(self) -> &'static str {
        match self {
            TexFlavor::PdfLatex => "pdflatex",
            TexFlavor::XeLatex => "xelatex",
            TexFlavor::LuaLatex => "lualatex",
        }
    }
    fn latexmk_flag(self) -> &'static str {
        match self {
            TexFlavor::PdfLatex => "-pdf",
            TexFlavor::XeLatex => "-pdfxe",
            TexFlavor::LuaLatex => "-pdflua",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CompileSettings {
    pub engine: Engine,
    pub flavor: TexFlavor,
    /// Extra directory to look for TeX binaries in (searched first).
    pub custom_bin_dir: Option<PathBuf>,
    pub shell_escape: bool,
    /// Pass `--only-cached` to tectonic so it never tries the network.
    pub tectonic_offline: bool,
    /// Output directory relative to the workspace root.
    pub out_dir: String,
}

impl Default for CompileSettings {
    fn default() -> Self {
        Self {
            engine: Engine::Auto,
            flavor: TexFlavor::PdfLatex,
            custom_bin_dir: None,
            shell_escape: false,
            tectonic_offline: true,
            out_dir: "build".into(),
        }
    }
}

// ---------------------------------------------------------------------------
// Toolchain discovery
// ---------------------------------------------------------------------------

#[cfg(windows)]
const EXE_SUFFIX: &str = ".exe";
#[cfg(not(windows))]
const EXE_SUFFIX: &str = "";

#[cfg(windows)]
const PATH_SEP: &str = ";";
#[cfg(not(windows))]
const PATH_SEP: &str = ":";

/// Directories that may hold TeX binaries, most specific first.
pub fn candidate_bin_dirs(custom: Option<&Path>, exe_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(c) = custom {
        dirs.push(c.to_path_buf());
    }
    // Portable layouts: <app>/tex/bin[/<platform>], also for a macOS bundle
    // (Contents/MacOS/../Resources and the folder that contains the .app).
    if let Some(exe_dir) = exe_dir {
        let mut bases = vec![exe_dir.to_path_buf()];
        let mut cur = exe_dir;
        for _ in 0..3 {
            if let Some(p) = cur.parent() {
                bases.push(p.to_path_buf());
                cur = p;
            }
        }
        if let Some(contents) = exe_dir.parent() {
            bases.insert(1, contents.join("Resources"));
        }
        for base in bases {
            for sub in ["tex/bin", "texlive/bin", "tinytex/bin", "TinyTeX/bin", "tectonic"] {
                let d = base.join(sub);
                push_with_platform_subdirs(&mut dirs, &d);
            }
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    // GUI apps on macOS don't get the shell PATH: add well-known locations.
    let home = dirs::home_dir();
    #[cfg(target_os = "macos")]
    {
        dirs.push("/Library/TeX/texbin".into());
        dirs.push("/opt/homebrew/bin".into());
        dirs.push("/usr/local/bin".into());
        if let Some(h) = &home {
            push_with_platform_subdirs(&mut dirs, &h.join("Library/TinyTeX/bin"));
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        dirs.push("/usr/bin".into());
        dirs.push("/usr/local/bin".into());
        if let Some(h) = &home {
            push_with_platform_subdirs(&mut dirs, &h.join(".TinyTeX/bin"));
        }
    }
    #[cfg(windows)]
    {
        if let Some(local) = dirs::data_local_dir() {
            dirs.push(local.join("Programs/MiKTeX/miktex/bin/x64"));
        }
        dirs.push("C:/Program Files/MiKTeX/miktex/bin/x64".into());
        if let Some(appdata) = dirs::data_dir() {
            push_with_platform_subdirs(&mut dirs, &appdata.join("TinyTeX/bin"));
        }
        push_texlive_years(&mut dirs, Path::new("C:/texlive"));
    }
    #[cfg(unix)]
    push_texlive_years(&mut dirs, Path::new("/usr/local/texlive"));
    let _ = &home;
    let mut seen = std::collections::HashSet::new();
    dirs.retain(|d| seen.insert(d.clone()));
    dirs
}

/// Add `dir` and each `dir/<platform>` subdirectory (TeX Live layout).
fn push_with_platform_subdirs(dirs: &mut Vec<PathBuf>, dir: &Path) {
    dirs.push(dir.to_path_buf());
    if let Ok(rd) = std::fs::read_dir(dir) {
        let mut subs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        subs.sort();
        dirs.extend(subs);
    }
}

/// `/usr/local/texlive/<year>/bin/<platform>`, newest year first.
fn push_texlive_years(dirs: &mut Vec<PathBuf>, base: &Path) {
    if let Ok(rd) = std::fs::read_dir(base) {
        let mut years: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.join("bin").is_dir()).collect();
        years.sort();
        for y in years.into_iter().rev() {
            push_with_platform_subdirs(dirs, &y.join("bin"));
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Toolchain {
    pub dirs: Vec<PathBuf>,
}

impl Toolchain {
    pub fn discover(custom: Option<&Path>) -> Self {
        let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
        Self { dirs: candidate_bin_dirs(custom, exe_dir.as_deref()) }
    }

    pub fn find(&self, program: &str) -> Option<PathBuf> {
        let name = format!("{program}{EXE_SUFFIX}");
        self.dirs.iter().map(|d| d.join(&name)).find(|p| is_executable(p))
    }
}

fn is_executable(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        p.metadata().map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        p.is_file()
    }
}

/// What will actually run for the given settings.
#[derive(Debug, Clone, PartialEq)]
pub enum ResolvedPipeline {
    Latexmk { latexmk: PathBuf },
    Manual { engine: PathBuf, bibtex: Option<PathBuf>, biber: Option<PathBuf> },
    Tectonic { tectonic: PathBuf },
}

impl ResolvedPipeline {
    pub fn describe(&self) -> String {
        match self {
            ResolvedPipeline::Latexmk { latexmk } => format!("latexmk ({})", latexmk.display()),
            ResolvedPipeline::Manual { engine, .. } => format!("{} + BibTeX/Biber", engine.display()),
            ResolvedPipeline::Tectonic { tectonic } => format!("tectonic ({})", tectonic.display()),
        }
    }
}

pub fn resolve(settings: &CompileSettings, tc: &Toolchain) -> Result<ResolvedPipeline, String> {
    let manual = || {
        tc.find(settings.flavor.program()).map(|engine| ResolvedPipeline::Manual {
            engine,
            bibtex: tc.find("bibtex"),
            biber: tc.find("biber"),
        })
    };
    let latexmk = || {
        // latexmk also needs the engine itself.
        tc.find("latexmk")
            .filter(|_| tc.find(settings.flavor.program()).is_some())
            .map(|latexmk| ResolvedPipeline::Latexmk { latexmk })
    };
    let tectonic = || tc.find("tectonic").map(|tectonic| ResolvedPipeline::Tectonic { tectonic });
    let found = match settings.engine {
        Engine::Auto => latexmk().or_else(manual).or_else(tectonic),
        Engine::Latexmk => latexmk(),
        Engine::Manual => manual(),
        Engine::Tectonic => tectonic(),
    };
    found.ok_or_else(|| {
        format!(
            "No TeX toolchain found for '{}' ({}). Install TeX Live/MacTeX/MiKTeX or TinyTeX, \
             put a portable TeX distribution in a 'tex' folder next to the app, or set the \
             binary folder in Settings.",
            settings.engine.label(),
            settings.flavor.program()
        )
    })
}

// ---------------------------------------------------------------------------
// Command construction
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub program: PathBuf,
    pub args: Vec<String>,
}

pub fn engine_args(settings: &CompileSettings, main: &str) -> Vec<String> {
    let mut a = vec![
        "-interaction=nonstopmode".to_string(),
        "-file-line-error".into(),
        "-synctex=1".into(),
        format!("-output-directory={}", settings.out_dir),
    ];
    if settings.shell_escape {
        a.push("-shell-escape".into());
    }
    a.push(main.to_string());
    a
}

pub fn latexmk_args(settings: &CompileSettings, main: &str) -> Vec<String> {
    let mut a = vec![
        settings.flavor.latexmk_flag().to_string(),
        "-interaction=nonstopmode".into(),
        "-file-line-error".into(),
        "-synctex=1".into(),
        format!("-outdir={}", settings.out_dir),
    ];
    if settings.shell_escape {
        a.push("-shell-escape".into());
    }
    a.push(main.to_string());
    a
}

pub fn tectonic_args(settings: &CompileSettings, main: &str) -> Vec<String> {
    let mut a = vec![
        "-X".to_string(),
        "compile".into(),
        main.to_string(),
        "--outdir".into(),
        settings.out_dir.clone(),
        "--synctex".into(),
        "--keep-logs".into(),
        "--keep-intermediates".into(),
    ];
    if settings.tectonic_offline {
        a.push("--only-cached".into());
    }
    if settings.shell_escape {
        a.extend(["-Z".into(), "shell-escape".into()]);
    }
    a
}

/// Which bibliography tool the aux/bcf files ask for.
#[derive(Debug, PartialEq, Eq)]
pub enum BibTool {
    None,
    Bibtex,
    Biber,
}

pub fn detect_bib_tool(out_dir: &Path, stem: &str) -> BibTool {
    if out_dir.join(format!("{stem}.bcf")).is_file() {
        return BibTool::Biber;
    }
    match std::fs::read_to_string(out_dir.join(format!("{stem}.aux"))) {
        Ok(aux) if aux.contains("\\bibdata") => BibTool::Bibtex,
        _ => BibTool::None,
    }
}

/// What the document's glossaries (the `glossaries` package) need after a
/// LaTeX run, read from the `.aux`.
#[derive(Debug, PartialEq, Eq)]
pub enum GlossaryTool {
    None,
    /// `\makeglossaries`: makeglossaries (makeindex or xindy) turns each
    /// glossary's input file (`.glo`, `.acn`…) into what `\printglossaries`
    /// reads (`.gls`, `.acr`…).
    Makeglossaries { inputs: Vec<String>, outputs: Vec<String> },
    /// glossaries-extra's `record` option: bib2gls, which Spine doesn't run.
    Bib2gls,
}

pub fn detect_glossaries(out_dir: &Path, stem: &str) -> GlossaryTool {
    let Ok(aux) = std::fs::read_to_string(out_dir.join(format!("{stem}.aux"))) else { return GlossaryTool::None };
    if aux.contains("\\glsxtr@resource") {
        return GlossaryTool::Bib2gls;
    }
    // \makenoidxglossaries sorts in LaTeX itself and writes no style file.
    if !aux.contains("\\@istfilename") {
        return GlossaryTool::None;
    }
    // \@newglossary{name}{log ext}{output ext}{input ext}
    let (mut inputs, mut outputs) = (Vec::new(), Vec::new());
    for line in aux.lines().filter_map(|l| l.trim().strip_prefix("\\@newglossary{")) {
        let parts: Vec<&str> = line.split("}{").map(|p| p.trim_end_matches('}')).collect();
        if let [_, _, out, input, ..] = parts[..] {
            outputs.push(out.to_string());
            inputs.push(input.to_string());
        }
    }
    if inputs.is_empty() { GlossaryTool::None } else { GlossaryTool::Makeglossaries { inputs, outputs } }
}

/// Where the glossary entries makeglossaries last sorted are kept, to tell
/// whether it has to run again (LaTeX rewrites the input files every run).
fn glossary_record(out_dir: &Path, stem: &str) -> PathBuf {
    out_dir.join(format!("{stem}.spine-glossaries"))
}

fn glossary_entries(out_dir: &Path, stem: &str, inputs: &[String]) -> String {
    inputs.iter().map(|ext| std::fs::read_to_string(out_dir.join(format!("{stem}.{ext}"))).unwrap_or_default()).collect::<Vec<_>>().join("\u{0}")
}

/// Whether makeglossaries has to run: an output is missing, or the entries
/// changed since it last ran.
pub fn glossaries_stale(out_dir: &Path, stem: &str, inputs: &[String], outputs: &[String]) -> bool {
    if outputs.iter().any(|ext| !out_dir.join(format!("{stem}.{ext}")).is_file()) {
        return true;
    }
    std::fs::read_to_string(glossary_record(out_dir, stem)).ok() != Some(glossary_entries(out_dir, stem, inputs))
}

fn record_glossaries(out_dir: &Path, stem: &str, inputs: &[String]) {
    let _ = std::fs::write(glossary_record(out_dir, stem), glossary_entries(out_dir, stem, inputs));
}

/// Create `out/<dir>` for every source sub-directory so `\include{dir/file}`
/// can write its `.aux` when an output directory is used.
pub fn mirror_source_dirs(root: &Path, out_rel: &str) -> std::io::Result<()> {
    let out = root.join(out_rel);
    std::fs::create_dir_all(&out)?;
    fn walk(dir: &Path, root: &Path, out: &Path, depth: usize) -> std::io::Result<()> {
        if depth > 5 {
            return Ok(());
        }
        for e in std::fs::read_dir(dir)?.flatten() {
            let p = e.path();
            let name = e.file_name();
            let name = name.to_string_lossy();
            if !p.is_dir() || name.starts_with('.') || p == out || name == "papers" || name == "node_modules" {
                continue;
            }
            if let Ok(rel) = p.strip_prefix(root) {
                std::fs::create_dir_all(out.join(rel))?;
            }
            walk(&p, root, out, depth + 1)?;
        }
        Ok(())
    }
    walk(root, root, &out, 0)
}

// ---------------------------------------------------------------------------
// Running
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct CompileRequest {
    pub root: PathBuf,
    /// Main file relative to root, e.g. `main.tex`.
    pub main: String,
    pub settings: CompileSettings,
    pub pipeline: ResolvedPipeline,
    /// makeglossaries and/or makeglossaries-lite, tried in this order for a
    /// document with glossaries.
    pub glossary_tools: Vec<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct CompileOutcome {
    pub success: bool,
    pub cancelled: bool,
    /// The PDF if it was (re)generated by this run.
    pub pdf: Option<PathBuf>,
    pub synctex: Option<PathBuf>,
    pub diagnostics: Vec<Diagnostic>,
    pub duration: Duration,
    pub summary: String,
}

pub enum CompileEvent {
    Output(String),
    Finished(CompileOutcome),
}

pub struct CompileJob {
    pub rx: Receiver<CompileEvent>,
    cancel: Arc<AtomicBool>,
    pub started: Instant,
}

impl CompileJob {
    /// Start compiling in a background thread; `notify` is called whenever an
    /// event is available (used to wake the UI).
    pub fn start(req: CompileRequest, notify: impl Fn() + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let c = cancel.clone();
        std::thread::Builder::new()
            .name("latex-compile".into())
            .spawn(move || {
                let send = move |ev: CompileEvent| {
                    let _ = tx.send(ev);
                    notify();
                };
                let outcome = run_pipeline(&req, &c, &send);
                send(CompileEvent::Finished(outcome));
            })
            .expect("spawn compile thread");
        Self { rx, cancel, started: Instant::now() }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }
}

fn run_pipeline(req: &CompileRequest, cancel: &AtomicBool, send: &dyn Fn(CompileEvent)) -> CompileOutcome {
    let start = Instant::now();
    let started_at = SystemTime::now();
    let stem = Path::new(&req.main).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "main".into());
    let out_dir = req.root.join(&req.settings.out_dir);
    let log_path = out_dir.join(format!("{stem}.log"));
    let pdf_path = out_dir.join(format!("{stem}.pdf"));
    let synctex_path = out_dir.join(format!("{stem}.synctex.gz"));
    let out = |s: String| send(CompileEvent::Output(s));
    log::info!("compile {} in {} with {}", req.main, req.root.display(), req.pipeline.describe());

    if let Err(e) = mirror_source_dirs(&req.root, &req.settings.out_dir) {
        log::warn!("could not prepare the output directory {}: {e}", out_dir.display());
        out(format!("warning: could not prepare output directory: {e}"));
    }

    let mut ok = true;
    let mut cancelled = false;
    let run_in = |step: Step, cwd: &Path| -> Result<bool, ()> {
        out(format!("$ {} {}", step.program.display(), step.args.join(" ")));
        log::debug!("run {} {} in {}", step.program.display(), step.args.join(" "), cwd.display());
        let t = Instant::now();
        match run_step(&step, cwd, cancel, &out) {
            RunResult::Exited(success) => {
                let ms = t.elapsed().as_millis();
                if success {
                    log::debug!("{} succeeded in {ms} ms", step.program.display());
                } else {
                    log::info!("{} exited with an error after {ms} ms", step.program.display());
                }
                Ok(success)
            }
            RunResult::Cancelled => Err(()),
            RunResult::Failed(e) => {
                log::error!("{e}");
                out(format!("error: {e}"));
                Ok(false)
            }
        }
    };
    let run = |step: Step| run_in(step, &req.root);
    // Glossaries: makeglossaries, in the output folder where the files are,
    // when the entries changed. The first tool that works is used
    // (makeglossaries needs Perl; makeglossaries-lite only TeX's Lua).
    // Returns whether it ran, so LaTeX runs again to print them.
    let glossaries = || -> Result<bool, ()> {
        let GlossaryTool::Makeglossaries { inputs, outputs } = detect_glossaries(&out_dir, &stem) else { return Ok(false) };
        if !glossaries_stale(&out_dir, &stem, &inputs, &outputs) {
            return Ok(false);
        }
        if req.glossary_tools.is_empty() {
            log::warn!("the document has glossaries but makeglossaries was not found");
            out("warning: the document has glossaries (\\makeglossaries) but makeglossaries was not found: install it with your TeX distribution".into());
            return Ok(false);
        }
        for tool in &req.glossary_tools {
            if run_in(Step { program: tool.clone(), args: vec![stem.clone()] }, &out_dir)? {
                record_glossaries(&out_dir, &stem, &inputs);
                return Ok(true);
            }
        }
        out("warning: makeglossaries failed: the glossaries may be out of date (see above)".into());
        Ok(false)
    };
    let bib2gls_warning = || {
        if detect_glossaries(&out_dir, &stem) == GlossaryTool::Bib2gls {
            out("warning: the glossaries use bib2gls (glossaries-extra's record option), which Spine doesn't run: run bib2gls yourself, or use \\makeglossaries".into());
        }
    };

    let result: Result<(), ()> = (|| {
        match &req.pipeline {
            ResolvedPipeline::Latexmk { latexmk } => {
                let step = Step { program: latexmk.clone(), args: latexmk_args(&req.settings, &req.main) };
                ok = run(step.clone())?;
                // latexmk doesn't make glossaries by itself (without rules in a
                // latexmkrc); it reruns LaTeX as needed once they're made. Page
                // numbers can move once they're printed: then once more.
                for _ in 0..2 {
                    if !glossaries()? {
                        break;
                    }
                    ok = run(step.clone())?;
                }
                bib2gls_warning();
            }
            ResolvedPipeline::Tectonic { tectonic } => {
                ok = run(Step { program: tectonic.clone(), args: tectonic_args(&req.settings, &req.main) })?;
                if detect_glossaries(&out_dir, &stem) != GlossaryTool::None {
                    out("warning: Tectonic doesn't make glossaries: choose latexmk or pdfLaTeX in Settings > Compiler to print them".into());
                }
            }
            ResolvedPipeline::Manual { engine, bibtex, biber } => {
                let engine_step = Step { program: engine.clone(), args: engine_args(&req.settings, &req.main) };
                ok = run(engine_step.clone())?;
                let mut reruns = 0;
                let bib_tool = detect_bib_tool(&out_dir, &stem);
                let bib_step = match (&bib_tool, bibtex, biber) {
                    (BibTool::Bibtex, Some(b), _) => Some(Step {
                        program: b.clone(),
                        args: vec![format!("{}/{stem}", req.settings.out_dir)],
                    }),
                    (BibTool::Biber, _, Some(b)) => Some(Step {
                        program: b.clone(),
                        args: vec![format!("--output-directory={}", req.settings.out_dir), stem.clone()],
                    }),
                    (BibTool::None, _, _) => None,
                    _ => {
                        log::warn!("the document needs {bib_tool:?} but it was not found");
                        out(format!("warning: the document needs {bib_tool:?} but it was not found"));
                        None
                    }
                };
                if let Some(step) = bib_step {
                    // bibtex exits non-zero on warnings; don't treat that as fatal.
                    run(step)?;
                    ok = run(engine_step.clone())?;
                    reruns += 1;
                }
                if glossaries()? {
                    ok = run(engine_step.clone())?;
                    reruns += 1;
                }
                while reruns < 3 && std::fs::read_to_string(&log_path).map(|l| logparse::needs_rerun(&l)).unwrap_or(false) {
                    ok = run(engine_step.clone())?;
                    reruns += 1;
                }
                // Page numbers can move once the glossaries are printed.
                if glossaries()? {
                    ok = run(engine_step.clone())?;
                }
                bib2gls_warning();
            }
        }
        Ok(())
    })();
    if result.is_err() {
        log::info!("compile cancelled");
        cancelled = true;
        out("Compilation cancelled.".into());
    }

    let diagnostics = std::fs::read_to_string(&log_path).map(|l| logparse::parse_log(&l)).unwrap_or_default();
    let fresh = |p: &Path| p.metadata().and_then(|m| m.modified()).map(|t| t >= started_at).unwrap_or(false);
    let pdf = fresh(&pdf_path).then(|| pdf_path.clone());
    let synctex = synctex_path.is_file().then_some(synctex_path);
    let errors = diagnostics.iter().filter(|d| d.severity == Severity::Error).count();
    let warnings = diagnostics.iter().filter(|d| d.severity == Severity::Warning).count();
    let success = ok && !cancelled && errors == 0 && pdf.is_some();
    let duration = start.elapsed();
    let summary = if cancelled {
        "Cancelled".to_string()
    } else if success {
        format!("Compiled in {:.1}s · {warnings} warning(s)", duration.as_secs_f32())
    } else if pdf.is_some() {
        format!("Compiled with {errors} error(s), {warnings} warning(s) in {:.1}s", duration.as_secs_f32())
    } else {
        format!("Failed: {errors} error(s) — no PDF produced")
    };
    if success {
        log::info!("compile: {summary}");
    } else {
        log::warn!("compile: {summary}");
        for d in diagnostics.iter().filter(|d| d.severity == Severity::Error).take(10) {
            log::warn!("  {}:{}: {}", d.file.as_deref().unwrap_or("?"), d.line.map(|l| l.to_string()).unwrap_or_default(), d.message);
        }
    }
    CompileOutcome { success, cancelled, pdf, synctex, diagnostics, duration, summary }
}

enum RunResult {
    Exited(bool),
    Cancelled,
    Failed(String),
}

fn run_step(step: &Step, cwd: &Path, cancel: &AtomicBool, out: &dyn Fn(String)) -> RunResult {
    let mut cmd = Command::new(&step.program);
    cmd.args(&step.args).current_dir(cwd).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    // Make sibling tools (pdflatex, bibtex…) resolvable for latexmk and keep
    // log lines unwrapped for the log parser.
    if let Some(dir) = step.program.parent() {
        let old = std::env::var("PATH").unwrap_or_default();
        cmd.env("PATH", format!("{}{PATH_SEP}{old}", dir.display()));
    }
    cmd.env("max_print_line", "10000").env("error_line", "254").env("half_error_line", "238");
    cmd.env("BIBINPUTS", format!("{}{PATH_SEP}", cwd.display()));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return RunResult::Failed(format!("could not start {}: {e}", step.program.display())),
    };
    let (line_tx, line_rx): (Sender<String>, Receiver<String>) = mpsc::channel();
    let mut readers = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        let tx = line_tx.clone();
        readers.push(std::thread::spawn(move || forward_lines(stdout, tx)));
    }
    if let Some(stderr) = child.stderr.take() {
        let tx = line_tx.clone();
        readers.push(std::thread::spawn(move || forward_lines(stderr, tx)));
    }
    drop(line_tx);
    loop {
        while let Ok(l) = line_rx.try_recv() {
            out(l);
        }
        if cancel.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            return RunResult::Cancelled;
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                for r in readers {
                    let _ = r.join();
                }
                while let Ok(l) = line_rx.try_recv() {
                    out(l);
                }
                return RunResult::Exited(status.success());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(30)),
            Err(e) => return RunResult::Failed(e.to_string()),
        }
    }
}

fn forward_lines(r: impl std::io::Read, tx: Sender<String>) {
    let mut reader = BufReader::new(r);
    let mut buf = Vec::new();
    while let Ok(n) = reader.read_until(b'\n', &mut buf) {
        if n == 0 {
            break;
        }
        let line = String::from_utf8_lossy(&buf).trim_end().to_string();
        buf.clear();
        if tx.send(line).is_err() {
            break;
        }
    }
}

/// Remove the output directory.
pub fn clean(root: &Path, settings: &CompileSettings) -> std::io::Result<()> {
    let out = root.join(&settings.out_dir);
    // Refuse to delete anything that isn't strictly inside the workspace.
    let norm = crate::fsutil::normalize(&out);
    if norm == crate::fsutil::normalize(root) || !norm.starts_with(crate::fsutil::normalize(root)) {
        return Err(std::io::Error::other("output directory must be a sub-folder of the workspace"));
    }
    if out.exists() { std::fs::remove_dir_all(out) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn fake_exe(dir: &Path, name: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join(name);
        std::fs::write(&p, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    #[test]
    fn custom_and_portable_dirs_come_first() {
        let dir = tempfile::tempdir().unwrap();
        let exe_dir = dir.path().join("app");
        std::fs::create_dir_all(exe_dir.join("tex/bin/universal-darwin")).unwrap();
        let dirs = candidate_bin_dirs(Some(Path::new("/custom")), Some(&exe_dir));
        assert_eq!(dirs[0], PathBuf::from("/custom"));
        let portable = exe_dir.join("tex/bin/universal-darwin");
        let pos = dirs.iter().position(|d| *d == portable).expect("platform subdir included");
        if let Some(path_pos) = std::env::var_os("PATH")
            .and_then(|p| std::env::split_paths(&p).next())
            .and_then(|first| dirs.iter().position(|d| *d == first))
        {
            assert!(pos < path_pos, "portable TeX must win over PATH");
        }
        let unique: std::collections::HashSet<_> = dirs.iter().collect();
        assert_eq!(unique.len(), dirs.len(), "no duplicates");
    }

    #[cfg(unix)]
    #[test]
    fn resolves_pipelines_by_preference() {
        let dir = tempfile::tempdir().unwrap();
        let tc = Toolchain { dirs: vec![dir.path().to_path_buf()] };
        let s = CompileSettings::default();
        assert!(resolve(&s, &tc).is_err());

        fake_exe(dir.path(), "tectonic");
        assert!(matches!(resolve(&s, &tc), Ok(ResolvedPipeline::Tectonic { .. })));

        fake_exe(dir.path(), "pdflatex");
        fake_exe(dir.path(), "bibtex");
        match resolve(&s, &tc).unwrap() {
            ResolvedPipeline::Manual { bibtex, biber, .. } => {
                assert!(bibtex.is_some());
                assert!(biber.is_none());
            }
            other => panic!("unexpected {other:?}"),
        }
        fake_exe(dir.path(), "latexmk");
        assert!(matches!(resolve(&s, &tc), Ok(ResolvedPipeline::Latexmk { .. })));

        // Explicit choices are honoured; xelatex missing → latexmk with xelatex fails.
        let xe = CompileSettings { engine: Engine::Latexmk, flavor: TexFlavor::XeLatex, ..Default::default() };
        assert!(resolve(&xe, &tc).is_err());
        let tect = CompileSettings { engine: Engine::Tectonic, ..Default::default() };
        assert!(matches!(resolve(&tect, &tc), Ok(ResolvedPipeline::Tectonic { .. })));
    }

    #[cfg(unix)]
    #[test]
    fn non_executable_files_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("pdflatex"), "").unwrap();
        let tc = Toolchain { dirs: vec![dir.path().to_path_buf()] };
        assert!(tc.find("pdflatex").is_none());
    }

    #[test]
    fn command_lines() {
        let s = CompileSettings { shell_escape: true, ..Default::default() };
        assert_eq!(
            engine_args(&s, "main.tex"),
            vec!["-interaction=nonstopmode", "-file-line-error", "-synctex=1", "-output-directory=build", "-shell-escape", "main.tex"]
        );
        let l = latexmk_args(&CompileSettings { flavor: TexFlavor::LuaLatex, ..Default::default() }, "thesis.tex");
        assert_eq!(l[0], "-pdflua");
        assert!(l.contains(&"-outdir=build".to_string()));
        assert_eq!(l.last().unwrap(), "thesis.tex");
        let t = tectonic_args(&CompileSettings::default(), "main.tex");
        assert!(t.contains(&"--only-cached".to_string()));
        assert!(t.contains(&"--synctex".to_string()));
    }

    #[test]
    fn bib_tool_detection() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(detect_bib_tool(dir.path(), "main"), BibTool::None);
        std::fs::write(dir.path().join("main.aux"), "\\relax\n\\bibdata{references}\n").unwrap();
        assert_eq!(detect_bib_tool(dir.path(), "main"), BibTool::Bibtex);
        std::fs::write(dir.path().join("main.bcf"), "<xml/>").unwrap();
        assert_eq!(detect_bib_tool(dir.path(), "main"), BibTool::Biber);
    }

    #[test]
    fn mirrors_source_directories() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("chapters/part1")).unwrap();
        std::fs::create_dir_all(dir.path().join(".spine")).unwrap();
        std::fs::create_dir_all(dir.path().join("papers")).unwrap();
        mirror_source_dirs(dir.path(), "build").unwrap();
        assert!(dir.path().join("build/chapters/part1").is_dir());
        assert!(!dir.path().join("build/.spine").exists());
        assert!(!dir.path().join("build/papers").exists());
        assert!(!dir.path().join("build/build").exists());
    }

    #[test]
    fn clean_refuses_paths_outside_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let bad = CompileSettings { out_dir: "..".into(), ..Default::default() };
        assert!(clean(dir.path(), &bad).is_err());
        let root_itself = CompileSettings { out_dir: ".".into(), ..Default::default() };
        assert!(clean(dir.path(), &root_itself).is_err());
        std::fs::create_dir_all(dir.path().join("build/x")).unwrap();
        clean(dir.path(), &CompileSettings::default()).unwrap();
        assert!(!dir.path().join("build").exists());
    }

    #[test]
    fn glossaries_are_read_from_the_aux() {
        let dir = tempfile::tempdir().unwrap();
        let aux = |s: &str| std::fs::write(dir.path().join("main.aux"), s).unwrap();
        assert_eq!(detect_glossaries(dir.path(), "main"), GlossaryTool::None, "no .aux yet");
        aux("\\relax\n\\providecommand\\@newglossary[4]{}\n\\@newglossary{main}{glg}{gls}{glo}\n\\@newglossary{acronym}{alg}{acr}{acn}\n\\providecommand\\@istfilename[1]{}\n\\@istfilename{main.ist}\n");
        assert_eq!(
            detect_glossaries(dir.path(), "main"),
            GlossaryTool::Makeglossaries { inputs: vec!["glo".into(), "acn".into()], outputs: vec!["gls".into(), "acr".into()] }
        );
        // \makenoidxglossaries: LaTeX sorts them itself.
        aux("\\relax\n\\@newglossary{main}{glg}{gls}{glo}\n");
        assert_eq!(detect_glossaries(dir.path(), "main"), GlossaryTool::None);
        aux("\\relax\n\\glsxtr@resource{src={terms}}{main}\n");
        assert_eq!(detect_glossaries(dir.path(), "main"), GlossaryTool::Bib2gls);
        aux("\\relax\n\\bibdata{references}\n");
        assert_eq!(detect_glossaries(dir.path(), "main"), GlossaryTool::None);
    }

    #[test]
    fn glossaries_are_remade_only_when_the_entries_change() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let (inputs, outputs) = (vec!["glo".to_string()], vec!["gls".to_string()]);
        std::fs::write(d.join("main.glo"), "\\glossentry{latex}{1}\n").unwrap();
        assert!(glossaries_stale(d, "main", &inputs, &outputs), "never made");
        std::fs::write(d.join("main.gls"), "sorted").unwrap();
        assert!(glossaries_stale(d, "main", &inputs, &outputs), "made by someone else: no record of what");
        record_glossaries(d, "main", &inputs);
        assert!(!glossaries_stale(d, "main", &inputs, &outputs));
        std::fs::write(d.join("main.glo"), "\\glossentry{latex}{1}\n\\glossentry{pdf}{2}\n").unwrap();
        assert!(glossaries_stale(d, "main", &inputs, &outputs), "a new entry");
        record_glossaries(d, "main", &inputs);
        std::fs::remove_file(d.join("main.gls")).unwrap();
        assert!(glossaries_stale(d, "main", &inputs, &outputs), "output deleted (Clean)");
    }

    /// End-to-end: a document with a glossary and acronyms gets them printed,
    /// with latexmk and with the manual pipeline, if TeX and makeglossaries
    /// are installed; skipped otherwise.
    #[test]
    fn prints_glossaries_when_tex_is_available() {
        let tc = Toolchain::discover(None);
        let tools: Vec<PathBuf> = ["makeglossaries", "makeglossaries-lite"].into_iter().filter_map(|t| tc.find(t)).collect();
        if tools.is_empty() {
            eprintln!("skipping: makeglossaries not installed");
            return;
        }
        for engine in [Engine::Latexmk, Engine::Manual] {
            let settings = CompileSettings { engine, ..Default::default() };
            let Ok(pipeline) = resolve(&settings, &tc) else {
                eprintln!("skipping {engine:?}: not installed");
                continue;
            };
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            std::fs::write(
                root.join("main.tex"),
                "\\documentclass{article}\n\\usepackage[acronym]{glossaries}\n\\makeglossaries\n\\newglossaryentry{latex}{name=LaTeX,description={A typesetting system}}\n\\newacronym{pdf}{PDF}{Portable Document Format}\n\\begin{document}\n\\gls{latex} makes a \\gls{pdf}.\n\\printglossaries\n\\end{document}\n",
            )
            .unwrap();
            let compile = || {
                let req = CompileRequest { root: root.to_path_buf(), main: "main.tex".into(), settings: settings.clone(), pipeline: pipeline.clone(), glossary_tools: tools.clone() };
                let job = CompileJob::start(req, || {});
                let mut log = Vec::new();
                loop {
                    match job.rx.recv_timeout(Duration::from_secs(120)).expect("compile timed out") {
                        CompileEvent::Finished(o) => break (o, log),
                        CompileEvent::Output(l) => log.push(l),
                    }
                }
            };
            let (outcome, log) = compile();
            assert!(outcome.success, "{engine:?}: {}", outcome.summary);
            let gls = std::fs::read_to_string(root.join("build/main.gls")).unwrap();
            assert!(gls.contains("latex"), "{engine:?}: the glossary was sorted");
            assert!(std::fs::read_to_string(root.join("build/main.acr")).unwrap().contains("pdf"), "{engine:?}: the acronyms too");
            let tex_log = std::fs::read_to_string(root.join("build/main.log")).unwrap();
            assert!(!tex_log.contains("No file main.gls") && !tex_log.contains("No file main.acr"), "{engine:?}: printed in the last run");
            assert!(log.iter().any(|l| l.contains("makeglossaries")), "{engine:?}");
            // An edit that leaves the glossary as it was: makeglossaries isn't run again.
            let tex = std::fs::read_to_string(root.join("main.tex")).unwrap();
            std::fs::write(root.join("main.tex"), tex.replace("makes a", "typesets a")).unwrap();
            let (outcome, log) = compile();
            assert!(outcome.success, "{engine:?} again: {} {log:#?}", outcome.summary);
            assert!(!log.iter().any(|l| l.starts_with('$') && l.contains("makeglossaries")), "{engine:?}: {log:?}");
        }
    }

    /// End-to-end: compiles a real document with citations if a TeX toolchain
    /// is installed; skipped otherwise.
    #[test]
    fn compiles_real_document_when_tex_is_available() {
        let tc = Toolchain::discover(None);
        let settings = CompileSettings::default();
        let Ok(pipeline) = resolve(&settings, &tc) else {
            eprintln!("skipping: no TeX toolchain installed");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("chapters")).unwrap();
        std::fs::write(
            root.join("main.tex"),
            "\\documentclass{report}\n\\begin{document}\n\\include{chapters/one}\n\\bibliographystyle{plain}\n\\bibliography{references}\n\\end{document}\n",
        )
        .unwrap();
        std::fs::write(root.join("chapters/one.tex"), "\\chapter{One}\nAs shown by \\cite{knuth84}.\n").unwrap();
        std::fs::write(
            root.join("references.bib"),
            "@book{knuth84, author={Donald Knuth}, title={The TeXbook}, publisher={Addison-Wesley}, year={1984}}\n",
        )
        .unwrap();
        let req = CompileRequest { root: root.to_path_buf(), main: "main.tex".into(), settings, pipeline, glossary_tools: Vec::new() };
        let job = CompileJob::start(req, || {});
        let outcome = loop {
            match job.rx.recv_timeout(Duration::from_secs(120)).expect("compile timed out") {
                CompileEvent::Finished(o) => break o,
                CompileEvent::Output(_) => {}
            }
        };
        assert!(outcome.success, "{}: {:?}", outcome.summary, outcome.diagnostics);
        assert!(outcome.pdf.is_some());
        assert!(outcome.synctex.is_some());
        let bbl = std::fs::read_to_string(root.join("build/main.bbl")).unwrap();
        assert!(bbl.contains("knuth84"), "bibliography was processed");
        assert!(
            !outcome.diagnostics.iter().any(|d| d.message.contains("undefined")),
            "citations resolved: {:?}",
            outcome.diagnostics
        );
    }
}
