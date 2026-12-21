//! Running a build: each step of the pipeline as a child process, its output
//! streamed back, and cancelling it.

use super::*;

pub(super) fn run_pipeline(req: &CompileRequest, cancel: &AtomicBool, send: &dyn Fn(CompileEvent)) -> CompileOutcome {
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

pub(super) enum RunResult {
    Exited(bool),
    Cancelled,
    Failed(String),
}

pub(super) fn run_step(step: &Step, cwd: &Path, cancel: &AtomicBool, out: &dyn Fn(String)) -> RunResult {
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

pub(super) fn forward_lines(r: impl std::io::Read, tx: Sender<String>) {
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
