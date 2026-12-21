use super::*;

#[test]
fn create_scaffolds_a_compilable_layout() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("thesis");
    let ws = Workspace::create(&root, "Deep Things", "A. Student", Template::Thesis).unwrap();
    let main = std::fs::read_to_string(ws.main_path()).unwrap();
    assert!(main.contains("\\title{Deep Things}"));
    assert!(main.contains("\\include{chapters/introduction}"));
    assert!(main.contains("\\graphicspath{{figures/}}"));
    assert!(root.join("chapters/conclusion.tex").is_file());
    assert!(ws.settings_path().is_file());
    assert!(ws.papers_dir().is_dir());
    assert!(Workspace::create(&root, "", "", Template::Thesis).is_err(), "refuses to overwrite");
}

#[test]
fn old_thesis_folder_is_moved_to_spine() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".thesis")).unwrap();
    std::fs::write(dir.path().join(".thesis/library.json"), "{}").unwrap();
    std::fs::write(dir.path().join("main.tex"), "\\documentclass{report}").unwrap();
    let ws = Workspace::open(dir.path()).unwrap();
    assert!(ws.root.join(".spine/library.json").is_file());
    assert!(!ws.root.join(".thesis").exists());
    // both present: nothing is touched
    std::fs::create_dir_all(dir.path().join(".thesis")).unwrap();
    Workspace::open(dir.path()).unwrap();
    assert!(dir.path().join(".thesis").is_dir() && dir.path().join(".spine/library.json").is_file());
}

#[test]
fn open_loads_settings_and_guesses_main() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("notes.tex"), "just a fragment").unwrap();
    std::fs::write(dir.path().join("thesis.tex"), "\\documentclass{book}").unwrap();
    let ws = Workspace::open(dir.path()).unwrap();
    assert_eq!(ws.settings.main_file, "thesis.tex");
    let mut ws = ws;
    ws.settings.papers_dir = "pdfs".into();
    ws.save_settings().unwrap();
    let again = Workspace::open(dir.path()).unwrap();
    assert_eq!(again.settings.papers_dir, "pdfs");
    assert!(Workspace::open(&dir.path().join("missing")).is_err());
}

#[test]
fn papers_folder_never_mixes_with_sources_or_build() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("main.tex"), "\\documentclass{report}").unwrap();
    let mut ws = Workspace::open(dir.path()).unwrap();
    let fallback = ws.root.join("papers");
    for bad in ["", ".", "  ", "./", "..", "../elsewhere", "build", "build/pdfs", ".spine", "chapters/.."] {
        ws.settings.papers_dir = bad.into();
        assert!(ws.papers_dir_problem().is_some(), "{bad:?} should be refused");
        assert_eq!(ws.papers_dir(), fallback, "{bad:?} falls back to papers/");
    }
    for good in ["papers", "pdfs", "refs/pdfs"] {
        ws.settings.papers_dir = good.into();
        assert_eq!(ws.papers_dir_problem(), None, "{good:?}");
        assert_eq!(ws.papers_dir(), ws.root.join(good));
    }
}

#[test]
fn file_tree_lists_text_files_only() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("chapters")).unwrap();
    std::fs::create_dir_all(root.join("build")).unwrap();
    std::fs::create_dir_all(root.join("papers")).unwrap();
    std::fs::create_dir_all(root.join("figures")).unwrap();
    std::fs::write(root.join("main.tex"), "").unwrap();
    std::fs::write(root.join("Zeta.bib"), "").unwrap();
    std::fs::write(root.join("chapters/a.tex"), "").unwrap();
    std::fs::write(root.join("build/main.tex"), "").unwrap();
    std::fs::write(root.join("papers/x.txt"), "").unwrap();
    std::fs::write(root.join("figures/plot.png"), "").unwrap();
    std::fs::write(root.join(".hidden.tex"), "").unwrap();
    std::fs::create_dir_all(root.join("empty")).unwrap();
    let ws = Workspace::open(root).unwrap();
    let tree = ws.file_tree();
    let names: Vec<_> = tree.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(names, vec!["chapters", "empty", "main.tex", "Zeta.bib"]);
    assert_eq!(tree[0].children[0].rel, "chapters/a.tex");
}

/// The template must compile out of the box (skipped without TeX).
#[test]
fn template_compiles_when_tex_is_available() {
    use crate::compiler::*;
    let tc = Toolchain::discover(None);
    let Ok(pipeline) = resolve(&CompileSettings::default(), &tc) else {
        eprintln!("skipping: no TeX toolchain installed");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let ws = Workspace::create(dir.path(), "T", "A", Template::Thesis).unwrap();
    let req = CompileRequest {
        root: ws.root.clone(),
        main: ws.settings.main_file.clone(),
        settings: ws.settings.compile.clone(),
        pipeline,
        glossary_tools: Vec::new(),
    };
    let job = CompileJob::start(req, || {});
    let mut log = Vec::new();
    let outcome = loop {
        match job.rx.recv_timeout(std::time::Duration::from_secs(180)).expect("timed out") {
            CompileEvent::Finished(o) => break o,
            CompileEvent::Output(l) => log.push(l),
        }
    };
    assert!(outcome.pdf.is_some(), "{}\n{}", outcome.summary, log.join("\n"));
    assert!(outcome.success, "{}: {:?}\n{}", outcome.summary, outcome.diagnostics, log.join("\n"));
}

#[test]
fn text_file_detection() {
    assert!(is_text_file(Path::new("a/b.TEX")));
    assert!(is_text_file(Path::new("refs.bib")));
    assert!(!is_text_file(Path::new("fig.png")));
    assert!(!is_text_file(Path::new("Makefile")));
}

#[test]
fn empty_template_is_minimal_and_compilable_shape() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("new").join("thesis");
    let ws = Workspace::create(&root, "Quiet Work", "B. Writer", Template::Empty).unwrap();
    let main = std::fs::read_to_string(root.join("main.tex")).unwrap();
    assert!(main.contains("\\documentclass{report}") && main.contains("\\title{Quiet Work}") && main.contains("\\bibliography{references}"));
    assert!(main.contains("\\begin{document}") && main.contains("\\end{document}"));
    assert!(!root.join("chapters").exists() && !root.join("figures").exists());
    assert!(root.join("references.bib").is_file() && ws.papers_dir().is_dir());
    assert!(std::fs::read_to_string(root.join(".gitignore")).unwrap().contains("build/"));
    assert!(Workspace::check_new_location(&root).is_some());
    assert!(Workspace::check_new_location(&dir.path().join("other")).is_none());
}

#[test]
fn folder_names_from_titles() {
    assert_eq!(folder_name_for("Learning Things Offline"), "learning-things-offline");
    assert_eq!(folder_name_for("Étude: des réseaux/neurones"), "etude-des-reseaux-neurones");
    assert_eq!(folder_name_for("   "), "my-project");
    assert_eq!(folder_name_for("a b c d e f g h"), "a-b-c-d-e-f");
}
