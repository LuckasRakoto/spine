//! End-to-end UI tests driving the real app headlessly with egui_kittest.
//!
//! `ui_smoke_test` runs everywhere (no GPU). `ui_screenshots` renders PNGs
//! into `target/ui-screenshots/` and needs a GPU, so it is ignored by default:
//! `cargo test ui_screenshots -- --ignored`.

use crate::app::{ThesisApp, View};
use crate::bibtex::BibEntry;
use crate::library::{AnnotationKind, Library};
use crate::workspace::Workspace;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A thesis created from the template plus a small library. Compiles a short
/// paper PDF to attach when pdflatex is available.
fn demo_workspace(dir: &Path) -> PathBuf {
    let root = dir.join("thesis");
    let ws = Workspace::create(&root, "Learning Things Offline", "A. Student", crate::workspace::Template::Thesis).unwrap();
    std::fs::write(
        root.join("chapters/introduction.tex"),
        "\\chapter{Introduction}\n\\label{ch:intro}\nTransformers \\citep{vaswani2017attention} changed NLP.\n% TODO: motivate the problem\nDeep learning \\citep{lecun2015deep} is the context, see also \\cite{missing2022}.\n\\section{Contributions}\n\\begin{equation}\n  \\mathcal{L} = \\sum_i \\ell(f(x_i), y_i)\n\\end{equation}\n",
    )
    .unwrap();
    let mut lib = Library::default();
    let mut e = BibEntry { entry_type: "inproceedings".into(), key: "vaswani2017attention".into(), ..Default::default() };
    e.set("author", "Vaswani, Ashish and Shazeer, Noam and Parmar, Niki");
    e.set("title", "Attention Is All You Need");
    e.set("booktitle", "Advances in Neural Information Processing Systems");
    e.set("year", "2017");
    let id = lib.add(e);
    let mut e = BibEntry { entry_type: "article".into(), key: "lecun2015deep".into(), ..Default::default() };
    e.set("author", "LeCun, Yann and Bengio, Yoshua and Hinton, Geoffrey");
    e.set("title", "Deep learning");
    e.set("journal", "Nature");
    e.set("year", "2015");
    lib.add(e);

    let tc = crate::compiler::Toolchain::discover(None);
    if let Some(pdflatex) = tc.find("pdflatex") {
        let tmp = dir.join("paper");
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(
            tmp.join("p.tex"),
            "\\documentclass[twocolumn]{article}\\usepackage{lipsum}\\title{Attention Is All You Need}\\author{A. Vaswani}\\begin{document}\\maketitle\\section{Introduction}\\lipsum[1-6]\\section{Model}\\lipsum[7-14]\\end{document}",
        )
        .unwrap();
        let ok = std::process::Command::new(pdflatex).args(["-interaction=nonstopmode", "p.tex"]).current_dir(&tmp).output().map(|o| o.status.success()).unwrap_or(false);
        if ok {
            let rel = crate::library::import_pdf(&root, &ws.papers_dir(), "vaswani2017attention", &tmp.join("p.pdf")).unwrap();
            let p = lib.get_mut(id).unwrap();
            p.pdf = Some(rel);
            p.notes = "Introduces the Transformer: attention only, no recurrence.".into();
            p.ideas = "Baseline architecture for chapter 3.".into();
            p.tags = vec!["nlp".into(), "transformers".into()];
            p.add_annotation(0, [255, 221, 0], AnnotationKind::Highlight { rect: [60.0, 175.0, 300.0, 215.0] }, "Key claim".into());
            p.add_annotation(0, [255, 105, 180], AnnotationKind::Sticky { pos: [520.0, 140.0] }, "Compare with RNN baselines".into());
            p.add_annotation(
                0,
                [80, 160, 255],
                AnnotationKind::Ink { points: vec![[320.0, 300.0], [360.0, 310.0], [400.0, 300.0], [440.0, 312.0]], width: 1.5 },
                String::new(),
            );
        }
    }
    lib.save(&ws.library_path()).unwrap();
    root
}

fn harness(dir: &Path, root: PathBuf) -> Harness<'static, ThesisApp> {
    harness_with_theme(dir, root, crate::theme::ThemeChoice::Dark)
}

fn harness_with_theme(dir: &Path, root: PathBuf, theme: crate::theme::ThemeChoice) -> Harness<'static, ThesisApp> {
    harness_with(dir, root, crate::config::AppConfig { theme, tour_seen: true, ..Default::default() })
}

fn harness_with(dir: &Path, root: PathBuf, config: crate::config::AppConfig) -> Harness<'static, ThesisApp> {
    harness_with_step(dir, root, config, 0.25)
}

/// `step_dt` is the simulated time of one frame (kittest's default is 0.25 s;
/// double-clicks need less, as kittest runs a frame for each event).
fn harness_with_step(dir: &Path, root: PathBuf, config: crate::config::AppConfig, step_dt: f32) -> Harness<'static, ThesisApp> {
    let cfg = dir.join("config.json");
    config.save(&cfg).unwrap();
    Harness::builder()
        .with_size(egui::vec2(1500.0, 950.0))
        .with_step_dt(step_dt)
        .build_eframe(move |cc| ThesisApp::with_config(cc, cfg, Some(root)))
}

/// Step the UI until `done` or a timeout (background threads need real time).
fn step_until(h: &mut Harness<'static, ThesisApp>, timeout: Duration, done: impl Fn(&ThesisApp) -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        h.step();
        if done(h.state()) {
            h.step();
            return true;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    false
}

fn compile_and_wait(h: &mut Harness<'static, ThesisApp>) -> bool {
    h.get_by_label("Compile").click();
    h.step();
    step_until(h, Duration::from_secs(120), |a| a.ws.as_ref().is_some_and(|w| w.job.is_none() && w.last_outcome.is_some()))
}

#[test]
fn ui_smoke_test() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root.clone());
    h.run_steps(3);
    {
        let ws = h.state().ws.as_ref().expect("workspace opened");
        assert_eq!(ws.view, View::Write);
        assert!(ws.editor.active_doc().is_some_and(|d| d.rel == "main.tex"), "main file opened");
    }
    // The .bib was generated from the library on open.
    let bib = std::fs::read_to_string(root.join("references.bib")).unwrap();
    assert!(bib.contains("vaswani2017attention") && bib.contains("lecun2015deep"));

    // Scanning picks up citations, the missing key and the TODO.
    assert!(step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().is_some_and(|w| w.scan.citations.contains_key("missing2022"))));
    assert!(h.state().ws.as_ref().unwrap().scan.todos.iter().any(|t| t.text.contains("motivate")));

    let has_tex = crate::compiler::resolve(&Default::default(), &crate::compiler::Toolchain::discover(None)).is_ok();
    if has_tex {
        assert!(compile_and_wait(&mut h), "compile finished");
        let ws = h.state().ws.as_ref().unwrap();
        let o = ws.last_outcome.as_ref().unwrap();
        assert!(o.pdf.is_some(), "{}", o.summary);
        assert!(ws.synctex.is_some(), "synctex loaded");
        assert!(o.diagnostics.iter().any(|d| d.message.contains("missing2022")), "undefined citation reported");
    }

    // Library: list, overview, missing-key banner, add-paper form.
    h.get_by_label("Library").click();
    h.run_steps(2);
    assert_eq!(h.state().ws.as_ref().unwrap().view, View::Library);
    h.get_by_label_contains("not in the library").click();
    h.run_steps(2);
    h.get_by_label("➕ add").click();
    h.run_steps(2);
    assert!(h.state().ws.as_ref().unwrap().form.as_ref().is_some_and(|f| f.entry.key == "missing2022"));
    // Let the collapsing sections finish animating before clicking.
    h.run_steps(10);
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    assert!(h.state().ws.as_ref().unwrap().form.is_none());

    // Select the first paper and open its PDF in the reader.
    let id = h.state().ws.as_ref().unwrap().library.papers[0].id;
    h.state_mut().ws.as_mut().unwrap().lib_ui.selected = Some(id);
    h.run_steps(2);
    h.get_by_label_contains("Summary & notes");
    if h.state().ws.as_ref().unwrap().library.get(id).unwrap().pdf.is_some() {
        h.get_by_label_contains("Read PDF").click();
        let opened = step_until(&mut h, Duration::from_secs(20), |a| a.ws.as_ref().unwrap().library.get(id).unwrap().open_count > 0);
        assert!(opened, "opening the reader records an open");
        let p = h.state().ws.as_ref().unwrap().library.get(id).unwrap();
        assert!(p.page_count.unwrap_or(0) >= 1);
        assert!(p.last_opened.is_some());
    }

    // Settings view renders and shows the detected pipeline or an explanation.
    h.get_by_label("Settings").click();
    h.run_steps(2);
    h.get_by_label("Light theme").click();
    h.run_steps(2);
    assert_eq!(h.state().config.theme, crate::theme::ThemeChoice::Light);
    assert_eq!(h.ctx.theme(), egui::Theme::Light, "light visuals applied");

}

#[test]
#[ignore = "needs a GPU; run with --ignored to write screenshots to target/ui-screenshots"]
fn ui_screenshots() {
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/ui-screenshots");
    std::fs::create_dir_all(&out).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root);
    let save = |h: &mut Harness<'static, ThesisApp>, name: &str| {
        let img = h.render().expect("render");
        img.save(out.join(format!("{name}.png"))).unwrap();
    };
    h.run_steps(3);
    step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().is_some_and(|w| !w.scan.citations.is_empty()));
    if compile_and_wait(&mut h) {
        // let the preview render its pages
        step_until(&mut h, Duration::from_secs(3), |_| false);
    }
    // Open the introduction chapter to show highlighting and the outline.
    let intro = h.state().ws.as_ref().unwrap().ws.root.join("chapters/introduction.tex");
    h.state_mut().ws.as_mut().unwrap().open_file(&intro, Some(3));
    step_until(&mut h, Duration::from_secs(1), |_| false);
    save(&mut h, "1-write");
    h.query_all_by_label("introduction.tex").next().unwrap().click_secondary();
    h.run_steps(3);
    save(&mut h, "1-write-file-menu");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    // Typing past the edge with "Start a new line…" on.
    {
        let w = h.state_mut().ws.as_mut().unwrap();
        w.editor.hard_wrap = true;
        let notes = w.ws.root.join("notes.tex");
        std::fs::write(&notes, "").unwrap();
        w.open_file(&notes, None);
    }
    h.run_steps(2);
    h.get_by_label("Editor: notes.tex").click();
    h.run_steps(2);
    for c in "Spine starts a new line by itself when the text reaches the edge of the editor. % and a comment that keeps going past the edge stays a comment. ".repeat(2).chars() {
        h.event(egui::Event::Text(c.to_string()));
        h.step();
    }
    h.run_steps(3);
    save(&mut h, "1-write-hard-wrap");
    h.state_mut().ws.as_mut().unwrap().editor.hard_wrap = false;
    // Vim normal mode: the block cursor only, no thin caret beside it.
    // (The app keeps the editor in step with this preference.)
    h.state_mut().config.vim_mode = true;
    h.run_steps(2);
    h.get_by_label("Editor: notes.tex").click();
    h.run_steps(2);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    for k in ["g", "g", "w", "w"] {
        h.event(egui::Event::Text(k.into()));
        h.run_steps(1);
    }
    h.run_steps(2);
    save(&mut h, "1-write-vim-normal");
    h.state_mut().config.vim_mode = false;
    h.run_steps(2);

    h.get_by_label("Library").click();
    let id = h.state().ws.as_ref().unwrap().library.papers[0].id;
    h.state_mut().ws.as_mut().unwrap().lib_ui.selected = Some(id);
    step_until(&mut h, Duration::from_millis(500), |_| false);
    save(&mut h, "2-library-overview");

    if h.query_by_label_contains("Read PDF").is_some() {
        h.get_by_label_contains("Read PDF").click();
        step_until(&mut h, Duration::from_secs(3), |_| false);
        save(&mut h, "3-reader");
    }

    h.state_mut().ws.as_mut().unwrap().form = Some(crate::bibform::BibForm::new_paper());
    step_until(&mut h, Duration::from_millis(300), |_| false);
    save(&mut h, "4-add-paper");
    h.state_mut().ws.as_mut().unwrap().form = None;

    h.get_by_label("Settings").click();
    step_until(&mut h, Duration::from_millis(300), |_| false);
    save(&mut h, "5-settings");

    // Source control with a commit and a diff.
    if crate::git::find_git().is_some() {
        let root = h.state().ws.as_ref().unwrap().ws.root.clone();
        let bin = crate::git::find_git().unwrap();
        let g = crate::git::Git::init(bin.clone(), &root).unwrap();
        g.set_identity("A. Student", "student@example.invalid").unwrap();
        g.run(&["config", "commit.gpgsign", "false"]).unwrap();
        g.run(&["config", "core.autocrlf", "false"]).unwrap();
        g.commit("Set up the thesis", true).unwrap();
        std::fs::write(root.join("chapters/methods.tex"), "\\chapter{Methods}\n\\label{ch:methods}\nWe train a small transformer.\n").unwrap();
        g.stage(&["chapters/methods.tex".into()]).unwrap();
        std::fs::write(root.join("chapters/results.tex"), "\\chapter{Results}\nAccuracy improves by 3 points.\n").unwrap();
        std::fs::write(root.join("notes.txt"), "ideas\n").unwrap();
        let w = h.state_mut().ws.as_mut().unwrap();
        w.git = crate::git::GitState::new(&root);
        h.get_by_label("Source control").click();
        step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().is_some_and(|w| w.git.change_count() == 3));
        h.get_by_label("chapters/methods.tex").click();
        step_until(&mut h, Duration::from_secs(3), |a| a.ws.as_ref().is_some_and(|w| w.git_ui.diff.is_some()));
        h.state_mut().ws.as_mut().unwrap().git_ui.message = "Describe the method".into();
        step_until(&mut h, Duration::from_millis(300), |_| false);
        save(&mut h, "9-source-control");
    }

    // A tour step.
    let w = h.state_mut().ws.as_mut().unwrap();
    w.tour = Some(crate::tour::Tour { step: 3 });
    w.view = View::Write;
    step_until(&mut h, Duration::from_millis(400), |_| false);
    save(&mut h, "10-tour");
    h.state_mut().ws.as_mut().unwrap().tour = None;
    step_until(&mut h, Duration::from_millis(100), |_| false);

    // Vim mode: block cursor and the mode in the status line.
    h.state_mut().config.vim_mode = true;
    h.get_by_label("Write").click();
    step_until(&mut h, Duration::from_millis(200), |_| false);
    let label = format!("Editor: {}", h.state().ws.as_ref().unwrap().editor.active_doc().unwrap().rel);
    h.get_by_label(&label).click();
    h.run_steps(2);
    h.get_by_label(&label).type_text("ggjjwvee");
    step_until(&mut h, Duration::from_millis(300), |_| false);
    save(&mut h, "11-vim-visual");
    h.key_press(egui::Key::Escape);
    step_until(&mut h, Duration::from_millis(300), |_| false);
    save(&mut h, "12-vim-normal");
    h.state_mut().config.vim_mode = false;
    step_until(&mut h, Duration::from_millis(100), |_| false);

    // Settings > Snippets with the examples.
    {
        let w = h.state_mut().ws.as_mut().unwrap();
        w.editor.snippets = crate::snippets::examples();
        w.view = crate::app::View::Settings;
        w.prefs.tab = crate::settings_view::SettingsTab::Snippets;
    }
    step_until(&mut h, Duration::from_millis(200), |_| false);
    save(&mut h, "14-snippets");
    h.state_mut().ws.as_mut().unwrap().prefs.tab = crate::settings_view::SettingsTab::Help;
    step_until(&mut h, Duration::from_millis(200), |_| false);
    save(&mut h, "15-help");

    // Settings > Shortcuts with one changed command and one waiting for keys.
    h.state_mut().config.keybindings.insert("compile".into(), vec!["Cmd+B".into(), "F5".into()]);
    {
        let w = h.state_mut().ws.as_mut().unwrap();
        w.view = crate::app::View::Settings;
        w.prefs.tab = crate::settings_view::SettingsTab::Shortcuts;
        w.prefs.shortcuts.capture = Some(crate::keymap::Command::FindNext);
    }
    step_until(&mut h, Duration::from_millis(200), |_| false);
    save(&mut h, "13-shortcuts");
    h.state_mut().ws.as_mut().unwrap().prefs.shortcuts.capture = None;
    h.state_mut().config.keybindings.clear();
    step_until(&mut h, Duration::from_millis(100), |_| false);

    // The same screens in light mode.
    h.get_by_label("Light mode").click();
    step_until(&mut h, Duration::from_millis(300), |_| false);
    save(&mut h, "6-settings-light");
    h.get_by_label("Library").click();
    step_until(&mut h, Duration::from_millis(500), |_| false);
    save(&mut h, "7-library-light");
    // A paper kept only for reading, selected.
    let pdf = dir.path().join("graph_neural-networks.pdf");
    std::fs::write(&pdf, b"%PDF-1.4\n%%EOF\n").unwrap();
    h.state_mut().ws.as_mut().unwrap().add_pdfs(std::slice::from_ref(&pdf));
    step_until(&mut h, Duration::from_millis(300), |_| false);
    save(&mut h, "7b-library-not-in-bib-light");
    h.get_by_label("Write").click();
    step_until(&mut h, Duration::from_millis(500), |_| false);
    save(&mut h, "8-write-light");
    // A narrow window: the toolbar's tools scroll instead of hiding under
    // Wrap / Problems / PDF.
    h.set_size(egui::vec2(1000.0, 700.0));
    step_until(&mut h, Duration::from_millis(500), |_| false);
    save(&mut h, "8-write-narrow");
    h.set_size(egui::vec2(800.0, 700.0));
    step_until(&mut h, Duration::from_millis(500), |_| false);
    save(&mut h, "8-write-narrower");
    h.set_size(egui::vec2(1500.0, 950.0));
    step_until(&mut h, Duration::from_millis(300), |_| false);

    // New thesis: cloning from git.
    let mut d = crate::new_thesis::NewThesisDialog::new(&[]);
    d.mode = crate::new_thesis::Mode::Clone;
    d.url = "git@github.com:me/phd-thesis.git".into();
    d.clone_name = "phd-thesis".into();
    h.state_mut().new_dialog = Some(d);
    step_until(&mut h, Duration::from_millis(300), |_| false);
    save(&mut h, "9-new-thesis-clone");
    h.state_mut().new_dialog = None;

    // Settings from the welcome screen, with no thesis open.
    h.state_mut().ws = None;
    h.state_mut().welcome_settings = true;
    h.state_mut().prefs.tab = crate::settings_view::SettingsTab::Help;
    step_until(&mut h, Duration::from_millis(300), |_| false);
    save(&mut h, "9-welcome-settings");
}

