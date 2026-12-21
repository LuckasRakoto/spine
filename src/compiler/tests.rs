use super::*;
use super::toolchain::*;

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
