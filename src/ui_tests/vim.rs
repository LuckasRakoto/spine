//! The editor's vim mode, end to end.

use super::*;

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
    h.run_steps(2);
    assert!(h.query_by_label(":w").is_some(), "the : command line shows in the status bar");
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert!(std::fs::read_to_string(root.join("main.tex")).unwrap().starts_with("% vim was here\n"));

    // Switching it off restores normal typing.
    h.state_mut().config.vim_mode = false;
    h.run_steps(2);
    assert!(h.state().ws.as_ref().unwrap().editor.vim.is_none());
}

/// The editor scrolls with the end of the selection being moved, up as well
/// as down, in visual and visual line mode.
#[test]
fn visual_mode_scrolls_with_the_cursor() {
    const LINES: usize = 200;
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let text = vec!["some text"; LINES].join("\n");
    std::fs::write(root.join("main.tex"), &text).unwrap();
    let mut h = harness(dir.path(), root);
    h.state_mut().config.vim_mode = true;
    h.run_steps(3);
    let ed = || "Editor: main.tex";
    // The box is taller than the window: a click on its middle would miss.
    h.get_by_label(ed()).focus();
    h.run_steps(2);
    // Where line `n` (from 0) is in the window; the text box has a margin of
    // 4 above the text and 120 below it.
    let line_y = |h: &Harness<'static, ThesisApp>, n: usize| {
        let r = h.get_by_label(ed()).rect();
        r.top() + 4.0 + (r.height() - 124.0) * n as f32 / LINES as f32
    };
    let shown = |h: &Harness<'static, ThesisApp>, n: usize| (80.0..930.0).contains(&line_y(h, n));
    for mode in ["v", "V"] {
        // From the middle of a line, up and then back down past the start.
        h.get_by_label(ed()).type_text("150Gll");
        h.run_steps(5);
        assert!(shown(&h, 149) && !shown(&h, 49), "{mode}: starts at line 150");
        h.get_by_label(ed()).type_text(mode);
        h.run_steps(2);
        h.get_by_label(ed()).type_text("100k");
        h.run_steps(5);
        assert!(shown(&h, 49), "{mode}: up to line 50, which is at y = {}", line_y(&h, 49));
        h.get_by_label(ed()).type_text("k");
        h.run_steps(5);
        assert!(shown(&h, 48), "{mode}: one more line up");
        h.get_by_label(ed()).type_text("141j");
        h.run_steps(5);
        assert!(shown(&h, 189), "{mode}: down to line 190, which is at y = {}", line_y(&h, 189));
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
    }
    assert_eq!(editor_text(&h), text, "moving changes nothing");
}
