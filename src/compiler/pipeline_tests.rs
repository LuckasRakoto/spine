//! The build pipelines run against fake TeX tools (shell scripts), so the
//! steps, reruns, errors and cancelling are tested without TeX installed.

use super::*;
use std::os::unix::fs::PermissionsExt;

/// A shell script named `name` in `dir` running `body`.
fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

/// Compile `main.tex` in `root` with `pipeline`; the output lines and the outcome.
fn compile(root: &Path, pipeline: ResolvedPipeline) -> (Vec<String>, CompileOutcome) {
    std::fs::write(root.join("main.tex"), "\\documentclass{article}\\begin{document}Hi\\end{document}\n").unwrap();
    let req = CompileRequest { root: root.to_path_buf(), main: "main.tex".into(), settings: CompileSettings::default(), pipeline, glossary_tools: Vec::new() };
    let job = CompileJob::start(req, || {});
    let mut lines = Vec::new();
    loop {
        match job.rx.recv_timeout(Duration::from_secs(30)).expect("compile timed out") {
            CompileEvent::Finished(o) => return (lines, o),
            CompileEvent::Output(l) => lines.push(l),
        }
    }
}

/// An engine that writes the log, aux and PDF to the output folder (its
/// fourth argument is `-output-directory=…`), asking for one rerun.
const ENGINE: &str = r#"out="${4#-output-directory=}"
n=$(cat "$out/runs" 2>/dev/null || echo 0); n=$((n+1)); echo $n > "$out/runs"
echo "This is fakeTeX, run $n"
printf '\\bibdata{references}\n' > "$out/main.aux"
if [ $n -eq 1 ]; then echo 'LaTeX Warning: Label(s) may have changed. Rerun to get cross-references right.' > "$out/main.log"; else echo 'Output written on main.pdf' > "$out/main.log"; fi
echo '%PDF-1.4' > "$out/main.pdf""#;

#[test]
fn manual_pipeline_runs_bibtex_and_reruns() {
    let dir = tempfile::tempdir().unwrap();
    let (bin, root) = (dir.path().join("bin"), dir.path().join("thesis"));
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(&root).unwrap();
    let engine = script(&bin, "pdflatex", ENGINE);
    let bibtex = script(&bin, "bibtex", "echo \"bibtex $1\"; touch \"$1.bbl\"");
    let (lines, o) = compile(&root, ResolvedPipeline::Manual { engine, bibtex: Some(bibtex), biber: None });
    assert!(o.success, "{}: {lines:?}", o.summary);
    assert!(o.summary.starts_with("Compiled in"), "{}", o.summary);
    assert_eq!(o.pdf.as_deref(), Some(root.join("build/main.pdf").as_path()));
    assert!(root.join("build/main.bbl").is_file(), "bibtex ran on the aux file");
    assert!(lines.iter().any(|l| l == "This is fakeTeX, run 1"), "the tools' output streams back: {lines:?}");
    assert!(lines.iter().filter(|l| l.starts_with("$ ")).count() >= 3, "engine, bibtex, engine: {lines:?}");
    let runs: u32 = std::fs::read_to_string(root.join("build/runs")).unwrap().trim().parse().unwrap();
    assert_eq!(runs, 2, "the rerun warning of the first run is gone after bibtex's rerun");
}

#[test]
fn errors_and_a_missing_pdf_fail_the_build() {
    let dir = tempfile::tempdir().unwrap();
    let tool = script(dir.path(), "latexmk", "echo './main.tex:1: Undefined control sequence.' > build/main.log; printf '%s\\n' 'l.1 \\foo'; exit 12");
    let (lines, o) = compile(dir.path(), ResolvedPipeline::Latexmk { latexmk: tool });
    assert!(!o.success && !o.cancelled);
    assert!(o.pdf.is_none());
    assert!(o.summary.starts_with("Failed: 1 error(s)"), "{}", o.summary);
    assert_eq!(o.diagnostics.iter().filter(|d| d.severity == Severity::Error).count(), 1, "{:?}", o.diagnostics);
    assert!(lines.iter().any(|l| l.contains("\\foo")), "{lines:?}");
}

#[test]
fn a_tool_that_cannot_start_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let (lines, o) = compile(dir.path(), ResolvedPipeline::Tectonic { tectonic: dir.path().join("no-such-tectonic") });
    assert!(!o.success);
    assert!(lines.iter().any(|l| l.starts_with("error: could not start")), "{lines:?}");
}

#[test]
fn cancelling_stops_the_running_tool() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("main.tex"), "").unwrap();
    let tool = script(dir.path(), "latexmk", "echo started; sleep 20");
    let req = CompileRequest {
        root: dir.path().to_path_buf(),
        main: "main.tex".into(),
        settings: CompileSettings::default(),
        pipeline: ResolvedPipeline::Latexmk { latexmk: tool },
        glossary_tools: Vec::new(),
    };
    let job = CompileJob::start(req, || {});
    loop {
        match job.rx.recv_timeout(Duration::from_secs(10)).expect("the tool starts") {
            CompileEvent::Output(l) if l == "started" => break,
            CompileEvent::Output(_) => {}
            CompileEvent::Finished(o) => panic!("finished early: {}", o.summary),
        }
    }
    job.cancel();
    let o = loop {
        if let CompileEvent::Finished(o) = job.rx.recv_timeout(Duration::from_secs(10)).expect("cancelled in time") {
            break o;
        }
    };
    assert!(o.cancelled && !o.success);
    assert_eq!(o.summary, "Cancelled");
    assert!(job.started.elapsed() < Duration::from_secs(15), "the sleep was killed");
}