/// Every non-ASCII character in UI strings must be drawable by the bundled
/// fonts (we ship no system font dependency, so this is checked statically).
#[test]
fn all_ui_glyphs_are_in_bundled_fonts() {
    let src_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut chars = std::collections::BTreeSet::new();
    for entry in std::fs::read_dir(&src_dir).unwrap().flatten() {
        let path = entry.path();
        // Text tables for TeX accents / transliteration are data, not UI.
        if path.file_name().is_some_and(|n| n == "bibtex.rs" || n == "ui_tests.rs") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        for line in text.lines().filter(|l| !l.trim_start().starts_with("//")) {
            chars.extend(line.chars().filter(|c| !c.is_ascii()));
        }
    }
    let ctx = egui::Context::default();
    crate::theme::install_fonts(&ctx);
    let mut missing: Vec<char> = Vec::new();
    let mut out = ctx.run_ui(Default::default(), |ui| {
        missing = ui.ctx().fonts_mut(|f| {
            chars
                .iter()
                .copied()
                .filter(|c| !f.has_glyph(&egui::FontId::proportional(14.0), *c))
                .collect()
        });
    });
    out.textures_delta.clear();
    assert!(missing.is_empty(), "glyphs missing from bundled fonts: {missing:?}");
}

/// Source control: initialise, commit, see a diff, push to a local
/// "USB" remote and roll back, all through the UI.
#[test]
fn git_ui_flow() {
    if crate::git::find_git().is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root.clone());
    h.run_steps(3);
    fn ws<'a>(h: &'a Harness<'static, ThesisApp>) -> &'a crate::app::WsState {
        h.state().ws.as_ref().unwrap()
    }
    let wait = |h: &mut Harness<'static, ThesisApp>, what: &str, f: &dyn Fn(&crate::app::WsState) -> bool| {
        if !step_until(h, Duration::from_secs(20), |a| a.ws.as_ref().is_some_and(f)) {
            let w = ws(h);
            panic!(
                "timed out waiting for {what}: busy {:?}, last error {:?}, remotes {:?}, new remote {:?} {:?}",
                w.git.busy,
                w.git.last_error,
                w.git.remotes.iter().map(|r| &r.name).collect::<Vec<_>>(),
                w.git_ui.new_remote_name,
                w.git_ui.new_remote_url,
            );
        }
    };

    h.get_by_label("Source control").click();
    h.run_steps(2);
    assert_eq!(ws(&h).view, View::Git);
    h.get_by_label("Initialize repository").click();
    wait(&mut h, "repository", &|w| w.git.repo.is_some() && w.git.status.is_some());
    let repo = ws(&h).git.repo.clone().unwrap();
    repo.set_identity("UI Test", "ui@example.invalid").unwrap();
    repo.run(&["config", "commit.gpgsign", "false"]).unwrap();
    repo.run(&["config", "core.autocrlf", "false"]).unwrap();
    let ctx = h.ctx.clone();
    h.state_mut().ws.as_mut().unwrap().git.refresh(&ctx);
    wait(&mut h, "changes", &|w| w.git.change_count() > 3 && w.git.identity.0.is_some());

    // First commit: message + "Commit all".
    h.get_by_label("Commit message").click();
    h.get_by_label("Commit message").type_text("Start the thesis");
    h.run_steps(2);
    h.get_by_label("Commit all").click();
    wait(&mut h, "first commit", &|w| w.git.log.len() == 1 && w.git.change_count() == 0);
    assert_eq!(ws(&h).git.log[0].subject, "Start the thesis");
    assert!(ws(&h).git_ui.message.is_empty());

    // Edit a chapter on disk: it shows up, and clicking it shows the diff.
    let intro = root.join("chapters/introduction.tex");
    let original = std::fs::read_to_string(&intro).unwrap();
    std::fs::write(&intro, format!("{original}A brand new sentence.\n")).unwrap();
    let ctx = h.ctx.clone();
    h.state_mut().ws.as_mut().unwrap().git.refresh(&ctx);
    wait(&mut h, "modified file", &|w| w.git.change_count() == 1);
    h.get_by_label("chapters/introduction.tex").click();
    wait(&mut h, "diff", &|w| w.git_ui.diff.as_ref().is_some_and(|(_, d)| d.as_ref().is_ok_and(|d| d.contains("+A brand new sentence."))));

    h.get_by_label("Commit message").click();
    h.get_by_label("Commit message").type_text("Add a sentence");
    h.run_steps(2);
    h.get_by_label("Commit all").click();
    wait(&mut h, "second commit", &|w| w.git.log.len() == 2);

    // Add a local bare repository as a remote and push to it.
    let bare = crate::fsutil::canonicalize(dir.path()).unwrap().join("usb-backup.git");
    repo.run(&["init", "-q", "--bare", bare.to_str().unwrap()]).unwrap();
    h.state_mut().ws.as_mut().unwrap().git_ui.new_remote_url = bare.display().to_string();
    h.run_steps(2);
    h.get_by_label("Add").click();
    wait(&mut h, "remote", &|w| w.git.remotes.len() == 1);
    assert_eq!(ws(&h).git.remotes[0].name, "origin");
    h.get_by_label("Push").click();
    wait(&mut h, "push", &|w| w.git.status.as_ref().is_some_and(|s| s.upstream.is_some() && s.ahead == 0));

    // Roll back to the first commit through the confirmation dialog.
    let first = ws(&h).git.log[1].clone();
    h.state_mut().ws.as_mut().unwrap().git_ui.confirm = Some(crate::git_view::GitConfirm::Rollback { hash: first.hash, subject: first.subject });
    h.run_steps(2);
    h.get_by_label("Roll back").click();
    wait(&mut h, "rollback", &|w| w.git.log.len() == 1 && w.git.busy.is_empty());
    assert_eq!(std::fs::read_to_string(&intro).unwrap(), original);
    let branches = repo.run(&["branch", "--list", "backup/*"]).unwrap();
    assert!(branches.contains("backup/before-rollback-"), "backup branch kept: {branches}");
}

/// The tour starts on first launch, every step highlights something that
/// is really on screen, and it can be replayed from Settings.
#[test]
fn guided_tour_walkthrough() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness_with(dir.path(), root, crate::config::AppConfig { theme: crate::theme::ThemeChoice::Dark, ..Default::default() });
    h.run_steps(3);
    assert!(h.state().ws.as_ref().unwrap().tour.is_some(), "tour starts on first launch");
    h.get_by_label("Start tour").click();
    h.run_steps(3);
    let steps = crate::tour::STEPS;
    for i in 1..steps.len() {
        let w = h.state().ws.as_ref().unwrap();
        assert_eq!(w.tour.as_ref().unwrap().step, i);
        let step = &steps[i];
        assert_eq!(Some(w.view), step.view, "step {i} ({}) shows its view", step.title);
        if let Some(a) = step.anchor {
            let r = w.anchors.get(&a).unwrap_or_else(|| panic!("step {i} ({}): {a:?} is not on screen", step.title));
            assert!(r.width() > 10.0 && r.height() > 10.0, "{a:?} has a size");
        }
        // Clicks outside the card are swallowed while the tour runs.
        if i == 1 {
            h.get_by_label("Library").click();
            h.run_steps(2);
            assert_eq!(h.state().ws.as_ref().unwrap().view, View::Write);
        }
        let label = if i + 1 == steps.len() { "Finish" } else { "Next" };
        h.get_by_label(label).click();
        h.run_steps(3);
    }
    assert!(h.state().ws.as_ref().unwrap().tour.is_none());
    assert!(h.state().config.tour_seen, "finishing is remembered");

    // Replay from Settings → Help; Escape skips.
    h.get_by_label("Settings").click();
    h.run_steps(2);
    h.get_by_label("Help").click();
    h.run_steps(2);
    h.get_by_label("Take the tour").click();
    h.run_steps(2);
    assert!(h.state().ws.as_ref().unwrap().tour.is_some());
    h.key_press(egui::Key::ArrowRight);
    h.run_steps(2);
    assert_eq!(h.state().ws.as_ref().unwrap().tour.as_ref().unwrap().step, 1);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(h.state().ws.as_ref().unwrap().tour.is_none());
}

