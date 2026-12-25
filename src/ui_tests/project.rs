//! Working on a project: the guided tour, a new thesis, the file tree's menu,
//! the main file and the editor's toolbar.

use super::*;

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

/// The × beside a recent project takes it off the list, on the welcome
/// screen (also when its folder is gone) and in the menu; its files stay.
#[test]
fn remove_recent_projects() {
    let dir = tempfile::tempdir().unwrap();
    let parent = crate::fsutil::canonicalize(dir.path()).unwrap();
    let paths: Vec<PathBuf> = ["alpha", "beta", "gamma", "gone"].iter().map(|n| parent.join(n)).collect();
    for p in &paths[..3] {
        Workspace::create(p, "T", "A", crate::workspace::Template::Empty).unwrap();
    }
    let cfg = dir.path().join("config.json");
    crate::config::AppConfig { tour_seen: true, recent_workspaces: paths.clone(), ..Default::default() }.save(&cfg).unwrap();
    let file = cfg.clone();
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_eframe(move |cc| ThesisApp::with_config(cc, file, None));
    let remove = |h: &mut Harness<'static, ThesisApp>, name: &str| {
        h.get_by_label_contains(&format!("Remove {name} from")).click();
        h.run_steps(3);
    };
    h.run_steps(3);

    remove(&mut h, "gone");
    remove(&mut h, "alpha");
    assert!(h.state().ws.is_none(), "removing doesn't open the project");
    assert_eq!(crate::config::AppConfig::load(&cfg).recent_workspaces, paths[1..3], "saved");
    assert!(paths[0].join("main.tex").is_file(), "the files stay");

    // The row still opens its project.
    h.get_by_label_contains("beta   ").click();
    h.run_steps(3);
    assert_eq!(h.state().ws.as_ref().expect("opened").ws.root, paths[1]);

    // In the menu, which stays open for the next one.
    h.state_mut().config.recent_workspaces.push(paths[0].clone());
    h.get_by_label("Menu").click();
    h.run_steps(2);
    h.get_by_label_contains("Open recent").click();
    h.run_steps(3);
    remove(&mut h, "gamma");
    assert_eq!(h.state().ws.as_ref().unwrap().ws.root, paths[1]);
    assert_eq!(h.state().config.recent_workspaces, [paths[1].clone(), paths[0].clone()]);

    // Opening from the menu closes it.
    h.get_by_label("alpha").click();
    h.run_steps(3);
    assert_eq!(h.state().ws.as_ref().unwrap().ws.root, paths[0]);
    assert!(h.query_by_label_contains("Open recent").is_none(), "menu closed");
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
