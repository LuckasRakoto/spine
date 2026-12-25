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
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant, SystemTime};

mod run;
mod toolchain;

use run::run_pipeline;
use toolchain::PATH_SEP;

pub(crate) use toolchain::Toolchain;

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
    /// The project's sources being compiled, as they were at the start.
    pub sources: HashMap<PathBuf, String>,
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
        Self { rx, cancel, started: Instant::now(), sources: HashMap::new() }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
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

#[cfg(all(test, unix))]
mod pipeline_tests;
#[cfg(test)]
mod tests;