/// Whiteboard: create a board, draw, add and edit a note, move it, undo,
/// pin a paper and jump to it, and check the board is saved.
#[test]
fn whiteboard_ui_flow() {
    use crate::whiteboard::ItemKind;
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    // Short frames, so two clicks can form a double-click.
    let cfg = dir.path().join("config.json");
    crate::config::AppConfig { theme: crate::theme::ThemeChoice::Dark, tour_seen: true, ..Default::default() }.save(&cfg).unwrap();
    let open = root.clone();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1500.0, 950.0))
        .with_step_dt(1.0 / 60.0)
        .build_eframe(move |cc| ThesisApp::with_config(cc, cfg, Some(open)));
    h.run_steps(3);
    fn ws<'a>(h: &'a Harness<'static, ThesisApp>) -> &'a crate::app::WsState {
        h.state().ws.as_ref().unwrap()
    }
    let count = |h: &Harness<'static, ThesisApp>, f: fn(&ItemKind) -> bool| crate::whiteboard_view::board_of(ws(h)).items.iter().filter(|i| f(&i.kind)).count();

    h.get_by_label("Whiteboard").click();
    h.run_steps(2);
    assert_eq!(ws(&h).view, View::Whiteboard);
    h.get_by_label("Blank board").click();
    h.run_steps(3);
    assert_eq!(ws(&h).boards.boards.len(), 1);

    // Draw a stroke with the pen.
    h.get_by_label("Pen").click();
    h.run_steps(1);
    let canvas = h.get_by_label("Whiteboard canvas").rect();
    let at = |x: f32, y: f32| canvas.min + egui::vec2(x, y);
    h.hover_at(at(100.0, 100.0));
    h.run_steps(1);
    h.drag_at(at(100.0, 100.0));
    h.run_steps(1);
    for i in 1..=10 {
        h.hover_at(at(100.0 + i as f32 * 15.0, 100.0 + (i % 3) as f32 * 10.0));
        h.run_steps(1);
    }
    h.drop_at(at(250.0, 110.0));
    h.run_steps(2);
    assert_eq!(count(&h, |k| matches!(k, ItemKind::Stroke { .. })), 1, "one stroke drawn");

    // Place a sticky note and type into it.
    h.get_by_label("Sticky note").click();
    h.run_steps(1);
    h.hover_at(at(400.0, 300.0));
    h.run_steps(1);
    h.drag_at(at(400.0, 300.0));
    h.run_steps(1);
    h.drop_at(at(400.0, 300.0));
    h.run_steps(3);
    assert!(ws(&h).board_ui.editing.is_some(), "new note is in edit mode");
    h.event(egui::Event::Text("Research question".into()));
    h.run_steps(2);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(ws(&h).board_ui.editing.is_none());
    let note = crate::whiteboard_view::board_of(ws(&h)).items.iter().find(|i| matches!(i.kind, ItemKind::Note { .. })).cloned().expect("note");
    assert!(matches!(&note.kind, ItemKind::Note { text, .. } if text == "Research question"));
    let before = note.bounds();

    // Drag the note with the select tool, then undo the move.
    assert_eq!(ws(&h).board_ui.tool, crate::whiteboard_view::BoardTool::Select);
    h.hover_at(at(400.0, 300.0));
    h.run_steps(1);
    h.drag_at(at(400.0, 300.0));
    h.run_steps(1);
    for i in 1..=5 {
        h.hover_at(at(400.0 + i as f32 * 20.0, 300.0));
        h.run_steps(1);
    }
    h.drop_at(at(500.0, 300.0));
    h.run_steps(2);
    let moved = crate::whiteboard_view::board_of(ws(&h)).get(note.id).unwrap().bounds();
    assert!(moved.min[0] > before.min[0] + 50.0, "note moved: {before:?} -> {moved:?}");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(2);
    assert_eq!(crate::whiteboard_view::board_of(ws(&h)).get(note.id).unwrap().bounds(), before, "undo restores the position");

    // Drag the pointer from one screen point to another.
    fn drag(h: &mut Harness<'static, ThesisApp>, from: egui::Pos2, to: egui::Pos2) {
        h.hover_at(from);
        h.run_steps(1);
        h.drag_at(from);
        h.run_steps(1);
        for i in 1..=6 {
            h.hover_at(from + (to - from) * (i as f32 / 6.0));
            h.run_steps(1);
        }
        h.drop_at(to);
        h.run_steps(2);
    }
    let to_screen = |h: &Harness<'static, ThesisApp>, q: [f32; 2]| {
        let b = crate::whiteboard_view::board_of(ws(h));
        canvas.min + egui::vec2(b.pan[0] + q[0] * b.zoom, b.pan[1] + q[1] * b.zoom)
    };

    // Resize the note from the bottom-right handle of its selection box.
    h.state_mut().ws.as_mut().unwrap().board_ui.selected = vec![note.id];
    h.run_steps(2);
    let corner = to_screen(&h, before.max) + egui::vec2(6.0, 6.0);
    drag(&mut h, corner, corner + egui::vec2(60.0, 40.0));
    let resized = crate::whiteboard_view::board_of(ws(&h)).get(note.id).unwrap().bounds();
    assert_eq!(resized.min, before.min, "the opposite corner stays put");
    assert!(resized.width() > before.width() + 40.0 && resized.height() > before.height() + 25.0, "note resized: {before:?} -> {resized:?}");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(2);
    assert_eq!(crate::whiteboard_view::board_of(ws(&h)).get(note.id).unwrap().bounds(), before, "undo restores the size");

    // Dragging over empty space selects what is inside, without panning.
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(ws(&h).board_ui.selected.is_empty());
    let pan = crate::whiteboard_view::board_of(ws(&h)).pan;
    let (a, z) = (to_screen(&h, before.min) - egui::vec2(20.0, 20.0), to_screen(&h, before.max) + egui::vec2(20.0, 20.0));
    drag(&mut h, a, z);
    assert_eq!(ws(&h).board_ui.selected, vec![note.id], "area selection picks the note");
    assert_eq!(crate::whiteboard_view::board_of(ws(&h)).pan, pan, "dragging empty space doesn't pan");

    // Arrow keys nudge the selection.
    h.key_press(egui::Key::ArrowRight);
    h.run_steps(2);
    assert_eq!(crate::whiteboard_view::board_of(ws(&h)).get(note.id).unwrap().bounds().min[0], before.min[0] + 1.0);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(2);

    // Pin a paper from the library, then double-click it to open it.
    let paper = ws(&h).library.papers[0].clone();
    h.get_by_label("Paper").click();
    h.run_steps(2);
    h.get_by_label_contains(&paper.entry.display_title()).click();
    h.run_steps(3);
    let card = crate::whiteboard_view::board_of(ws(&h)).items.iter().find(|i| matches!(i.kind, ItemKind::Paper { .. })).cloned().expect("paper card");
    assert!(matches!(card.kind, ItemKind::Paper { paper_id, .. } if paper_id == paper.id));
    let c = card.bounds().center();
    let b = crate::whiteboard_view::board_of(ws(&h));
    let screen = canvas.min + egui::vec2(b.pan[0] + c[0] * b.zoom, b.pan[1] + c[1] * b.zoom);
    h.hover_at(screen);
    // let the earlier picker click age, or this would count as a triple-click
    h.run_steps(40);
    for pressed in [true, false, true, false] {
        h.event(egui::Event::PointerButton { pos: screen, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        h.step();
    }
    h.run_steps(2);
    assert_eq!(ws(&h).view, View::Library, "double-clicking a paper card opens it");
    assert_eq!(ws(&h).lib_ui.selected, Some(paper.id));

    // Saved to .spine/whiteboards.json after a short delay.
    let path = root.join(".spine/whiteboards.json");
    assert!(step_until(&mut h, Duration::from_secs(3), |_| path.is_file()), "whiteboards saved");
    let saved = crate::whiteboard::Whiteboards::load(&path).unwrap();
    assert_eq!(saved.boards[0].items.len(), 3);

    // A board generated from the thesis outline has a note per chapter.
    h.state_mut().ws.as_mut().unwrap().board_from_outline();
    h.run_steps(1);
    let chapters = ws(&h).scan.outline.iter().filter(|o| o.level == ws(&h).scan.outline.iter().map(|o| o.level).min().unwrap()).count();
    assert!(chapters > 0);
    assert_eq!(count(&h, |k| matches!(k, ItemKind::Note { .. })), chapters);
}

#[test]
#[ignore = "needs a GPU; writes target/ui-screenshots/whiteboard-*.png"]
fn whiteboard_screenshots() {
    use crate::whiteboard::{BRect, ItemKind};
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/ui-screenshots");
    std::fs::create_dir_all(&out).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root);
    h.run_steps(3);
    step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().is_some_and(|w| !w.scan.outline.is_empty()));
    h.get_by_label("Whiteboard").click();
    h.run_steps(2);
    {
        let w = h.state_mut().ws.as_mut().unwrap();
        w.board_from_outline();
        let paper = w.library.papers[0].id;
        let b = w.boards.active_mut().unwrap();
        let ellipse = b.add([70, 120, 235], ItemKind::Ellipse { rect: BRect::from_points([60.0, 260.0], [300.0, 380.0]), width: 2.0 });
        let text = b.add(crate::whiteboard_view::INK, ItemKind::Text { pos: [100.0, 300.0], text: "Core argument".into(), size: 22.0 });
        b.add([230, 70, 70], ItemKind::Arrow { from: [300.0, 320.0], to: [420.0, 420.0], width: 2.0 });
        b.add(crate::whiteboard_view::INK, ItemKind::Paper { rect: BRect::from_min_size([420.0, 400.0], [240.0, 116.0]), paper_id: paper });
        b.add([60, 180, 100], ItemKind::Stroke { points: (0..40).map(|i| [700.0 + i as f32 * 6.0, 420.0 + (i as f32 * 0.4).sin() * 20.0]).collect(), width: 4.0 });
        b.add([160, 90, 220], ItemKind::Rect { rect: BRect::from_points([690.0, 380.0], [960.0, 470.0]), width: 2.0 });
        // Two items selected: one box with eight resize handles.
        w.board_ui.selected = vec![ellipse, text];
    }
    step_until(&mut h, Duration::from_millis(300), |_| false);
    h.render().unwrap().save(out.join("whiteboard-dark.png")).unwrap();
    h.get_by_label("Light mode").click();
    step_until(&mut h, Duration::from_millis(300), |_| false);
    h.render().unwrap().save(out.join("whiteboard-light.png")).unwrap();
}

/// Rolling back with git restores the whiteboards too, instead of the
/// boards in memory overwriting the restored file.
#[test]
fn git_rollback_restores_whiteboards() {
    let Some(bin) = crate::git::find_git() else { return };
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root.clone());
    h.run_steps(3);
    let g = crate::git::Git::init(bin, &root).unwrap();
    g.set_identity("T", "t@example.invalid").unwrap();
    g.run(&["config", "commit.gpgsign", "false"]).unwrap();
    g.run(&["config", "core.autocrlf", "false"]).unwrap();
    // Commit with no boards, then create one and commit again.
    {
        let w = h.state_mut().ws.as_mut().unwrap();
        w.save_library_now();
    }
    g.commit("no boards", true).unwrap();
    let first = g.log(1).unwrap()[0].hash.clone();
    {
        let w = h.state_mut().ws.as_mut().unwrap();
        w.boards.boards.push(crate::whiteboard::Board::new(1, "Chapter plan"));
        w.boards_changed();
        w.save_library_now();
        assert!(w.ws.meta_dir().join("whiteboards.json").is_file());
    }
    g.commit("add a board", true).unwrap();
    let ctx = h.ctx.clone();
    let w = h.state_mut().ws.as_mut().unwrap();
    w.git = crate::git::GitState::new(&root);
    w.git.run_op(&ctx, "Roll back", move |g| g.rollback(&first).map(|_| String::new()));
    assert!(step_until(&mut h, Duration::from_secs(20), |a| a.ws.as_ref().is_some_and(|w| w.git.busy.is_empty() && w.boards.boards.is_empty())));
    // and saving again keeps the restored (empty) state on disk
    h.state_mut().ws.as_mut().unwrap().save_library_now();
    let (boards, _) = crate::app::WsState::load_boards(&h.state().ws.as_ref().unwrap().ws);
    assert!(boards.boards.is_empty());
}

/// Welcome screen → New thesis dialog → empty project; then the thesis
/// menu offers the file actions and opens the full template next.
#[test]
fn new_thesis_dialog_and_menu() {
    let dir = tempfile::tempdir().unwrap();
    let parent = crate::fsutil::canonicalize(dir.path()).unwrap();
    let cfg = dir.path().join("config.json");
    crate::config::AppConfig { theme: crate::theme::ThemeChoice::Dark, tour_seen: true, ..Default::default() }.save(&cfg).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_eframe(move |cc| ThesisApp::with_config(cc, cfg, None));
    h.run_steps(2);
    assert!(h.state().ws.is_none(), "welcome screen");

    h.get_by_label("New project…").click();
    h.run_steps(2);
    assert!(h.state().new_dialog.is_some());
    h.state_mut().new_dialog.as_mut().unwrap().parent = parent.clone();
    // The modal re-centres for a couple of frames while its grid measures
    // the (Nunito) text; click only once it has stopped moving.
    h.run_steps(3);
    h.get_by_label("Project title").click();
    h.get_by_label("Project title").type_text("Quiet Work");
    h.run_steps(2);
    assert_eq!(h.state().new_dialog.as_ref().unwrap().name, "quiet-work", "folder name follows the title");
    h.get_by_label("Choose Empty project").click();
    h.run_steps(2);
    h.get_by_label("Create project").click();
    h.run_steps(3);
    let root = parent.join("quiet-work");
    assert!(h.state().new_dialog.is_none());
    let ws = h.state().ws.as_ref().expect("new thesis opened");
    assert_eq!(ws.ws.root, root);
    assert!(root.join("main.tex").is_file() && !root.join("chapters").exists(), "empty project has no chapters");
    assert!(std::fs::read_to_string(root.join("main.tex")).unwrap().contains("\\title{Quiet Work}"));

    // The menu has the file actions; New thesis from it opens the dialog again.
    h.get_by_label("Menu").click();
    h.run_steps(2);
    for item in ["Open project…", "Open recent", "New file…", "Add paper…", "Import .bib…", "Export PDF…", "Close project", "Quit"] {
        h.get_by_label_contains(item);
    }
    h.get_by_label_contains("New project… ").click();
    h.run_steps(2);
    let d = h.state_mut().new_dialog.as_mut().unwrap();
    assert_eq!(d.parent, parent, "defaults next to the last thesis");
    d.title = "Second".into();
    d.name = "second".into();
    h.run_steps(1);
    h.get_by_label("Create project").click();
    h.run_steps(3);
    let ws = h.state().ws.as_ref().unwrap();
    assert_eq!(ws.ws.root, parent.join("second"));
    assert!(parent.join("second/chapters/introduction.tex").is_file(), "thesis template by default");
    assert_eq!(h.state().config.recent_workspaces[..2], [parent.join("second"), root.clone()]);

    // Close thesis returns to the welcome screen.
    h.get_by_label("Menu").click();
    h.run_steps(2);
    h.get_by_label_contains("Close project").click();
    h.run_steps(2);
    assert!(h.state().ws.is_none());
}

fn editor_text(h: &Harness<'static, ThesisApp>) -> String {
    h.state().ws.as_ref().unwrap().editor.active_doc().unwrap().text.clone()
}

/// ⌘Z / Shift+⌘Z through our own history, including changes the app
/// makes itself (comment toggling), and ⌘S saving + compiling.
#[test]
fn undo_redo_and_save_compiles() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root.clone());
    h.run_steps(3);
    let original = editor_text(&h);
    let editor = h.get_by_label("Editor: main.tex");
    editor.click();
    h.run_steps(2);
    h.get_by_label("Editor: main.tex").type_text("% hello");
    h.run_steps(2);
    let typed = editor_text(&h);
    assert!(typed.contains("% hello"), "typed text");
    // ⌘/ toggles the comment (an app-made change) …
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Slash);
    h.run_steps(2);
    let toggled = editor_text(&h);
    assert_ne!(toggled, typed);
    // … and undo takes it back, then the typing, in order.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(2);
    assert_eq!(editor_text(&h), typed);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(2);
    assert_eq!(editor_text(&h), original);
    h.key_press_modifiers(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Z);
    h.run_steps(2);
    assert_eq!(editor_text(&h), typed, "redo");

    // ⌘S saves and, by default, compiles.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
    h.run_steps(2);
    let saved = std::fs::read_to_string(root.join("main.tex")).unwrap();
    assert_eq!(saved, typed);
    let w = h.state().ws.as_ref().unwrap();
    assert!(!w.editor.any_dirty());
    if crate::compiler::resolve(&w.ws.settings.compile, &w.toolchain).is_ok() {
        assert!(w.job.is_some(), "saving started a compile");
        // a second save during the compile is queued, not dropped
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
        h.run_steps(1);
        assert!(h.state().ws.as_ref().unwrap().compile_queued);
        h.state_mut().ws.as_mut().unwrap().cancel_compile();
    }
}

/// Vim mode, switched on in Settings: normal-mode commands edit the text,
/// u undoes, :w saves, and it can be switched off again.
#[test]
fn vim_mode_in_the_editor() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root.clone());
    h.run_steps(3);
    // Turn it on from Settings > Editor.
    h.get_by_label("Settings").click();
    h.run_steps(2);
    h.get_by_label("Editor").click();
    h.run_steps(2);
    h.get_by_label("Vim mode").click();
    h.run_steps(2);
    assert!(h.state().config.vim_mode);
    h.state_mut().config.compile_on_save = false;
    h.get_by_label("Write").click();
    h.run_steps(2);
    assert!(h.state().ws.as_ref().unwrap().editor.vim.is_some());

    let original = editor_text(&h);
    h.get_by_label("Editor: main.tex").click();
    h.run_steps(2);
    let ed = || "Editor: main.tex";
    // Normal mode: typing letters runs commands instead of inserting.
    h.get_by_label(ed()).type_text("gg");
    h.run_steps(1);
    h.get_by_label(ed()).type_text("dd");
    h.run_steps(2);
    let first_line_gone = original.split_once('\n').unwrap().1.to_string();
    assert_eq!(editor_text(&h), first_line_gone, "dd deletes the first line");
    assert!(h.state().ws.as_ref().unwrap().editor.vim_status().unwrap().contains("NORMAL"));
    h.get_by_label(ed()).type_text("u");
    h.run_steps(2);
    assert_eq!(editor_text(&h), original, "u undoes");
    // Insert mode types, Esc returns to normal mode.
    h.get_by_label(ed()).type_text("O");
    h.run_steps(1);
    assert!(h.state().ws.as_ref().unwrap().editor.vim_status().unwrap().contains("INSERT"));
    h.get_by_label(ed()).type_text("% vim was here");
    h.run_steps(1);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(editor_text(&h).starts_with("% vim was here\n"));
    assert!(h.state().ws.as_ref().unwrap().editor.vim_status().unwrap().contains("NORMAL"));
    // The default shortcuts give way to vim's: ⌘Z and ⌘S do nothing here.
    let before = editor_text(&h);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(2);
    assert_eq!(editor_text(&h), before, "⌘Z is off in vim mode (use u)");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
    h.run_steps(2);
    assert!(h.state().ws.as_ref().unwrap().editor.any_dirty(), "⌘S is off in vim mode (use :w)");
    // :w saves.
    h.get_by_label(ed()).type_text(":w");
    h.run_steps(1);
    assert!(h.query_by_label(":w\u{258f}").is_some(), "the : command line shows in the status bar");
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert!(std::fs::read_to_string(root.join("main.tex")).unwrap().starts_with("% vim was here\n"));

    // Switching it off restores normal typing.
    h.state_mut().config.vim_mode = false;
    h.run_steps(2);
    assert!(h.state().ws.as_ref().unwrap().editor.vim.is_none());
}

