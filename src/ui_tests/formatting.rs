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

/// Shift+Option+F and the button next to Snippets format the open `.tex`
/// file in one undo step, and leave the project's own code environments be.
#[test]
fn format_document_by_key_and_button() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let messy = "\\begin{itemize}\n\\item one  \n\\end{itemize}\n\n\n\\begin{code}\n    x  \n\\end{code}\n";
    let tidy = "\\begin{itemize}\n  \\item one\n\\end{itemize}\n\n\\begin{code}\n    x  \n\\end{code}\n";
    std::fs::write(root.join("chapters/introduction.tex"), messy).unwrap();
    std::fs::write(root.join("notes.md"), "a  \n").unwrap();
    let main = std::fs::read_to_string(root.join("main.tex")).unwrap();
    std::fs::write(root.join("main.tex"), main.replace("\\begin{document}", "\\lstnewenvironment{code}{}{}\n\\begin{document}")).unwrap();
    let config = crate::config::AppConfig { tour_seen: true, indent_with_spaces: true, ..Default::default() };
    let mut h = harness_with(dir.path(), root.clone(), config);
    assert!(step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().is_some_and(|w| w.scan.files.len() > 1)));
    h.state_mut().ws.as_mut().unwrap().open_file(&root.join("chapters/introduction.tex"), None);
    h.run_steps(3);

    let (snippets, format) = (h.get_by_label("Snippets").rect(), h.get_by_label("Format").rect());
    assert!(format.left() >= snippets.right() && format.left() - snippets.right() < 12.0, "next to Snippets: {snippets:?} {format:?}");
    h.get_by_label("Format").click();
    h.run_steps(3);
    assert_eq!(editor_text(&h), tidy);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(3);
    assert_eq!(editor_text(&h), messy, "one undo step, with the keyboard in the editor");
    h.key_press_modifiers(egui::Modifiers::ALT | egui::Modifiers::SHIFT, egui::Key::F);
    h.run_steps(3);
    assert_eq!(editor_text(&h), tidy);

    // Not for other files.
    h.state_mut().ws.as_mut().unwrap().open_file(&root.join("notes.md"), None);
    h.run_steps(3);
    h.get_by_label("Format").click();
    h.run_steps(3);
    assert_eq!(editor_text(&h), "a  \n");
}
