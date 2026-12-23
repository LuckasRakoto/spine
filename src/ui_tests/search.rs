//! Search and replace across the project, in the Search tab.

use super::*;
use crate::app::{LeftTab, WsState};

type H = Harness<'static, ThesisApp>;

fn ws(h: &H) -> &WsState {
    h.state().ws.as_ref().unwrap()
}

/// Wait for the background search of what is typed now.
fn searched(h: &mut H) {
    h.run_steps(2);
    assert!(step_until(h, Duration::from_secs(10), |a| a.ws.as_ref().unwrap().search.is_current()), "the search finished");
    h.run_steps(2);
}

fn shift_cmd_f(h: &mut H) {
    h.key_press_modifiers(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::F);
    h.run_steps(3);
}

fn type_in(h: &mut H, field: &str, text: &str) {
    h.get_by_label(field).focus();
    h.run_steps(1);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.get_by_label(field).type_text(text);
    h.run_steps(2);
}

/// main.tex (open) and two chapters that aren't, one with Windows line ends.
fn project(dir: &Path) -> (H, PathBuf) {
    let root = demo_workspace(dir);
    std::fs::write(root.join("chapters/methods.tex"), "A gizmo.\r\nTwo Gizmos and a gizmo.\r\n").unwrap();
    std::fs::write(root.join("chapters/results.tex"), "The gizmo works.\n").unwrap();
    std::fs::write(root.join("main.tex"), "\\documentclass{article}\n\\begin{document}\nOur gizmo.\n\\end{document}\n").unwrap();
    let config = crate::config::AppConfig { tour_seen: true, autosave_secs: 0, theme: crate::theme::ThemeChoice::Dark, ..Default::default() };
    let mut h = harness_with(dir, root.clone(), config);
    h.run_steps(3);
    (h, root)
}

#[test]
fn replace_in_every_file_and_undo() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, root) = project(dir.path());
    let read = |rel: &str| std::fs::read_to_string(root.join(rel)).unwrap();
    let main = editor_text(&h);
    shift_cmd_f(&mut h);
    assert_eq!(ws(&h).left_tab, LeftTab::Search);
    // The keyboard is in the search field already.
    h.event(egui::Event::Text("gizmo".into()));
    searched(&mut h);
    assert_eq!(ws(&h).search.query.text, "gizmo");
    h.get_by_label("5 matches in 3 files");

    // Leave one out, and a whole file.
    type_in(&mut h, "Replace with", "widget");
    h.get_by_label("Replace 5 in 3 files");
    h.get_by_label("Replace chapters/methods.tex:2 #2").click();
    h.get_by_label("Replace in chapters/results.tex").click();
    h.run_steps(2);
    h.get_by_label("Replace 3 in 2 files").click();
    h.run_steps(2);
    assert_eq!(read("chapters/methods.tex"), "A widget.\r\nTwo Gizmos and a widget.\r\n");
    assert_eq!(read("chapters/results.tex"), "The gizmo works.\n");
    assert_eq!(editor_text(&h), main.replace("gizmo", "widget"), "the open file changes in its tab");
    assert!(ws(&h).editor.any_dirty());

    // What was left out still is, so a second click can't take it.
    searched(&mut h);
    h.get_by_label("2 matches in 2 files");
    h.get_by_label("Replace 0 in 0 files");

    h.get_by_label("Undo").click();
    h.run_steps(2);
    assert_eq!(read("chapters/methods.tex"), "A gizmo.\r\nTwo Gizmos and a gizmo.\r\n");
    assert_eq!(editor_text(&h), main);
    searched(&mut h);
    h.get_by_label("Replace 3 in 2 files");
    assert!(h.query_by_label("Undo").is_none(), "nothing more to undo");
}