/// egui ignores an extra Shift when matching shortcuts; ours must not, or
/// ⌘G would swallow Shift+⌘G and ⌘N would swallow Shift+⌘N.
#[test]
fn shift_shortcuts_are_not_swallowed() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root);
    h.run_steps(3);
    h.key_press_modifiers(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::N);
    h.run_steps(2);
    assert!(h.state().new_dialog.is_none(), "Shift+⌘N is not New thesis");
    assert!(h.state().ws.as_ref().unwrap().form.is_some(), "Shift+⌘N adds a paper");
    h.state_mut().ws.as_mut().unwrap().form = None;
    h.run_steps(1);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::N);
    h.run_steps(2);
    assert!(h.state().new_dialog.is_some(), "⌘N opens New thesis");
}

/// Settings > Shortcuts: add a key to a command, steal one from another
/// command, reject plain letters, cancel with Esc, reset.
#[test]
fn rebinding_shortcuts() {
    use crate::keymap::Command;
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root);
    h.run_steps(3);
    h.get_by_label("Settings").click();
    h.run_steps(2);
    h.get_by_label("Shortcuts").click();
    h.run_steps(2);

    // F7 for "Go to Library".
    h.get_by_label("Add shortcut for Go to Library").click();
    h.run_steps(2);
    assert!(crate::keymap::capturing(&h.ctx), "waiting for a key");
    h.key_press(egui::Key::F7);
    h.run_steps(2);
    assert!(!crate::keymap::capturing(&h.ctx));
    assert_eq!(h.state().config.keybindings.get("view-library"), Some(&vec!["Cmd+2".to_string(), "F7".to_string()]));
    // and it works
    h.get_by_label("Write").click();
    h.run_steps(2);
    h.key_press(egui::Key::F7);
    h.run_steps(2);
    assert_eq!(h.state().ws.as_ref().unwrap().view, crate::app::View::Library);

    // Taking ⌘S away from Save.
    h.get_by_label("Settings").click();
    h.run_steps(2);
    h.get_by_label("Add shortcut for Compile").click();
    h.run_steps(2);
    // a plain letter is refused and capture continues
    h.key_press(egui::Key::K);
    h.run_steps(2);
    assert!(crate::keymap::capturing(&h.ctx));
    assert!(!h.state().config.keybindings.contains_key("compile"));
    // while capturing, ⌘S doesn't save — it becomes the binding
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
    h.run_steps(2);
    let km = crate::keymap::Keymap::from_overrides(&h.state().config.keybindings);
    assert!(km.get(Command::Save).is_empty(), "Save lost ⌘S");
    assert_eq!(km.get(Command::Compile).len(), 3);
    h.get_by_label("Reset Save all (and compile, if enabled)").click();
    h.run_steps(2);
    h.get_by_label("Reset Compile").click();
    h.run_steps(2);
    // Esc cancels a capture without binding anything.
    h.get_by_label("Add shortcut for Quit").click();
    h.run_steps(2);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(!crate::keymap::capturing(&h.ctx));
    // Removing a key.
    let remove = format!("Remove {} from Save all (and compile, if enabled)", crate::keymap::label(&h.ctx, Command::Save));
    h.get_by_label(&remove).click();
    h.run_steps(2);
    assert_eq!(h.state().config.keybindings.get("save"), Some(&vec![]));
    h.get_by_label("Reset all").click();
    h.run_steps(2);
    assert!(h.state().config.keybindings.is_empty(), "{:?}", h.state().config.keybindings);
    // The page says vim's keys aren't edited here, and marks what vim takes over.
    h.get_by_label("Vim keys are not changed here");
    assert!(h.query_by_label("vim: :w").is_none());
    h.state_mut().config.vim_mode = true;
    h.run_steps(2);
    h.get_by_label("vim: :w");
    h.state_mut().config.vim_mode = false;
    h.run_steps(2);
    // Leaving the page drops a pending capture so shortcuts work again.
    h.get_by_label("Add shortcut for Quit").click();
    h.run_steps(2);
    h.get_by_label("Write").click();
    h.run_steps(3);
    assert!(!crate::keymap::capturing(&h.ctx));
}

/// Snippets: add the examples in Settings (saved in the thesis folder),
/// then type a trigger + Tab in the editor and fill the stops with Tab.
#[test]
fn snippets_from_settings_to_editor() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root.clone());
    h.run_steps(3);
    h.get_by_label("Settings").click();
    h.run_steps(2);
    h.get_by_label("Snippets").click();
    h.run_steps(2);
    h.get_by_label("Add examples").click();
    h.run_steps(2);
    let saved = crate::snippets::load(&root).unwrap();
    assert_eq!(saved, crate::snippets::examples(), "saved in the thesis");
    assert!(crate::snippets::path(&root).starts_with(root.join(crate::workspace::META_DIR)));
    // a new, empty snippet shows what's missing
    h.get_by_label("New snippet").click();
    h.run_steps(2);
    h.get_by_label("needs a trigger");
    h.get_by_label("Snippet 1 trigger").click();
    h.run_steps(1);
    h.get_by_label("Snippet 1 trigger").type_text("bf");
    h.run_steps(1);
    h.get_by_label("Snippet 1 body").click();
    h.run_steps(1);
    h.get_by_label("Snippet 1 body").type_text("\\textbf{$1}$0");
    h.run_steps(2);
    assert_eq!(crate::snippets::load(&root).unwrap()[0].trigger, "bf");

    h.get_by_label("Write").click();
    h.run_steps(2);
    h.get_by_label("Editor: main.tex").click();
    h.run_steps(2);
    let before = editor_text(&h);
    h.get_by_label("Editor: main.tex").type_text("\neq");
    h.run_steps(2);
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    let text = editor_text(&h);
    assert!(text.contains("\\begin{equation}\n  E = mc^2\n  \\label{eq:name}\n\\end{equation}\n"), "{text}");
    // the first stop (E = mc^2) is selected: typing replaces it
    h.get_by_label("Editor: main.tex").type_text("a+b");
    h.run_steps(2);
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    h.get_by_label("Editor: main.tex").type_text("sum");
    h.run_steps(2);
    let text = editor_text(&h);
    assert!(text.contains("  a+b\n  \\label{eq:sum}\n\\end{equation}"), "{text}");
    // Shift+Tab goes back a stop, Tab forward again.
    let selected = |h: &Harness<'static, ThesisApp>| {
        let d = h.state().ws.as_ref().unwrap().editor.active_doc().unwrap();
        d.text[d.selection.clone()].to_string()
    };
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Tab);
    h.run_steps(2);
    assert_eq!(selected(&h), "a+b");
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    assert_eq!(selected(&h), "sum");
    // Tab to $0 ends the snippet; then the menu inserts one too.
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    assert!(h.state().ws.as_ref().unwrap().editor.active_doc().unwrap().snippet.is_none());
    // undo takes the whole thing back in a few steps, never past the original
    for _ in 0..6 {
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        h.run_steps(1);
    }
    assert_eq!(editor_text(&h), before);
    h.get_by_label("Snippets").click();
    h.run_steps(2);
    h.get_by_label_contains("Bulleted list").click();
    h.run_steps(2);
    assert!(editor_text(&h).contains("\\begin{itemize}"));

    // Enter takes the highlighted snippet as Tab does…
    h.state_mut().ws.as_mut().unwrap().editor.active_doc_mut().unwrap().snippet = None;
    let end = editor_text(&h).len();
    h.state_mut().ws.as_mut().unwrap().editor.active_doc_mut().unwrap().select(end..end);
    h.run_steps(2);
    h.get_by_label("Editor: main.tex").type_text("\nbf");
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    h.get_by_label("Editor: main.tex").type_text("bold");
    h.run_steps(2);
    assert!(editor_text(&h).ends_with("\n\\textbf{bold}"), "{}", editor_text(&h));
    // …and Shift+Enter is a plain new line, the word left as typed.
    h.state_mut().ws.as_mut().unwrap().editor.active_doc_mut().unwrap().snippet = None;
    let end = editor_text(&h).len();
    h.state_mut().ws.as_mut().unwrap().editor.active_doc_mut().unwrap().select(end..end);
    h.run_steps(2);
    h.get_by_label("Editor: main.tex").type_text("\nbf");
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Enter);
    h.run_steps(2);
    assert!(editor_text(&h).ends_with("\\textbf{bold}\nbf\n"), "{}", editor_text(&h));
}

/// The AI overview button only works with a key and a PDF, and only once.
/// No request is sent: the button is never pressed.
#[test]
fn ai_overview_button_states() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let with_pdf = Library::load(&Workspace::open(&root).unwrap().library_path()).unwrap().papers.iter().any(|p| p.pdf.is_some());
    let config = crate::config::AppConfig {
        theme: crate::theme::ThemeChoice::Dark,
        tour_seen: true,
        ai: crate::ai::AiSettings { api_key: "sk-or-v1-test".into(), model: "openrouter/free".into(), ..Default::default() },
        ..Default::default()
    };
    let mut h = harness_with(dir.path(), root, config);
    h.run_steps(3);
    h.get_by_label("Library").click();
    h.run_steps(2);
    let ids: Vec<(u64, bool)> = h.state().ws.as_ref().unwrap().library.papers.iter().map(|p| (p.id, p.pdf.is_some())).collect();
    let select = |h: &mut Harness<'static, ThesisApp>, id: u64| {
        h.state_mut().ws.as_mut().unwrap().lib_ui.selected = Some(id);
        h.run_steps(2);
    };

    // No PDF attached: disabled.
    let (no_pdf, _) = *ids.iter().find(|(_, pdf)| !pdf).unwrap();
    select(&mut h, no_pdf);
    assert!(h.get_by_label("Write with AI").accesskit_node().is_disabled());

    if with_pdf {
        let (id, _) = *ids.iter().find(|(_, pdf)| *pdf).unwrap();
        select(&mut h, id);
        assert!(!h.get_by_label("Write with AI").accesskit_node().is_disabled(), "PDF and key: enabled");

        // Without a key: disabled.
        if std::env::var(crate::ai::KEY_ENV).is_err() {
            h.state_mut().config.ai.api_key.clear();
            h.run_steps(2);
            assert!(h.get_by_label("Write with AI").accesskit_node().is_disabled(), "no key: disabled");
            h.state_mut().config.ai.api_key = "sk-or-v1-test".into();
        }

        // Already written: disabled, and the saved text is shown.
        let w = h.state_mut().ws.as_mut().unwrap();
        w.library.get_mut(id).unwrap().ai_overview =
            Some(crate::library::AiOverview { text: "Gist: Attention replaces recurrence.".into(), model: "google/gemma-4-31b-it:free".into(), created: 1_700_000_000 });
        h.run_steps(2);
        assert!(h.get_by_label("Write with AI").accesskit_node().is_disabled(), "already written: disabled");
        h.get_by_label("Gist: Attention replaces recurrence.");
        h.get_by_label_contains("Written by google/gemma-4-31b-it:free");
    }
}

/// "Add all" adds every cited key that is missing, with its entry from the
/// project's own .bib files.
#[test]
fn add_all_missing_keys_from_project_bib() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    std::fs::write(root.join("old-refs.bib"), "@article{missing2022, title={Found in a hand-written file}, author={Doe, Jane}, year={2022}}").unwrap();
    let mut h = harness(dir.path(), root.clone());
    h.run_steps(3);
    assert!(step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().is_some_and(|w| w.scan.citations.contains_key("missing2022"))));
    h.get_by_label("Library").click();
    h.run_steps(2);
    h.get_by_label_contains("not in the library").click();
    h.run_steps(10);
    h.get_by_label("➕ Add all (1)").click();
    h.run_steps(2);
    let w = h.state().ws.as_ref().unwrap();
    let p = w.library.papers.iter().find(|p| p.entry.key == "missing2022").expect("added");
    assert_eq!(p.entry.get("title"), "Found in a hand-written file");
    assert_eq!(p.entry.entry_type, "article");
    assert_eq!(w.library.papers.len(), 3);

    // Every paper is cited now; one more that isn't gets marked unused.
    assert!(h.query_by_label("unused").is_none());
    h.state_mut().ws.as_mut().unwrap().library.add(BibEntry { entry_type: "misc".into(), key: "neverCited".into(), ..Default::default() });
    h.run_steps(2);
    assert_eq!(h.query_all_by_label("unused").count(), 1);
}

/// Right-click in the Files tree: rename (an open file and the main file),
/// duplicate, cut and paste into a folder, new folder, and the delete
/// dialog (cancelled: tests leave the Trash alone).
#[test]
fn file_tree_context_menu() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root.clone());
    h.run_steps(3);
    // As the app sees it (macOS temp folders are behind a link).
    let root = h.state().ws.as_ref().unwrap().ws.root.clone();
    let intro = root.join("chapters/introduction.tex");
    h.state_mut().ws.as_mut().unwrap().open_file(&intro, None);
    h.run_steps(2);
    // The tree row comes before the editor tab of the same name.
    let menu = |h: &mut Harness<'static, ThesisApp>, label: &str, item: &str| {
        h.query_all_by_label(label).next().unwrap_or_else(|| panic!("no {label}")).click_secondary();
        h.run_steps(2);
        h.get_by_label(item).click();
        h.run_steps(2);
    };
    let name = |h: &mut Harness<'static, ThesisApp>, text: &str| {
        // The name is selected when the dialog opens: typing replaces it.
        h.event(egui::Event::Text(text.into()));
        h.run_steps(1);
        h.key_press(egui::Key::Enter);
        h.run_steps(3);
    };

    // Rename the open file: only the name was selected, the extension stays.
    menu(&mut h, "introduction.tex", "Rename…");
    name(&mut h, "intro");
    assert!(root.join("chapters/intro.tex").is_file() && !intro.exists());
    let ws = h.state().ws.as_ref().unwrap();
    assert_eq!(ws.editor.active_doc().unwrap().rel, "chapters/intro.tex", "the open tab follows");

    // Renaming the main file updates the setting.
    menu(&mut h, "main.tex", "Rename…");
    name(&mut h, "thesis");
    assert!(root.join("thesis.tex").is_file());
    assert_eq!(h.state().ws.as_ref().unwrap().ws.settings.main_file, "thesis.tex");

    // Duplicate, then cut the copy and paste it into chapters/.
    menu(&mut h, "thesis.tex", "Duplicate");
    assert!(root.join("thesis copy.tex").is_file());
    menu(&mut h, "thesis copy.tex", "Cut");
    menu(&mut h, "chapters", "Paste");
    assert!(root.join("chapters/thesis copy.tex").is_file() && !root.join("thesis copy.tex").exists());

    // A new, empty folder shows in the tree.
    menu(&mut h, "chapters", "New folder…");
    name(&mut h, "drafts");
    assert!(root.join("chapters/drafts").is_dir());
    assert!(h.query_by_label("drafts").is_some());

    // Delete asks first; Cancel keeps the file.
    menu(&mut h, "intro.tex", &format!("Move to {}", crate::file_ops::trash_name()));
    assert!(h.query_by_label_contains("You can restore it").is_some());
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    assert!(root.join("chapters/intro.tex").is_file());
    assert!(h.state().ws.as_ref().unwrap().file_dialog.is_none());
}

