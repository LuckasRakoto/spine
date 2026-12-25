//! Typing in the editor: undo, shortcuts, automatic line breaks and list
//! items, indentation, completion and the jump to the PDF.

use super::*;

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

/// The word that crosses the edge moves to the new line as it is typed, not
/// once it ends: the text box never has to wrap a line itself. Also in text
/// indented with tabs, for accents from an input method, and in a snippet.
#[test]
fn the_word_crossing_the_edge_moves_down_at_once() {
    let words = "The quick brown été jumps over the extraordinarily lazy dog. ".repeat(4);
    let start_snippet = "\\href{}{}";
    // Columns that fit in the editor at the tests' window and font size.
    const FIT: usize = 66;
    let columns = |l: &str| l.chars().map(|c| if c == '\t' { 4 } else { 1 }).sum::<usize>();
    for (name, start, ime) in [("plain", "", false), ("tabs", "\t\t", false), ("ime", "", true), ("snippet", start_snippet, false)] {
        let dir = tempfile::tempdir().unwrap();
        let root = demo_workspace(dir.path());
        std::fs::write(root.join("notes.tex"), start).unwrap();
        let config = crate::config::AppConfig { hard_wrap: true, tour_seen: true, ..Default::default() };
        let mut h = harness_with(dir.path(), root, config);
        h.run_steps(3);
        let root = h.state().ws.as_ref().unwrap().ws.root.clone();
        h.state_mut().ws.as_mut().unwrap().open_file(&root.join("notes.tex"), None);
        h.run_steps(2);
        h.get_by_label("Editor: notes.tex").click();
        h.run_steps(2);
        let at = if name == "snippet" { start.find("{}").unwrap() + 1 } else { start.len() };
        let doc = h.state_mut().ws.as_mut().unwrap().editor.active_doc_mut().unwrap();
        doc.select(at..at);
        if name == "snippet" {
            doc.snippet = Some(crate::snippets::Session { stops: vec![at..at, at + 2..at + 2, start.len()..start.len()], current: 0 });
        }
        h.run_steps(2);
        for c in words.chars() {
            let before = editor_text(&h).lines().count();
            let text = c.to_string();
            h.event(if ime { egui::Event::Ime(egui::ImeEvent::Commit(text)) } else { egui::Event::Text(text) });
            h.step();
            let after = editor_text(&h);
            let widest = after.lines().map(columns).max().unwrap();
            assert!(widest <= FIT, "{name}: {widest} columns, past the edge: {after:?}");
            assert!(before == 0 || c != ' ' || after.lines().count() == before, "{name}: broke only once the word ended: {after:?}");
        }
        let text = editor_text(&h);
        assert!(text.lines().count() >= 4, "{name}: {text:?}");
        assert!(text.lines().all(|l| l.starts_with(if name == "tabs" { "\t\t" } else { "" })), "{name}: indented: {text:?}");
        if name == "snippet" {
            // Tab still goes to the next stop.
            h.key_press(egui::Key::Tab);
            h.run_steps(2);
            h.event(egui::Event::Text("next".into()));
            h.run_steps(2);
            assert!(editor_text(&h).ends_with("{next}"), "{:?}", editor_text(&h));
        }
    }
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