#[test]
fn a_match_opens_its_file_and_the_selection_is_searched() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, _root) = project(dir.path());
    shift_cmd_f(&mut h);
    h.event(egui::Event::Text("gizmo".into()));
    searched(&mut h);
    h.get_by_label("Whole word").click();
    searched(&mut h);
    h.get_by_label("4 matches in 3 files");
    // The second line's last word, though the file has Windows line ends.
    h.get_by_label("chapters/methods.tex:2: Two Gizmos and a gizmo.").click();
    h.run_steps(3);
    let doc = ws(&h).editor.active_doc().unwrap();
    assert_eq!(doc.rel, "chapters/methods.tex");
    assert_eq!(doc.selection, doc.text.rfind("gizmo").unwrap()..doc.text.rfind("gizmo").unwrap() + 5);

    // ⌘Z in the tab works after a replacement too.
    let before = editor_text(&h);
    type_in(&mut h, "Replace with", "widget");
    searched(&mut h);
    h.get_by_label("Replace 4 in 3 files").click();
    h.run_steps(3);
    assert_ne!(editor_text(&h), before);
    h.get_by_label("Editor: chapters/methods.tex").focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(2);
    assert_eq!(editor_text(&h), before);

    // Text selected in the editor is what Shift+⌘F looks for.
    let two = before.find("Two").unwrap();
    h.state_mut().ws.as_mut().unwrap().editor.active_doc_mut().unwrap().select(two..two + 3);
    h.run_steps(3);
    shift_cmd_f(&mut h);
    searched(&mut h);
    assert_eq!(ws(&h).search.query.text, "Two");
}

/// The .bib made from the library is listed, but only the library changes it.
#[test]
fn the_librarys_bib_is_not_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, root) = project(dir.path());
    let bib = std::fs::read_to_string(root.join("references.bib")).unwrap();
    shift_cmd_f(&mut h);
    h.event(egui::Event::Text("lecun2015deep".into()));
    searched(&mut h);
    h.get_by_label("2 matches in 2 files");
    type_in(&mut h, "Replace with", "lecun");
    h.get_by_label("Replace 1 in 1 file").click();
    h.run_steps(3);
    assert_eq!(std::fs::read_to_string(root.join("references.bib")).unwrap(), bib);
    assert!(std::fs::read_to_string(root.join("chapters/introduction.tex")).unwrap().contains("\\citep{lecun}"));
}

#[test]
#[ignore = "needs a GPU; run with --ignored to write screenshots to target/ui-screenshots"]
fn search_screenshots() {
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/ui-screenshots");
    std::fs::create_dir_all(&out).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    std::fs::write(root.join("chapters/methods.tex"), "\\chapter{Methods}\nThe transformer reads tokens. Our transformer has six layers.\nWe compare this small transformer with a recurrent model.\n").unwrap();
    std::fs::write(root.join("chapters/results.tex"), "\\chapter{Results}\nThe transformer is faster to train than the baseline.\n").unwrap();
    let mut h = harness(dir.path(), root.clone());
    h.run_steps(3);
    h.state_mut().ws.as_mut().unwrap().open_file(&root.join("chapters/methods.tex"), None);
    h.run_steps(3);
    shift_cmd_f(&mut h);
    h.render().unwrap().save(out.join("search-empty.png")).unwrap();
    h.event(egui::Event::Text("transformer".into()));
    searched(&mut h);
    h.render().unwrap().save(out.join("search-matches.png")).unwrap();
    type_in(&mut h, "Replace with", "network");
    h.get_by_label("Replace chapters/methods.tex:2 #2").click();
    h.run_steps(3);
    h.render().unwrap().save(out.join("search-replace.png")).unwrap();
    h.get_by_label_contains("Replace 4 in").click();
    searched(&mut h);
    h.render().unwrap().save(out.join("search-replaced.png")).unwrap();
}

/// The button is there without the shortcut, in a panel of the usual width.
#[test]
fn the_button_next_to_files_opens_the_search() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, _root) = project(dir.path());
    let button = h.get_by_label("Search project").rect().center();
    mouse_click(&mut h, button);
    h.run_steps(2);
    assert_eq!(ws(&h).left_tab, LeftTab::Search);
    h.event(egui::Event::Text("nothing like it".into()));
    searched(&mut h);
    h.get_by_label("No matches");
}