/// Settings > Thesis > Main file > "Open file": compiles start from the
/// open file when it is a whole document, from the main file otherwise.
#[test]
fn main_file_can_be_the_open_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    std::fs::write(root.join("poster.tex"), "% A poster\n\\documentclass{article}\n\\begin{document}\nHi\n\\end{document}\n").unwrap();
    let mut h = harness(dir.path(), root.clone());
    h.run_steps(3);
    {
        let w = h.state_mut().ws.as_mut().unwrap();
        w.view = crate::app::View::Settings;
        w.prefs.tab = crate::settings_view::SettingsTab::Thesis;
    }
    h.run_steps(2);
    // The dropdown shows the choice as its value.
    h.get_by_value("main.tex").click();
    h.run_steps(2);
    // "Open file" is the first choice.
    h.get_by_label("Open file").click();
    h.run_steps(2);
    let w = h.state().ws.as_ref().unwrap();
    assert!(w.ws.settings.compile_open_file);
    assert!(h.query_by_value("Open file (else main.tex)").is_some(), "the choice shows, with its fallback");
    let saved = std::fs::read_to_string(w.ws.meta_dir().join("settings.json")).unwrap();
    assert!(saved.contains("\"compile_open_file\": true"), "saved with the thesis");

    // A chapter alone isn't a document: the main file is compiled.
    let root = w.ws.root.clone();
    h.state_mut().ws.as_mut().unwrap().open_file(&root.join("chapters/introduction.tex"), None);
    h.run_steps(2);
    assert_eq!(h.state().ws.as_ref().unwrap().root_file(), "main.tex");
    // A whole document is, and the outline follows it.
    h.state_mut().ws.as_mut().unwrap().open_file(&root.join("poster.tex"), None);
    assert!(step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().is_some_and(|w| w.scanned_root == "poster.tex")));
    assert_eq!(h.state().ws.as_ref().unwrap().root_file(), "poster.tex");

    // Choosing a file again turns "Open file" off.
    {
        let w = h.state_mut().ws.as_mut().unwrap();
        w.view = crate::app::View::Settings;
    }
    h.run_steps(2);
    h.get_by_value("Open file (else main.tex)").click();
    h.run_steps(2);
    h.get_by_label("poster.tex").click();
    h.run_steps(2);
    let s = &h.state().ws.as_ref().unwrap().ws.settings;
    assert!(!s.compile_open_file);
    assert_eq!(s.main_file, "poster.tex");
}

/// Settings > Editor > "Start a new line when typing reaches the edge":
/// typing a long paragraph key by key leaves real line breaks, each line
/// within the editor's width, and the words are all still there.
#[test]
fn typing_past_the_edge_starts_a_new_line() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    std::fs::write(root.join("notes.tex"), "").unwrap();
    let config = crate::config::AppConfig { hard_wrap: true, tour_seen: true, theme: crate::theme::ThemeChoice::Dark, ..Default::default() };
    let mut h = harness_with(dir.path(), root, config);
    h.run_steps(3);
    let root = h.state().ws.as_ref().unwrap().ws.root.clone();
    h.state_mut().ws.as_mut().unwrap().open_file(&root.join("notes.tex"), None);
    h.run_steps(2);
    h.get_by_label("Editor: notes.tex").click();
    h.run_steps(2);
    let typed = "The quick brown fox jumps over the lazy dog. ".repeat(6);
    for c in typed.chars() {
        h.event(egui::Event::Text(c.to_string()));
        h.step();
    }
    h.run_steps(2);
    let text = editor_text(&h);
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines.len() >= 3, "broken into lines: {text:?}");
    let widest = lines.iter().map(|l| l.chars().count()).max().unwrap();
    let narrowest_full = lines[..lines.len() - 1].iter().map(|l| l.chars().count()).min().unwrap();
    assert!(widest - narrowest_full < 12, "lines fill the width evenly: {lines:?}");
    let words = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    assert_eq!(words(&text), words(&typed), "no word lost or split");
    // (The last line ends with the space typed last.)
    let stray: Vec<_> = lines[..lines.len() - 1].iter().filter(|l| l.starts_with(' ') || l.ends_with(' ')).collect();
    assert!(stray.is_empty() && !lines[lines.len() - 1].starts_with(' '), "no stray spaces at the breaks: {lines:?}");
}

/// Enter in a list adds the next `\item`; Enter on an empty one leaves the
/// list; Shift+Enter is a plain new line.
#[test]
fn enter_in_a_list_adds_the_next_item() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let start = "\\begin{itemize}\n  \\item First\n\\end{itemize}\n";
    std::fs::write(root.join("list.tex"), start).unwrap();
    let mut h = harness(dir.path(), root);
    h.run_steps(3);
    let root = h.state().ws.as_ref().unwrap().ws.root.clone();
    h.state_mut().ws.as_mut().unwrap().open_file(&root.join("list.tex"), None);
    h.run_steps(2);
    h.get_by_label("Editor: list.tex").click();
    h.run_steps(2);
    let end_of_first = start.find(" First").unwrap() + " First".len();
    h.state_mut().ws.as_mut().unwrap().editor.active_doc_mut().unwrap().select(end_of_first..end_of_first);
    h.run_steps(2);
    let type_text = |h: &mut Harness<'static, ThesisApp>, s: &str| {
        for c in s.chars() {
            h.event(egui::Event::Text(c.to_string()));
            h.step();
        }
    };

    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    type_text(&mut h, "Second");
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(editor_text(&h), "\\begin{itemize}\n  \\item First\n  \\item Second\n  \\item \n\\end{itemize}\n");
    // Enter on the empty item takes it away again.
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(editor_text(&h), "\\begin{itemize}\n  \\item First\n  \\item Second\n\n\\end{itemize}\n");
    // Back in an item, Shift+Enter gives a plain new line.
    let end_of_second = editor_text(&h).find("Second").unwrap() + "Second".len();
    h.state_mut().ws.as_mut().unwrap().editor.active_doc_mut().unwrap().select(end_of_second..end_of_second);
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(editor_text(&h), "\\begin{itemize}\n  \\item First\n  \\item Second\n\n\n\\end{itemize}\n");
}

/// Press and release the mouse at `pos`, as a real click does (an
/// accessibility click, `node.click()`, skips hit testing).
fn mouse_click(h: &mut Harness<'static, ThesisApp>, pos: egui::Pos2) {
    h.hover_at(pos);
    h.run_steps(2);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        h.step();
    }
    h.run_steps(2);
}

/// Two clicks at `pos` in quick succession. kittest runs a frame for each
/// event, so the harness needs a short step (see [`harness_with_step`]) for
/// the four events to fit in egui's 0.3 s double-click window.
fn mouse_double_click(h: &mut Harness<'static, ThesisApp>, pos: egui::Pos2) {
    h.hover_at(pos);
    h.run_steps(2);
    for pressed in [true, false, true, false] {
        h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
    }
    h.step();
    h.run_steps(2);
}

/// Like Overleaf: double-click in the PDF jumps to the source line (and
/// highlights it), double-click on a source line shows it in the PDF.
#[test]
fn double_click_syncs_between_source_and_pdf() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let config = crate::config::AppConfig { tour_seen: true, ..Default::default() };
    let mut h = harness_with_step(dir.path(), root.clone(), config, 1.0 / 60.0);
    h.run_steps(3);
    let w = h.state().ws.as_ref().unwrap();
    if crate::compiler::resolve(&w.ws.settings.compile, &w.toolchain).is_err() {
        return; // no TeX here
    }
    assert!(compile_and_wait(&mut h), "compile finished");
    assert!(step_until(&mut h, Duration::from_secs(10), |a| a.ws.as_ref().is_some_and(|w| w.synctex.is_some() && w.preview.page_count() > 0)));
    h.run_steps(5);

    // PDF → source: double-click inside the first page of the preview.
    let preview = h.state().ws.as_ref().unwrap().anchors[&crate::tour::Anchor::Preview];
    let on_page = egui::pos2(preview.center().x, preview.top() + 260.0);
    {
        let doc = h.state_mut().ws.as_mut().unwrap().editor.active_doc_mut().unwrap();
        doc.flash = None;
    }
    mouse_double_click(&mut h, on_page);
    let ws = h.state().ws.as_ref().unwrap();
    let doc = ws.editor.active_doc().unwrap();
    let (line, _) = doc.flash.expect("the source line is highlighted");
    assert_eq!(doc.cursor_line(), line, "the cursor is on the line the PDF came from");
    assert!(ws.toasts.0.is_empty(), "no message");

    // Source → PDF: double-click a word in the file the jump opened.
    let label = format!("Editor: {}", doc.rel);
    assert!(ws.preview.flash().is_none());
    let editor = h.get_by_label(&label).rect();
    // Let the last click age, or egui counts the next two as a triple-click.
    h.run_steps(30);
    mouse_double_click(&mut h, egui::pos2(editor.left() + 70.0, editor.top() + 40.0));
    let ws = h.state().ws.as_ref().unwrap();
    assert!(ws.preview.flash().is_some(), "the PDF shows the line");
}

#[test]
fn source_control_diff_opens_with_the_mouse() {
    let Some(bin) = crate::git::find_git() else { return };
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let g = crate::git::Git::init(bin, &root).unwrap();
    g.set_identity("A. Student", "student@example.invalid").unwrap();
    g.run(&["config", "commit.gpgsign", "false"]).unwrap();
    g.commit("Set up the thesis", true).unwrap();
    std::fs::write(root.join("chapters/results.tex"), "\\chapter{Results}\nAccuracy improves by 3 points.\n").unwrap();
    let mut h = harness(dir.path(), root.clone());
    h.run_steps(3);
    h.get_by_label("Source control").click();
    step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().is_some_and(|w| w.git.change_count() == 1));
    h.run_steps(3);

    let row = h.get_by_label("chapters/results.tex").rect();
    mouse_click(&mut h, row.left_center() + egui::vec2(40.0, 0.0));
    assert_eq!(
        h.state().ws.as_ref().unwrap().git_ui.selection,
        Some(crate::git_view::GitSelection::File { path: "chapters/results.tex".into(), staged: false }),
        "clicking a changed file selects it"
    );
    let has_diff = |a: &ThesisApp| a.ws.as_ref().is_some_and(|w| w.git_ui.diff.as_ref().is_some_and(|(_, d)| d.as_ref().is_ok_and(|d| d.contains("+Accuracy improves"))));
    assert!(step_until(&mut h, Duration::from_secs(5), has_diff), "and loads its diff: {:?}", h.state().ws.as_ref().unwrap().git_ui.diff);

    let commit = h.get_by_label("Set up the thesis").rect();
    mouse_click(&mut h, commit.center());
    assert!(matches!(h.state().ws.as_ref().unwrap().git_ui.selection, Some(crate::git_view::GitSelection::Commit { .. })), "clicking a commit selects it");
}

#[test]
fn editor_toolbar_scrolls_instead_of_overlapping() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root);
    let rect = |h: &Harness<'static, ThesisApp>, label: &str| h.get_by_label(label).rect();
    let wheel = |h: &mut Harness<'static, ThesisApp>, at: egui::Pos2| {
        h.hover_at(at);
        h.run_steps(2);
        for _ in 0..15 {
            h.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -40.0),
                modifiers: egui::Modifiers::NONE,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
            });
            h.step();
        }
        h.run_steps(10);
        // Away from the toolbar: its tooltips repeat the button names.
        h.hover_at(egui::pos2(400.0, 400.0));
        h.run_steps(2);
    };

    // Narrow, without the file list: Wrap / Problems / PDF / Chatbot stay on the
    // right, the tools between scroll.
    // (The PDF keeps its share of the window, so the editor is this narrow
    // only in a small window.)
    h.state_mut().ws.as_mut().unwrap().show_files = false;
    h.set_size(egui::vec2(520.0, 700.0));
    h.run_steps(5);
    let compile = rect(&h, "Compile");
    let wrap = rect(&h, "Wrap");
    let pdf = rect(&h, "PDF");
    assert!(compile.right() < wrap.left() && wrap.right() < pdf.left(), "Compile, then the toggles: {compile:?} {wrap:?} {pdf:?}");
    let cite = rect(&h, "Cite");
    assert!(cite.left() > compile.right() && cite.right() < wrap.left(), "the first tool shows: {cite:?}");
    let snippets = rect(&h, "Snippets");
    assert!(snippets.right() > wrap.left(), "too narrow for every tool here: {snippets:?}");
    wheel(&mut h, cite.center());
    let moved = rect(&h, "Snippets");
    assert!(moved.left() < snippets.left() - 20.0, "the wheel scrolls the tools: {snippets:?} → {moved:?}");
    assert_eq!(rect(&h, "Wrap"), wrap, "the toggles stay put");

    // Narrower still: even the toggles don't fit, so they
    // scroll along after the tools. Nothing ever covers Compile.
    h.set_size(egui::vec2(440.0, 700.0));
    h.run_steps(5);
    let compile = rect(&h, "Compile");
    for label in ["Cite", "Wrap", "PDF"] {
        let r = rect(&h, label);
        assert!(r.left() > compile.right(), "{label} after Compile: {r:?} vs {compile:?}");
    }
    let pdf = rect(&h, "PDF");
    assert!(rect(&h, "Wrap").left() > rect(&h, "Snippets").right() && pdf.left() > rect(&h, "Wrap").right(), "tools, then Wrap, Problems, PDF");
    let cite = rect(&h, "Cite").center();
    wheel(&mut h, cite);
    assert!(rect(&h, "PDF").left() < pdf.left() - 20.0, "the wheel brings the toggles into view");
}

#[test]
fn source_control_panel_keeps_room_for_the_diff() {
    let Some(bin) = crate::git::find_git() else { return };
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let g = crate::git::Git::init(bin, &root).unwrap();
    g.set_identity("A. Student", "student@example.invalid").unwrap();
    g.run(&["config", "commit.gpgsign", "false"]).unwrap();
    g.commit("Set up the thesis", true).unwrap();
    g.add_remote("origin", "https://codeberg.org/someone/a-rather-long-repository-name-for-a-thesis.git").unwrap();
    std::fs::write(root.join("chapters/results.tex"), "\\chapter{Results}\nAccuracy improves by 3 points.\n").unwrap();
    // A larger interface, as on a Windows laptop at 150 %.
    let config = crate::config::AppConfig { theme: crate::theme::ThemeChoice::Light, tour_seen: true, ui_zoom: 1.3, ..Default::default() };
    let mut h = harness_with(dir.path(), root, config);
    h.run_steps(3);
    h.get_by_label("Source control").click();
    step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().is_some_and(|w| w.git.change_count() == 1 && !w.git.remotes.is_empty()));
    h.run_steps(200);
    let hint = h.get_by_label("Select a changed file or a commit to see what changed.").rect();
    assert!(hint.width() > 300.0, "the diff area keeps its room: {hint:?}");
    // The panel stays at its usual width (340 + the sidebar), not merely
    // under the 60 % cap: nothing in it asks for more room than it has.
    assert!(hint.left() < 56.0 + 340.0 + 30.0, "the panel didn't grow: diff area starts at {}", hint.left());
}

#[test]
fn settings_from_the_welcome_screen() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let cfg = dir.path().join("config.json");
    crate::config::AppConfig { theme: crate::theme::ThemeChoice::Dark, tour_seen: true, ..Default::default() }.save(&cfg).unwrap();
    let cfg2 = cfg.clone();
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_eframe(move |cc| ThesisApp::with_config(cc, cfg2, None));
    h.run_steps(2);
    assert!(h.state().ws.is_none(), "welcome screen");

    h.get_by_label("Settings").click();
    h.run_steps(2);
    assert!(h.state().welcome_settings);
    // Only the settings for every thesis: a thesis's own need one open.
    assert_eq!(h.query_all_by_label("Personalization").count(), 2, "the tab, and its page");
    for tab in ["Project", "Compiler", "Snippets"] {
        assert!(h.query_by_label(tab).is_none(), "{tab} needs a thesis");
    }
    h.get_by_label("Editor").click();
    h.run_steps(2);
    assert!(h.state().config.show_line_numbers);
    h.get_by_label("Show line numbers").click();
    h.run_steps(2);
    assert!(!h.state().config.show_line_numbers);
    assert!(!crate::config::AppConfig::load(&cfg).show_line_numbers, "saved");
    // Help, without a thesis: no tour, but updates and the spine command.
    h.get_by_label("Help").click();
    h.run_steps(2);
    assert!(h.query_by_label("Take the tour").is_none());
    h.get_by_label_contains("You have Spine");

    // Back to New / Open.
    h.get_by_label("Close settings").click();
    h.run_steps(2);
    assert!(!h.state().welcome_settings);
    h.get_by_label("New project…");

    // Opening a thesis takes the settings state along: Help is still the tab.
    h.state_mut().open_workspace(&egui::Context::default(), &root);
    h.run_steps(2);
    let w = h.state_mut().ws.as_mut().expect("thesis opened");
    assert_eq!(w.prefs.tab, crate::settings_view::SettingsTab::Help);
    assert!(!w.editor.line_numbers, "the editor uses the setting");
    w.view = crate::app::View::Settings;
    h.run_steps(2);
    h.get_by_label("Take the tour");
    h.get_by_label("Project").click();
    h.run_steps(2);
    h.get_by_label("Main file");
}

