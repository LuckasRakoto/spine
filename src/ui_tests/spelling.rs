//! Spell checking in the editor: the marks, the right-click menu and the
//! project's dictionary.

use super::*;
use crate::spell::SpellCheck;

/// The app with `text` open in notes.tex, checked once.
fn open_notes(dir: &Path, text: &str) -> (Harness<'static, ThesisApp>, PathBuf) {
    let root = demo_workspace(dir);
    std::fs::write(root.join("notes.tex"), text).unwrap();
    let mut h = harness(dir, root.clone());
    h.run_steps(3);
    let w = h.state_mut().ws.as_mut().unwrap();
    // The root as the app resolved it: macOS's temporary folder is a link.
    let notes = w.ws.root.join("notes.tex");
    w.open_file(&notes, None);
    (h, root)
}

fn found(app: &ThesisApp, added: bool) -> Vec<String> {
    let doc = app.ws.as_ref().unwrap().editor.active_doc().unwrap();
    doc.spelling.found(added).into_iter().map(String::from).collect()
}

fn wait_for(h: &mut Harness<'static, ThesisApp>, wrong: &[&str], added: &[&str]) {
    let done = step_until(h, Duration::from_secs(30), |a| found(a, false) == wrong && found(a, true) == added);
    assert!(done, "wrong {:?}, added {:?}", found(h.state(), false), found(h.state(), true));
}

/// Right-click the character `column` of the first line.
fn right_click(h: &mut Harness<'static, ThesisApp>, column: usize) {
    let left_top = h.get_by_label("Editor: notes.tex").rect().left_top();
    let char_w = h.ctx.fonts_mut(|f| f.glyph_width(&egui::FontId::monospace(14.0), 'x'));
    // The gutter for three digits, then the middle of the character.
    let gutter = (3.0f32 * 14.0 * 0.62 + 14.0).floor();
    let pos = left_top + egui::vec2(gutter + (column as f32 + 0.5) * char_w, 12.0);
    h.hover_at(pos);
    h.run_steps(2);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Secondary, pressed, modifiers: egui::Modifiers::NONE });
        h.step();
    }
    h.run_steps(2);
}

#[test]
fn correct_add_and_remove_from_the_menu() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, root) = open_notes(dir.path(), "The resluts of Zorglub.\n");
    wait_for(&mut h, &["resluts", "Zorglub"], &[]);

    // A right word has nothing about spelling in its menu.
    right_click(&mut h, 1);
    assert!(h.query_by_label("Add whole file to Chatbot").is_some());
    assert!(h.query_by_label_contains("dictionary").is_none());
    h.key_press(egui::Key::Escape);
    h.run_steps(2);

    // Correct a word; undo brings it back.
    right_click(&mut h, 6);
    assert!(h.query_by_label("Add “resluts” to dictionary").is_some());
    let start = Instant::now();
    while h.query_by_label("results").is_none() && start.elapsed() < Duration::from_secs(20) {
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
    h.get_by_label("results").click();
    h.run_steps(3);
    assert_eq!(editor_text(&h), "The results of Zorglub.\n");
    wait_for(&mut h, &["Zorglub"], &[]);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(2);
    assert_eq!(editor_text(&h), "The resluts of Zorglub.\n");
    wait_for(&mut h, &["resluts", "Zorglub"], &[]);

    // Add a word to the dictionary, which is saved with the project …
    right_click(&mut h, 17);
    h.get_by_label("Add “Zorglub” to dictionary").click();
    h.run_steps(2);
    wait_for(&mut h, &["resluts"], &["Zorglub"]);
    let file = root.join(".spine/dictionary.json");
    assert!(std::fs::read_to_string(&file).unwrap().contains("Zorglub"));

    // … and take it out again from the same menu.
    right_click(&mut h, 17);
    h.get_by_label("Remove “Zorglub” from dictionary").click();
    h.run_steps(2);
    wait_for(&mut h, &["resluts", "Zorglub"], &[]);
    assert!(!std::fs::read_to_string(&file).unwrap().contains("Zorglub"));
}

#[test]
fn typing_is_checked_after_a_pause() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, _root) = open_notes(dir.path(), "Fine words.\n");
    wait_for(&mut h, &[], &[]);
    h.get_by_label("Editor: notes.tex").click();
    h.run_steps(2);
    h.get_by_label("Editor: notes.tex").type_text("mistke ");
    wait_for(&mut h, &["mistke"], &[]);
}

#[test]
fn language_and_words_in_settings() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, root) = open_notes(dir.path(), "Le réseau and the network.\n");
    // English, as the template loads no language.
    wait_for(&mut h, &["réseau"], &[]);
    h.state_mut().ws.as_mut().unwrap().view = View::Settings;
    h.state_mut().ws.as_mut().unwrap().prefs.tab = crate::settings_view::SettingsTab::Thesis;
    h.run_steps(3);
    h.get_by_label("Language").click();
    h.run_steps(3);
    h.get_by_label("English and French").click();
    h.run_steps(3);
    assert_eq!(h.state().ws.as_ref().unwrap().ws.settings.spelling, SpellCheck::Both);
    assert_eq!(Workspace::open(&root).unwrap().settings.spelling, SpellCheck::Both, "saved with the project");

    // Add a word by hand, then remove it.
    h.get_by_label("New dictionary word").click();
    h.run_steps(2);
    h.get_by_label("New dictionary word").type_text("Zorglub");
    h.run_steps(2);
    h.get_by_label("Add word").click();
    h.run_steps(3);
    assert_eq!(h.state().ws.as_ref().unwrap().editor.spelling.words.list(), ["Zorglub"]);
    h.get_by_label("Remove Zorglub from the dictionary").click();
    h.run_steps(3);
    assert!(h.state().ws.as_ref().unwrap().editor.spelling.words.list().is_empty());

    // Nothing is marked with both languages, nor with the check off.
    h.state_mut().ws.as_mut().unwrap().view = View::Write;
    wait_for(&mut h, &[], &[]);
    h.state_mut().ws.as_mut().unwrap().ws.settings.spelling = SpellCheck::French;
    assert!(step_until(&mut h, Duration::from_secs(30), |a| found(a, false).contains(&"network".to_string())));
    h.state_mut().ws.as_mut().unwrap().ws.settings.spelling = SpellCheck::Off;
    h.run_steps(2);
    assert!(found(h.state(), false).is_empty());
}

/// A dictionary that can't be read is never overwritten.
#[test]
fn unreadable_dictionary_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let file = root.join(".spine/dictionary.json");
    std::fs::write(&file, "<<<<<<< broken").unwrap();
    let mut h = harness(dir.path(), root);
    h.run_steps(3);
    let w = h.state_mut().ws.as_mut().unwrap();
    assert!(w.editor.spelling.locked.is_some());
    w.edit_dictionary(&crate::spell::WordEdit::Add("word".into()));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "<<<<<<< broken");
}
