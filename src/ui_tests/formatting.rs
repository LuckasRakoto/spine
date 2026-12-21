//! The editor's formatting shortcuts (⌘B, ⌘I, ⌘U, …), end to end.

use super::*;

/// ⌘I with nothing selected puts the caret inside `\textit{}`; ⌘B wraps the
/// selection and takes it off again; undo takes the change back.
#[test]
fn formatting_shortcuts_wrap_the_selection() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root.clone());
    h.run_steps(3);
    let original = editor_text(&h);
    h.get_by_label("Editor: main.tex").click();
    h.run_steps(2);

    // Nothing selected: the caret goes between the braces.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::I);
    h.run_steps(2);
    h.get_by_label("Editor: main.tex").type_text("word");
    h.run_steps(2);
    let typed = editor_text(&h);
    assert!(typed.contains("\\textit{word}"), "{typed}");

    // Everything selected: ⌘B wraps it all, and again takes it off.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::B);
    h.run_steps(2);
    assert_eq!(editor_text(&h), format!("\\textbf{{{typed}}}"));
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::B);
    h.run_steps(2);
    assert_eq!(editor_text(&h), typed, "⌘B again unwraps");
    // ⌘B is no longer Compile.
    assert!(h.state().ws.as_ref().unwrap().job.is_none());

    // ⌘U, ⌘E and Shift+⌘M, each inside the last: the text stays selected.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::U);
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::E);
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::M);
    h.run_steps(2);
    assert_eq!(editor_text(&h), format!("\\underline{{\\emph{{\\texttt{{{typed}}}}}}}"));
    // Each was its own undo step.
    for _ in 0..3 {
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        h.run_steps(2);
    }
    assert_eq!(editor_text(&h), typed);
    assert_ne!(typed, original);
}

/// Formatting is LaTeX only: in a Markdown file the keys do nothing.
#[test]
fn formatting_keys_leave_other_files_alone() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    std::fs::write(root.join("notes.md"), "plain notes\n").unwrap();
    let mut h = harness(dir.path(), root.clone());
    h.run_steps(3);
    h.state_mut().ws.as_mut().unwrap().editor.open(&root.join("notes.md"), "notes.md".into()).unwrap();
    h.run_steps(2);
    h.get_by_label("Editor: notes.md").click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::B);
    h.run_steps(2);
    assert_eq!(editor_text(&h), "plain notes\n");
}