#[test]
fn new_thesis_can_be_cloned_from_git() {
    let Some(bin) = crate::git::find_git() else { return };
    let dir = tempfile::tempdir().unwrap();
    let base = crate::fsutil::canonicalize(dir.path()).unwrap();
    // A thesis in a repository somewhere else (a local path stands in for a server).
    let source = base.join("src/phd-thesis");
    std::fs::create_dir_all(&source).unwrap();
    let g = crate::git::Git::init(bin, &source).unwrap();
    g.set_identity("Test Writer", "test@example.invalid").unwrap();
    g.run(&["config", "commit.gpgsign", "false"]).unwrap();
    std::fs::write(source.join("main.tex"), "\\documentclass{report}\n\\begin{document}\nCloned\n\\end{document}\n").unwrap();
    g.commit("first", true).unwrap();
    let parent = base.join("theses");
    std::fs::create_dir(&parent).unwrap();

    let cfg = dir.path().join("config.json");
    crate::config::AppConfig { theme: crate::theme::ThemeChoice::Dark, tour_seen: true, ..Default::default() }.save(&cfg).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_eframe(move |cc| ThesisApp::with_config(cc, cfg, None));
    h.run_steps(2);
    h.get_by_label("New project…").click();
    h.run_steps(2);
    h.state_mut().new_dialog.as_mut().unwrap().parent = parent.clone();
    // Let the modal stop re-centring before clicking in it.
    h.run_steps(3);
    h.get_by_label("Clone from git").click();
    h.run_steps(3);
    assert_eq!(h.state().new_dialog.as_ref().unwrap().mode, crate::new_thesis::Mode::Clone);
    h.get_by_label("Repository address").click();
    h.get_by_label("Repository address").type_text(&source.to_string_lossy());
    h.run_steps(2);
    assert_eq!(h.state().new_dialog.as_ref().unwrap().clone_name, "phd-thesis", "folder name follows the address");
    h.get_by_label("Clone").click();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while h.state().ws.is_none() {
        assert!(std::time::Instant::now() < deadline, "timed out waiting for the clone");
        std::thread::sleep(std::time::Duration::from_millis(50));
        h.run_steps(1);
    }
    let root = parent.join("phd-thesis");
    assert!(h.state().new_dialog.is_none());
    assert_eq!(h.state().ws.as_ref().unwrap().ws.root, root);
    assert!(std::fs::read_to_string(root.join("main.tex")).unwrap().contains("Cloned"));
    assert!(root.join(".git").exists(), "a repository, ready to push and pull");
}

/// Stands in for the AI in tests: checks the selection was sent and
/// answers with a correction in a code block.
fn fake_ask(_access: &crate::ai::Access, body: &serde_json::Value, on_text: &mut dyn FnMut(&str) -> bool) -> Result<(String, String), String> {
    let last = body["messages"].as_array().and_then(|m| m.last()).and_then(|m| m["content"].as_str()).unwrap_or("");
    if !last.starts_with("Fix the grammar") || !last.contains("<<<\nTheir are two results.\n>>>") {
        return Err(format!("unexpected question: {last:?}"));
    }
    let answer = "Corrected:\n```latex\nThere are two results.\n```\nChanged \"Their\" to \"There\".";
    // Streamed in pieces, as providers send it.
    for piece in answer.split_inclusive(' ') {
        on_text(piece);
    }
    Ok((answer.into(), "test/model".into()))
}

/// Ask AI: select a sentence, ask about it, insert the corrected text.
#[test]
fn ask_ai_about_the_selection_and_insert_the_answer() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    std::fs::write(root.join("notes.tex"), "Intro.\nTheir are two results.\nEnd.\n").unwrap();
    let config = crate::config::AppConfig {
        tour_seen: true,
        ai: crate::ai::AiSettings { api_key: "sk-or-v1-test".into(), model: "openrouter/free".into(), ..Default::default() },
        ..Default::default()
    };
    let mut h = harness_with(dir.path(), root, config);
    h.run_steps(3);
    let root = h.state().ws.as_ref().unwrap().ws.root.clone();
    h.state_mut().ws.as_mut().unwrap().open_file(&root.join("notes.tex"), None);
    h.state_mut().ws.as_mut().unwrap().assistant.ask = fake_ask;
    h.run_steps(2);
    h.get_by_label("Editor: notes.tex").click();
    h.run_steps(2);
    let sentence = "Intro.\n".len().."Intro.\nTheir are two results.".len();
    h.state_mut().ws.as_mut().unwrap().editor.active_doc_mut().unwrap().select(sentence.clone());
    h.run_steps(3);
    assert_eq!(h.state().ws.as_ref().unwrap().editor.active_doc().unwrap().selection, sentence);

    h.get_by_label("Chatbot").click();
    h.run_steps(3);
    assert!(h.state().ws.as_ref().unwrap().show_assistant);
    h.get_by_label("Include notes.tex, line 2 (selected)");
    for c in "Fix the grammar".chars() {
        h.event(egui::Event::Text(c.to_string()));
        h.step();
    }
    h.key_press(egui::Key::Enter);
    let answered = step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().is_some_and(|w| !w.assistant.busy()));
    let w = h.state().ws.as_ref().unwrap();
    assert!(answered && w.assistant.error.is_none(), "answered: {:?}", w.assistant.error);
    assert_eq!(w.assistant.messages.len(), 2);
    assert!(w.assistant.input.is_empty(), "the box is emptied for the next question");
    h.run_steps(2);
    // The answer shows what it changes in the sentence sent, word by word.
    h.get_by_label("Proposed change");
    h.get_by_label("TheirThere are two results.");
    h.get_by_label("Result").click();
    h.run_steps(2);
    h.get_by_label("There are two results.");
    // Apply finds the sentence even when the cursor has moved on.
    h.state_mut().ws.as_mut().unwrap().editor.active_doc_mut().unwrap().select(0..0);
    h.run_steps(3);
    h.get_by_label("Apply change").click();
    h.run_steps(2);
    assert_eq!(editor_text(&h), "Intro.\nThere are two results.\nEnd.\n", "the correction replaced the sentence it rewrites");
    // The editor shows the change, to keep or undo.
    h.get_by_label_contains("Chatbot change");
    h.get_by_label("Undo").click();
    h.run_steps(2);
    assert_eq!(editor_text(&h), "Intro.\nTheir are two results.\nEnd.\n", "undone");
    assert!(h.state().ws.as_ref().unwrap().editor.active_doc().unwrap().review.is_none());

    h.get_by_label("New chat").click();
    h.run_steps(2);
    let w = h.state().ws.as_ref().unwrap();
    assert!(w.assistant.messages.is_empty());
    assert_eq!(w.assistant.past.len(), 1, "kept in History");
    let saved = std::fs::read_to_string(w.ws.meta_dir().join("chats.json")).unwrap();
    assert!(saved.contains("Fix the grammar"), "kept in the project");

    // One click on the selection: no typing.
    h.state_mut().ws.as_mut().unwrap().editor.active_doc_mut().unwrap().select(sentence.clone());
    h.run_steps(3);
    h.get_by_label("Fix grammar").click();
    let answered = step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().is_some_and(|w| !w.assistant.busy() && w.assistant.messages.len() == 2));
    assert!(answered, "asked at once: {:?}", h.state().ws.as_ref().unwrap().assistant.error);
}

/// With animations on, the PDF panel slides in over about a tenth of a
/// second (the editor narrows bit by bit); off, it's there at once.
#[test]
fn panels_slide_in_quickly_with_animations_on() {
    for animations in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let root = demo_workspace(dir.path());
        let config = crate::config::AppConfig { tour_seen: true, animations, ..Default::default() };
        let mut h = harness_with_step(dir.path(), root, config, 1.0 / 60.0);
        h.run_steps(5);
        let width = |h: &Harness<'static, ThesisApp>| h.get_by_label("Editor: main.tex").rect().width();
        let pdf = |h: &Harness<'static, ThesisApp>| h.get_all_by_label("PDF").find(|n| n.accesskit_node().role() == egui::accesskit::Role::Button).expect("the PDF button").click();
        assert!(h.state().ws.as_ref().unwrap().show_preview);
        pdf(&h);
        h.run_steps(30);
        let without = width(&h);
        pdf(&h);
        h.run_steps(30);
        let with = width(&h);
        assert!(with < without - 200.0, "the PDF takes room: {with} vs {without}");

        // Again, frame by frame.
        pdf(&h);
        h.run_steps(30);
        pdf(&h);
        let mut widths = Vec::new();
        for _ in 0..12 {
            h.step();
            widths.push(width(&h));
        }
        let between = widths.iter().filter(|&&w| w < without - 1.0 && w > with + 1.0).count();
        if animations {
            assert!(between >= 3, "slides in over several frames: {widths:?}");
            let last_between = widths.iter().rposition(|&w| w > with + 1.0).unwrap();
            assert!(last_between <= 9, "done in about a tenth of a second (6 frames at 60 fps): {widths:?}");
        } else {
            assert_eq!(between, 0, "at once: {widths:?}");
        }
    }
}

/// Settings > Editor: Tab inserts spaces, as many as chosen; Tab and
/// Shift+Tab indent and outdent selected lines.
#[test]
fn tab_inserts_spaces_when_chosen() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    std::fs::write(root.join("notes.tex"), "one\ntwo\nthree\n").unwrap();
    let mut h = harness(dir.path(), root.clone());
    h.run_steps(3);
    let text = |h: &Harness<'static, ThesisApp>| h.state().ws.as_ref().unwrap().editor.active_doc().unwrap().text.clone();
    let caret = |h: &mut Harness<'static, ThesisApp>, at: std::ops::Range<usize>| {
        h.state_mut().ws.as_mut().unwrap().editor.active_doc_mut().unwrap().select(at);
        h.run_steps(2);
    };

    // A tab, as before.
    let root = h.state().ws.as_ref().unwrap().ws.root.clone();
    h.state_mut().ws.as_mut().unwrap().open_file(&root.join("notes.tex"), None);
    h.run_steps(2);
    h.get_by_label("Editor: notes.tex").click();
    h.run_steps(2);
    caret(&mut h, 0..0);
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    assert_eq!(text(&h), "\tone\ntwo\nthree\n");
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Tab);
    h.run_steps(2);
    assert_eq!(text(&h), "one\ntwo\nthree\n", "Shift+Tab takes it away");

    // Spaces, 4 of them.
    h.get_by_label("Settings").click();
    h.run_steps(2);
    h.get_by_label("Editor").click();
    h.run_steps(2);
    assert!(h.query_by_label("Spaces per Tab").is_none(), "only with spaces");
    h.get_by_label("Inserts spaces").click();
    h.run_steps(2);
    assert!(h.state().config.indent_with_spaces);
    let number = |h: &Harness<'static, ThesisApp>| {
        let n = h.get_all_by_label("Spaces per Tab").find(|n| n.accesskit_node().role() == egui::accesskit::Role::SpinButton);
        n.expect("the number").rect().center()
    };
    // Click the number to type one.
    let at = number(&h);
    h.event(egui::Event::PointerMoved(at));
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
    h.step();
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.event(egui::Event::Text("4".into()));
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().config.indent_spaces, 4);

    h.get_by_label("Write").click();
    h.run_steps(3);
    caret(&mut h, 2..2);
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    assert_eq!(text(&h), "on  e\ntwo\nthree\n", "to the next multiple of 4");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(2);
    assert_eq!(text(&h), "one\ntwo\nthree\n", "one undo step");

    // The selected lines, all at once; Shift+Tab takes them back.
    caret(&mut h, 1..9);
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    assert_eq!(text(&h), "    one\n    two\n    three\n");
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    assert_eq!(text(&h), "        one\n        two\n        three\n", "the lines are still selected");
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Tab);
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Tab);
    h.run_steps(2);
    assert_eq!(text(&h), "one\ntwo\nthree\n");

    // The guides can be turned off.
    assert!(h.state().ws.as_ref().unwrap().editor.indent_guides);
    h.get_by_label("Settings").click();
    h.run_steps(2);
    // (Settings opens where it was left, on Editor.)
    h.get_by_label("Show indentation guides").click();
    h.run_steps(2);
    assert!(!h.state().ws.as_ref().unwrap().editor.indent_guides);
}

#[test]
#[ignore = "needs a GPU; writes target/ui-screenshots/indent-guides-*.png"]
fn indent_guides_screenshots() {
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/ui-screenshots");
    std::fs::create_dir_all(&out).unwrap();
    for (name, theme) in [("dark", crate::theme::ThemeChoice::Dark), ("light", crate::theme::ThemeChoice::Light)] {
        let dir = tempfile::tempdir().unwrap();
        let root = demo_workspace(dir.path());
        std::fs::write(
            root.join("notes.tex"),
            "\\section{Results}\n\\begin{itemize}\n  \\item The first finding, which is long enough to wrap onto a second row on screen so the guides stop there.\n  \\item A nested list:\n  \\begin{enumerate}\n    \\item one\n\n    \\item two\n    \\begin{equation}\n      E = mc^2\n    \\end{equation}\n  \\end{enumerate}\n\\end{itemize}\n",
        )
        .unwrap();
        let mut h = harness_with_theme(dir.path(), root, theme);
        h.run_steps(3);
        let root = h.state().ws.as_ref().unwrap().ws.root.clone();
        h.state_mut().ws.as_mut().unwrap().open_file(&root.join("notes.tex"), None);
        h.run_steps(3);
        h.render().unwrap().save(out.join(format!("indent-guides-{name}.png"))).unwrap();
    }
}

#[test]
#[ignore = "needs a GPU; writes target/ui-screenshots/ask-ai-*.png"]
fn ask_ai_screenshots() {
    use crate::assistant::{Attachment, Message, Role};
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/ui-screenshots");
    std::fs::create_dir_all(&out).unwrap();
    for (name, theme) in [("dark", crate::theme::ThemeChoice::Dark), ("light", crate::theme::ThemeChoice::Light)] {
        let dir = tempfile::tempdir().unwrap();
        let root = demo_workspace(dir.path());
        let config = crate::config::AppConfig {
            theme,
            tour_seen: true,
            ai: crate::ai::AiSettings { api_key: "sk-or-v1-test".into(), model: "openrouter/free".into(), ..Default::default() },
            ..Default::default()
        };
        let mut h = harness_with(dir.path(), root, config);
        h.run_steps(3);
        let w = h.state_mut().ws.as_mut().unwrap();
        w.set_assistant_shown(true);
        w.assistant.messages = vec![
            Message {
                role: Role::User,
                text: "Is this sentence correct?".into(),
                attachments: vec![Attachment { label: "chapters/introduction.tex, line 3 (selected)".into(), text: "Transformers \\citep{vaswani2017attention} changed NLP.".into() }],
                model: None,
            },
            Message {
                role: Role::Assistant,
                text: "Almost. \"changed NLP\" reads better as \"have changed natural language processing\":\n```latex\nTransformers \\citep{vaswani2017attention} have changed natural language processing.\n```\n- Present perfect: the change still matters.\n- Spell out NLP the first time.".into(),
                attachments: Vec::new(),
                model: Some("google/gemma-4-31b-it:free".into()),
            },
        ];
        w.assistant.input = "And how do I add a footnote?".into();
        h.run_steps(4);
        h.render().unwrap().save(out.join(format!("ask-ai-{name}.png"))).unwrap();

        // Two passages added for the next question.
        let w = h.state_mut().ws.as_mut().unwrap();
        for (label, text) in [("chapters/intro.tex, lines 3–5", "Their are two results."), ("chapters/methods.tex (whole file)", "\\chapter{Methods}\n\\begin{tabular}{ll}")] {
            w.assistant.pin(crate::assistant::Attachment { label: label.into(), text: text.into() });
        }
        w.assistant.pin(crate::assistant::Attachment { label: "chapters/results.tex (whole file)".into(), text: "The results. ".repeat(2000) });
        w.assistant.input = "Are these consistent?".into();
        // A change the chatbot made, shown in the editor.
        w.editor.replace_passage("\\title{Learning Things Offline}", "\\title{Learning Without a Network}");
        h.run_steps(10);
        h.render().unwrap().save(out.join(format!("ask-ai-added-{name}.png"))).unwrap();
        h.state_mut().ws.as_mut().unwrap().assistant.pinned.clear();

        // A key the provider refused.
        let w = h.state_mut().ws.as_mut().unwrap();
        w.assistant.input.clear();
        w.assistant.error = Some("OpenRouter didn't accept the API key. Check it in Settings > AI.\n• This looks like a key from Groq (gsk_…), but OpenRouter is chosen. Choose Groq as the provider, or paste a key from OpenRouter (sk-or-v1-…).\n• Check at openrouter.ai/settings/keys that the key still exists: a deleted or regenerated key stops working at once.\n\nDetails: OpenRouter answered with error 401: “User not found.”".into());
        h.run_steps(4);
        h.render().unwrap().save(out.join(format!("ask-ai-error-{name}.png"))).unwrap();
        h.state_mut().ws.as_mut().unwrap().assistant.error = None;

        // Settings > AI with Groq chosen.
        h.state_mut().config.ai.provider = crate::ai::Provider::Groq;
        let w = h.state_mut().ws.as_mut().unwrap();
        w.view = View::Settings;
        w.prefs.tab = crate::settings_view::SettingsTab::Ai;
        h.run_steps(4);
        h.render().unwrap().save(out.join(format!("settings-ai-groq-{name}.png"))).unwrap();
    }
}

/// Settings > AI switches between OpenRouter and Groq, each with its own key;
/// Ask AI then says where questions go.
#[test]
fn groq_can_be_chosen_in_settings() {
    if std::env::var(crate::ai::GROQ_KEY_ENV).is_ok() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let config = crate::config::AppConfig {
        tour_seen: true,
        ai: crate::ai::AiSettings { api_key: "sk-or-v1-test".into(), ..Default::default() },
        ..Default::default()
    };
    let mut h = harness_with(dir.path(), root, config);
    h.run_steps(3);
    {
        let w = h.state_mut().ws.as_mut().unwrap();
        w.view = View::Settings;
        w.prefs.tab = crate::settings_view::SettingsTab::Ai;
    }
    h.run_steps(2);
    h.get_by_label("OpenRouter API key");
    h.get_by_label("Groq").click();
    h.run_steps(2);
    assert_eq!(h.state().config.ai.provider, crate::ai::Provider::Groq);
    h.get_by_label("Groq API key");
    h.get_by_label_contains("Create a free key at console.groq.com");
    assert!(h.state().ws.as_ref().unwrap().ai.key().is_none(), "the OpenRouter key isn't used for Groq");

    h.state_mut().config.ai.groq_key = "gsk_test".into();
    h.run_steps(2);
    let w = h.state_mut().ws.as_mut().unwrap();
    assert_eq!(w.ai.access(), Some(crate::ai::Access { provider: crate::ai::Provider::Groq, key: "gsk_test".into(), from_env: false }), "the thesis follows the preference");
    w.view = View::Write;
    w.set_assistant_shown(true);
    h.run_steps(3);
    h.get_by_label(&format!("Sent to Groq ({}) only when you press Send.", crate::ai::GROQ_DEFAULT_MODEL));
}

/// Going to another view and back to Write keeps the editor's cursor (and
/// selection) and the keyboard in it, so typing goes on where it was.
#[test]
fn the_cursor_survives_a_trip_to_the_library() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    std::fs::write(root.join("notes.tex"), "First line.\nSecond line.\nThird line.\n").unwrap();
    let mut h = harness_with(dir.path(), root, crate::config::AppConfig { tour_seen: true, ..Default::default() });
    h.run_steps(3);
    let root = h.state().ws.as_ref().unwrap().ws.root.clone();
    h.state_mut().ws.as_mut().unwrap().open_file(&root.join("notes.tex"), None);
    h.run_steps(2);
    h.get_by_label("Editor: notes.tex").click();
    h.run_steps(2);
    // The caret after "Second", or a selection of "line" on the third line.
    let after_second = "First line.\nSecond".len();
    let third_line = "First line.\nSecond line.\nThird ".len();
    for (what, range) in [("caret", after_second..after_second), ("selection", third_line..third_line + 4)] {
        h.state_mut().ws.as_mut().unwrap().editor.active_doc_mut().unwrap().select(range.clone());
        h.run_steps(3);
        for view in ["Library", "Source control", "Whiteboard"] {
            h.get_by_label(view).click();
            h.run_steps(3);
            h.get_by_label("Write").click();
            h.run_steps(3);
            let w = h.state().ws.as_ref().unwrap();
            let doc = w.editor.active_doc().unwrap();
            let id = doc.id();
            assert!(h.ctx.memory(|m| m.has_focus(id)), "{what}, back from {view}: the keyboard is in the editor");
            assert_eq!(doc.selection, range, "{what}, back from {view}");
        }
    }
    // Typing goes where the caret was.
    h.state_mut().ws.as_mut().unwrap().editor.active_doc_mut().unwrap().select(after_second..after_second);
    h.run_steps(3);
    h.get_by_label("Library").click();
    h.run_steps(3);
    h.get_by_label("Write").click();
    h.run_steps(3);
    h.event(egui::Event::Text("!".into()));
    h.run_steps(2);
    assert_eq!(h.state().ws.as_ref().unwrap().editor.active_doc().unwrap().text, "First line.\nSecond! line.\nThird line.\n");

    // With the shortcuts too.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Num2);
    h.run_steps(3);
    assert_eq!(h.state().ws.as_ref().unwrap().view, View::Library);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Num1);
    h.run_steps(3);
    h.event(egui::Event::Text("?".into()));
    h.run_steps(2);
    assert_eq!(h.state().ws.as_ref().unwrap().editor.active_doc().unwrap().text, "First line.\nSecond!? line.\nThird line.\n");

    // Not in the editor when leaving (Outline clicked): it doesn't take the keyboard back.
    h.get_by_label("Outline").click();
    h.run_steps(2);
    h.get_by_label("Library").click();
    h.run_steps(3);
    h.get_by_label("Write").click();
    h.run_steps(3);
    let id = h.state().ws.as_ref().unwrap().editor.active_doc().unwrap().id();
    assert!(!h.ctx.memory(|m| m.has_focus(id)), "the keyboard stays where the user left it");
}

/// Whole files go to Ask AI from the Files menu, the editor's menu and the
/// panel's "+ Add file", with unsaved changes; long ones are cut.
#[test]
fn whole_files_can_be_added_to_ask_ai() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    std::fs::write(root.join("notes.tex"), "Saved line.\n").unwrap();
    std::fs::write(root.join("long.tex"), "word ".repeat(10_000)).unwrap();
    let ai = crate::ai::AiSettings { api_key: "sk-or-v1-test".into(), ..Default::default() };
    let mut h = harness_with(dir.path(), root, crate::config::AppConfig { tour_seen: true, ai, ..Default::default() });
    h.run_steps(3);
    let root = h.state().ws.as_ref().unwrap().ws.root.clone();
    {
        let w = h.state_mut().ws.as_mut().unwrap();
        w.refresh_tree();
        w.open_file(&root.join("notes.tex"), None);
        // Not saved yet: Ask AI still gets it.
        w.editor.active_doc_mut().unwrap().text.push_str("Unsaved line.\n");
    }
    h.run_steps(2);
    let pinned = |h: &Harness<'static, ThesisApp>| h.state().ws.as_ref().unwrap().assistant.pinned.iter().map(|a| a.label.clone()).collect::<Vec<_>>();

    // Files: right-click a file.
    h.query_all_by_label("introduction.tex").next().expect("in Files").click_secondary();
    h.run_steps(2);
    h.get_by_label("Add to Chatbot").click();
    h.run_steps(3);
    assert!(h.state().ws.as_ref().unwrap().show_assistant, "Ask AI opens");
    assert_eq!(pinned(&h), vec!["chapters/introduction.tex (whole file)"]);
    let intro = &h.state().ws.as_ref().unwrap().assistant.pinned[0].text;
    assert!(intro.starts_with("\\chapter{Introduction}") && intro.contains("\\section{Contributions}"), "all of it");

    // The editor: right-click.
    h.get_by_label("Editor: notes.tex").click_secondary();
    h.run_steps(2);
    h.get_by_label("Add whole file to Chatbot").click();
    h.run_steps(3);
    assert_eq!(pinned(&h)[1], "notes.tex (whole file)");
    assert_eq!(h.state().ws.as_ref().unwrap().assistant.pinned[1].text, "Saved line.\nUnsaved line.\n", "with what isn't saved");

    // The panel's menu: the open file first, then the others.
    h.get_by_label_contains("+ Add file").click();
    h.run_steps(2);
    h.get_by_label("notes.tex (open)");
    // (Files on the left lists it too; the menu is on the right.)
    h.get_all_by_label("long.tex").max_by(|a, b| a.rect().left().total_cmp(&b.rect().left())).unwrap().click();
    h.run_steps(3);
    assert_eq!(pinned(&h)[2], "long.tex (first 24,000 of 50,000 characters)", "a long file is cut");
    // The same file only once.
    h.state_mut().ws.as_mut().unwrap().add_file_to_assistant("notes.tex");
    h.run_steps(2);
    assert_eq!(pinned(&h).len(), 3);
    // Not a text file: nothing added.
    h.state_mut().ws.as_mut().unwrap().add_file_to_assistant("figures/plot.png");
    assert_eq!(pinned(&h).len(), 3);
}

/// Stands in for the AI: the two added passages, and only them, were sent.
fn fake_ask_added(_access: &crate::ai::Access, body: &serde_json::Value, _: &mut dyn FnMut(&str) -> bool) -> Result<(String, String), String> {
    let last = body["messages"].as_array().and_then(|m| m.last()).and_then(|m| m["content"].as_str()).unwrap_or("");
    let ok = last.contains("notes.tex, line 1:\n<<<\nFirst point.\n>>>") && last.contains("notes.tex, line 3:\n<<<\nThird point.\n>>>");
    if !ok || last.contains("Second point") || last.contains("(selected)") || last.contains("around the cursor") {
        return Err(format!("unexpected question: {last:?}"));
    }
    Ok(("They read well.".into(), "test/model".into()))
}

/// Like VS Code's "Add selection to chat": ⌘L, the editor's menu and the
/// panel's button add passages; × takes one away; Send sends just those.
#[test]
fn passages_can_be_added_to_ask_ai() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let text = "First point.\nSecond point.\nThird point.\n";
    std::fs::write(root.join("notes.tex"), text).unwrap();
    let config = crate::config::AppConfig {
        tour_seen: true,
        ai: crate::ai::AiSettings { api_key: "sk-or-v1-test".into(), model: "openrouter/free".into(), ..Default::default() },
        ..Default::default()
    };
    let mut h = harness_with(dir.path(), root, config);
    h.run_steps(3);
    let root = h.state().ws.as_ref().unwrap().ws.root.clone();
    h.state_mut().ws.as_mut().unwrap().open_file(&root.join("notes.tex"), None);
    h.state_mut().ws.as_mut().unwrap().assistant.ask = fake_ask_added;
    h.run_steps(2);
    h.get_by_label("Editor: notes.tex").click();
    h.run_steps(2);
    let select = |h: &mut Harness<'static, ThesisApp>, part: &str| {
        let start = text.find(part).unwrap();
        h.state_mut().ws.as_mut().unwrap().editor.active_doc_mut().unwrap().select(start..start + part.len());
        h.run_steps(3);
    };
    let pinned = |h: &Harness<'static, ThesisApp>| h.state().ws.as_ref().unwrap().assistant.pinned.iter().map(|a| a.label.clone()).collect::<Vec<_>>();

    // ⌘L with nothing selected only says so.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::L);
    h.run_steps(2);
    assert!(pinned(&h).is_empty() && !h.state().ws.as_ref().unwrap().show_assistant);

    select(&mut h, "First point.");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::L);
    h.run_steps(3);
    assert!(h.state().ws.as_ref().unwrap().show_assistant, "⌘L opens Ask AI");
    assert_eq!(pinned(&h), vec!["notes.tex, line 1"]);

    // The editor's right-click menu; the right-click keeps the selection.
    select(&mut h, "Second point.");
    h.get_by_label("Editor: notes.tex").click_secondary();
    h.run_steps(2);
    h.get_by_label_contains("Add to Chatbot").click();
    h.run_steps(3);
    assert_eq!(pinned(&h), vec!["notes.tex, line 1", "notes.tex, line 2"]);

    // The panel's button, then × on the second passage.
    select(&mut h, "Third point.");
    h.get_by_label("+ Add selection").click();
    h.run_steps(10);
    assert_eq!(pinned(&h), vec!["notes.tex, line 1", "notes.tex, line 2", "notes.tex, line 3"]);
    assert!(h.query_by_label_contains("(selected)").is_none(), "the automatic passage gives way");
    // The passages' × are in the question area at the bottom (the tabs' and
    // the panel's are at the top).
    {
        let mut crosses: Vec<_> = h.get_all_by_label("×").filter(|n| n.rect().top() > 400.0).collect();
        crosses.sort_by(|a, b| a.rect().top().total_cmp(&b.rect().top()));
        assert_eq!(crosses.len(), 3, "one × per passage");
        crosses[1].click();
    }
    h.run_steps(2);
    assert_eq!(pinned(&h), vec!["notes.tex, line 1", "notes.tex, line 3"]);

    h.state_mut().ws.as_mut().unwrap().assistant.focus_input = true;
    h.run_steps(2);
    for c in "Are these clear?".chars() {
        h.event(egui::Event::Text(c.to_string()));
        h.step();
    }
    h.key_press(egui::Key::Enter);
    let done = step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().is_some_and(|w| !w.assistant.busy()));
    let w = h.state().ws.as_ref().unwrap();
    assert!(done && w.assistant.error.is_none(), "sent just the added passages: {:?}", w.assistant.error);
    assert!(w.assistant.pinned.is_empty(), "used up by the question");
    let sent: Vec<&str> = w.assistant.messages[0].attachments.iter().map(|a| a.label.as_str()).collect();
    assert_eq!(sent, vec!["notes.tex, line 1", "notes.tex, line 3"]);
}

/// A file dropped onto the window in a test.
#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

/// PDFs dropped onto the window are kept for reading, out of the .bib, until
/// added there (with the form) or cited; an uncited reference can go back.
#[test]
fn pdfs_can_be_kept_for_reading_outside_the_bib() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let pdfs = [downloads.join("deep_reading-notes.pdf"), downloads.join("Graph Survey.pdf")];
    for p in &pdfs {
        std::fs::write(p, b"%PDF-1.4\n%%EOF\n").unwrap();
    }
    let mut h = harness_with(dir.path(), root.clone(), crate::config::AppConfig { tour_seen: true, ..Default::default() });
    h.run_steps(3);
    let before = h.state().ws.as_ref().unwrap().library.papers.len();
    for p in &pdfs {
        h.input_mut().dropped_files.push(std::sync::Arc::new(Dropped(p.clone())));
    }
    h.run_steps(3);
    let bib = || std::fs::read_to_string(root.join("references.bib")).unwrap_or_default();
    let paper = |h: &Harness<'static, ThesisApp>, key: &str| h.state().ws.as_ref().unwrap().library.papers.iter().find(|p| p.entry.key == key).cloned().unwrap();
    {
        let w = h.state_mut().ws.as_mut().unwrap();
        assert_eq!(w.view, View::Library);
        assert_eq!(w.library.papers.len(), before + 2);
        w.save_library_now();
    }
    for key in ["deep", "graph"] {
        let p = paper(&h, key);
        assert!(p.floating, "{key} is only for reading");
        assert!(root.join(p.pdf.as_deref().unwrap()).is_file(), "{key}: the PDF is copied into the thesis");
        assert!(!bib().contains(&format!("{{{key},")), "{key} isn't in the .bib");
    }
    assert!(bib().contains("vaswani2017attention"), "the references still are");

    // The filter shows just them.
    h.state_mut().ws.as_mut().unwrap().lib_ui.cite_filter = crate::library_view::CiteFilter::NotInBib;
    h.run_steps(2);
    h.get_by_label(&format!("2 of {} papers", before + 2));
    h.get_all_by_label("not in .bib").next().expect("marked in the list");

    // Add one to the .bib with the form.
    let deep = paper(&h, "deep").id;
    h.state_mut().ws.as_mut().unwrap().lib_ui.selected = Some(deep);
    h.run_steps(2);
    // (The toast mentions the button too.)
    h.get_all_by_label_contains("Add to .bib").find(|n| n.accesskit_node().role() == egui::accesskit::Role::Button).expect("the button").click();
    h.run_steps(2);
    h.get_by_label("Add to the .bib");
    // Give the form time to open fully before clicking in it.
    h.run_steps(40);
    h.get_by_label("💾 Save").click();
    h.run_steps(2);
    let w = h.state_mut().ws.as_mut().unwrap();
    assert!(w.form.is_none(), "saved");
    assert!(!w.library.get(deep).unwrap().floating);
    w.save_library_now();
    assert!(bib().contains("{deep,"), "{}", bib());

    // The other one is cited in the thesis: it goes in the .bib by itself.
    let intro = root.join("chapters/introduction.tex");
    let text = std::fs::read_to_string(&intro).unwrap();
    std::fs::write(&intro, format!("{text}Graphs \\cite{{graph}}.\n")).unwrap();
    h.state_mut().ws.as_mut().unwrap().request_scan();
    let cited = step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().is_some_and(|w| w.library.papers.iter().any(|p| p.entry.key == "graph" && !p.floating)));
    assert!(cited, "a cited paper joins the .bib");
    h.state_mut().ws.as_mut().unwrap().save_library_now();
    assert!(bib().contains("{graph,"));

    // An uncited reference can go back to being only for reading.
    h.state_mut().ws.as_mut().unwrap().lib_ui.cite_filter = crate::library_view::CiteFilter::All;
    h.run_steps(2);
    h.get_by_label("Out of .bib").click();
    h.run_steps(2);
    let w = h.state_mut().ws.as_mut().unwrap();
    assert!(w.library.get(deep).unwrap().floating);
    w.save_library_now();
    assert!(!bib().contains("{deep,"));
}

/// The AI keys (one per provider) survive using the app and starting it again.
#[test]
fn ai_keys_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let ai = crate::ai::AiSettings { api_key: "sk-or-v1-keep".into(), groq_key: "gsk_keep".into(), ..Default::default() };
    let config = crate::config::AppConfig { tour_seen: true, ai: ai.clone(), ..Default::default() };
    let cfg = dir.path().join("config.json");
    let keys = |path: &Path| {
        let c = crate::config::AppConfig::load(path);
        (c.ai.api_key, c.ai.groq_key)
    };
    let expected = ("sk-or-v1-keep".to_string(), "gsk_keep".to_string());
    for round in 0..2 {
        let mut h = if round == 0 { harness_with(dir.path(), root.clone(), config.clone()) } else {
            let (cfg, root) = (cfg.clone(), root.clone());
            Harness::builder().with_size(egui::vec2(1500.0, 950.0)).build_eframe(move |cc| ThesisApp::with_config(cc, cfg, Some(root)))
        };
        h.run_steps(5);
        assert_eq!(h.state().config.ai, ai, "round {round}: loaded");
        h.state_mut().config.word_wrap = !h.state().config.word_wrap;
        h.run_steps(3);
        assert_eq!(keys(&cfg), expected, "round {round}: saved after a change");
        h.state_mut().shutdown_for_test();
        assert_eq!(keys(&cfg), expected, "round {round}: saved on quit");
    }
}

/// Without an API key, Ask AI says where to add one.
#[test]
fn ask_ai_without_a_key_points_to_settings() {
    if std::env::var(crate::ai::KEY_ENV).is_ok() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root);
    h.run_steps(3);
    h.key_press_modifiers(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::A);
    h.run_steps(2);
    assert!(h.state().ws.as_ref().unwrap().show_assistant, "the shortcut opens it");
    h.get_by_label("Open Settings > AI").click();
    h.run_steps(2);
    let w = h.state().ws.as_ref().unwrap();
    assert_eq!(w.view, View::Settings);
    assert_eq!(w.prefs.tab, crate::settings_view::SettingsTab::Ai);
}

/// Library: two fingers left on a paper show its Delete button, which asks
/// before deleting; Esc hides the button again.
#[test]
fn swiping_a_paper_left_offers_to_delete_it() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root);
    h.run_steps(3);
    h.get_by_label("Library").click();
    h.run_steps(3);
    let swipe = |h: &mut Harness<'static, ThesisApp>, title: &str, dx: f32| {
        let at = h.get_by_label_contains(title).rect().center();
        h.event(egui::Event::PointerMoved(at));
        h.step();
        let wheel = |phase, dx| egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(dx, 0.0),
            phase,
            source: egui::MouseWheelSource::Trackpad,
            modifiers: Default::default(),
        };
        h.event(wheel(egui::TouchPhase::Start, 0.0));
        h.step();
        for _ in 0..3 {
            h.event(wheel(egui::TouchPhase::Move, dx / 3.0));
            h.step();
        }
        h.event(wheel(egui::TouchPhase::End, 0.0));
        h.run_steps(3);
    };
    let has = |h: &Harness<'static, ThesisApp>, key: &str| h.state().ws.as_ref().unwrap().library.papers.iter().any(|p| p.entry.key == key);

    assert!(h.query_by_label("Delete paper").is_none());
    swipe(&mut h, "Deep learning", -90.0);
    assert_eq!(h.state().ws.as_ref().unwrap().lib_ui.swipe.open, h.state().ws.as_ref().unwrap().library.papers.iter().find(|p| p.entry.key == "lecun2015deep").map(|p| p.id));
    // Esc hides it.
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.query_by_label("Delete paper").is_none());

    swipe(&mut h, "Deep learning", -90.0);
    h.get_by_label("Delete paper").click();
    h.run_steps(3);
    h.get_by_label_contains("from the library?");
    assert!(has(&h, "lecun2015deep"), "not before it's confirmed");
    h.get_by_label("Delete").click();
    h.run_steps(3);
    assert!(!has(&h, "lecun2015deep"));
    assert!(has(&h, "vaswani2017attention"), "only that one");
    assert!(h.query_by_label("Delete paper").is_none());
}

#[test]
#[ignore = "needs a GPU; writes target/ui-screenshots/library-swipe-*.png"]
fn library_swipe_screenshots() {
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/ui-screenshots");
    std::fs::create_dir_all(&out).unwrap();
    for (name, theme) in [("dark", crate::theme::ThemeChoice::Dark), ("light", crate::theme::ThemeChoice::Light)] {
        let dir = tempfile::tempdir().unwrap();
        let root = demo_workspace(dir.path());
        let mut h = harness_with_theme(dir.path(), root, theme);
        h.run_steps(3);
        h.get_by_label("Library").click();
        h.run_steps(3);
        let id = h.state().ws.as_ref().unwrap().library.papers.iter().find(|p| p.entry.key == "lecun2015deep").unwrap().id;
        h.state_mut().ws.as_mut().unwrap().lib_ui.swipe.open = Some(id);
        h.run_steps(10);
        h.render().unwrap().save(out.join(format!("library-swipe-{name}.png"))).unwrap();
    }
}

#[test]
fn grapher_ui_flow_and_hidden_sidebar_tools() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root.clone());
    h.run_steps(3);
    h.get_by_label("Function grapher").click();
    h.run_steps(2);
    assert_eq!(h.state().ws.as_ref().unwrap().view, View::Grapher);
    h.get_by_label("Add function").click();
    h.run_steps(2);
    assert_eq!(h.state().ws.as_ref().unwrap().graph.curves.len(), 2);

    // Dragging the plot moves the window.
    let before = h.state().ws.as_ref().unwrap().graph.window;
    let plot = h.get_by_label("Function plot").rect();
    h.drag_at(plot.center());
    h.run_steps(1);
    h.hover_at(plot.center() + egui::vec2(60.0, 0.0));
    h.run_steps(1);
    h.drop_at(plot.center() + egui::vec2(100.0, 0.0));
    h.run_steps(2);
    let after = h.state().ws.as_ref().unwrap().graph.window;
    assert!(after.x_min < before.x_min, "dragging right shows what is to the left: {before:?} → {after:?}");
    assert!((after.width() - before.width()).abs() < 1e-9);

    // Saved to .spine/grapher.json after a short delay.
    let file = root.join(".spine/grapher.json");
    assert!(step_until(&mut h, Duration::from_secs(3), |_| file.is_file()));
    assert_eq!(crate::grapher::Graph::load(&file).unwrap().curves.len(), 2);

    // Hiding tools in Settings takes them out of the sidebar.
    h.get_by_label("Settings").click();
    h.run_steps(2);
    let checkbox = |h: &Harness<'static, ThesisApp>, name: &str| {
        h.get_all_by_label(name).find(|n| n.accesskit_node().role() == egui::accesskit::Role::CheckBox).expect("the checkbox").click();
    };
    checkbox(&h, "Function grapher");
    h.run_steps(1);
    checkbox(&h, "Whiteboard");
    h.run_steps(2);
    assert!(h.query_by_label("Function grapher").is_some(), "the checkbox stays");
    assert_eq!(h.state().config.hidden_tools, vec!["grapher".to_string(), "whiteboard".to_string()]);
    h.get_by_label("Write").click();
    h.run_steps(2);
    assert!(h.query_by_label("Function grapher").is_none());
    assert!(h.query_by_label("Whiteboard").is_none());
    assert!(h.query_by_label("Library").is_some());
}

/// Resizing the window keeps each panel's share of it: the PDF doesn't take
/// the whole window when it gets narrower, and comes back as it was when it
/// grows again. Dragging the PDF's edge sets its new share.
#[test]
fn panels_keep_their_share_when_the_window_is_resized() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root);
    h.run_steps(5);
    assert!(h.state().ws.as_ref().unwrap().show_preview);
    let editor = |h: &Harness<'static, ThesisApp>| h.get_by_label("Editor: main.tex").rect();
    // The PDF fills the window right of the editor.
    let pdf_share = |h: &Harness<'static, ThesisApp>, w: f32| (w - editor(h).right()) / w;

    let at_1500 = pdf_share(&h, 1500.0);
    let editor_1500 = editor(&h).width() / 1500.0;
    assert!((0.3..0.5).contains(&at_1500), "the PDF's default share: {at_1500}");

    h.set_size(egui::vec2(900.0, 700.0));
    h.run_steps(5);
    let at_900 = pdf_share(&h, 900.0);
    assert!((at_900 - at_1500).abs() < 0.03, "same share at 900: {at_900} vs {at_1500}");
    assert!(editor(&h).width() > 250.0, "the editor keeps room: {:?}", editor(&h));

    h.set_size(egui::vec2(1500.0, 950.0));
    h.run_steps(5);
    assert!((pdf_share(&h, 1500.0) - at_1500).abs() < 0.005, "back as it was");
    assert!((editor(&h).width() / 1500.0 - editor_1500).abs() < 0.005, "the editor too");

    // Drag the PDF's edge 300 points to the right: it gets narrower.
    let from = egui::pos2(editor(&h).right() + 6.0, 500.0);
    let to = from + egui::vec2(300.0, 0.0);
    let drag_edge = |h: &mut Harness<'static, ThesisApp>| {
        h.event(egui::Event::PointerMoved(from));
        h.step();
        h.event(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
        h.step();
        for i in 1..=10 {
            h.event(egui::Event::PointerMoved(from + (to - from) * (i as f32 / 10.0)));
            h.step();
        }
        h.event(egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
        h.run_steps(3);
    };
    drag_edge(&mut h);
    let dragged = pdf_share(&h, 1500.0);
    assert!(dragged < at_1500 - 0.1, "the drag made the PDF narrower: {dragged} vs {at_1500}");
    h.set_size(egui::vec2(1000.0, 700.0));
    h.run_steps(5);
    let after = pdf_share(&h, 1000.0);
    assert!((after - dragged).abs() < 0.03, "the dragged share holds: {after} vs {dragged}");
}

/// Commands of the imported packages complete as they're typed, with their
/// arguments as tab stops, and `\usepackage{…}` completes package names.
#[test]
fn package_commands_complete() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root);
    h.run_steps(3);
    h.get_by_label("Write").click();
    h.run_steps(2);
    h.get_by_label("Editor: main.tex").click();
    h.run_steps(2);
    let end = editor_text(&h).len();
    h.state_mut().ws.as_mut().unwrap().editor.active_doc_mut().unwrap().select(end..end);
    h.run_steps(2);
    assert!(!h.state().ws.as_ref().unwrap().scan.packages.iter().any(|p| p == "siunitx"));
    assert!(!h.state().ws.as_ref().unwrap().completions.commands.iter().any(|c| c.name == "\\qtyrange"));

    // \usepackage{siu → siunitx
    h.get_by_label("Editor: main.tex").type_text("\n\\usepackage{siu");
    h.run_steps(2);
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    assert!(editor_text(&h).ends_with("\n\\usepackage{siunitx}"), "{}", editor_text(&h));
    let found = step_until(&mut h, Duration::from_secs(10), |a| a.ws.as_ref().unwrap().completions.commands.iter().any(|c| c.name == "\\qtyrange"));
    assert!(found, "siunitx's commands after the scan");

    // \qtyr → \qtyrange{}{}{}, Tab between the arguments
    let end = editor_text(&h).len();
    h.state_mut().ws.as_mut().unwrap().editor.active_doc_mut().unwrap().select(end..end);
    h.run_steps(2);
    h.get_by_label("Editor: main.tex").type_text("\n\\qtyr");
    h.run_steps(2);
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    for (i, part) in ["1", "5", "\\metre"].iter().enumerate() {
        if i > 0 {
            h.key_press(egui::Key::Tab);
            h.run_steps(2);
        }
        h.get_by_label("Editor: main.tex").type_text(part);
        h.run_steps(2);
    }
    assert!(editor_text(&h).ends_with("\n\\qtyrange{1}{5}{\\metre}"), "{}", editor_text(&h));

    // A whole command name, then Enter: a new line, nothing inserted.
    h.state_mut().ws.as_mut().unwrap().editor.active_doc_mut().unwrap().snippet = None;
    let end = editor_text(&h).len();
    h.state_mut().ws.as_mut().unwrap().editor.active_doc_mut().unwrap().select(end..end);
    h.run_steps(2);
    h.get_by_label("Editor: main.tex").type_text("\n\\alpha");
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert!(editor_text(&h).ends_with("\n\\alpha\n"), "{}", editor_text(&h));
}
