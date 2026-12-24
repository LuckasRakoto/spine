//! The paper reader: the highlighter over text and away from it.

use super::*;
use crate::pdfview::Tool;
use egui::{CursorIcon, Pos2, vec2};

/// Drags the mouse from `a` to `b` in a few steps.
pub(super) fn mouse_drag(h: &mut Harness<'static, ThesisApp>, a: Pos2, b: Pos2) {
    let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    h.hover_at(a);
    h.step();
    h.event(button(a, true));
    h.step();
    for i in 1..=4 {
        h.hover_at(a + (b - a) * (i as f32 / 4.0));
        h.step();
    }
    h.event(button(b, false));
    h.run_steps(2);
}

/// Opens the demo paper, with `pdf` as its PDF, and picks the highlighter.
pub(super) fn open_reader(dir: &Path, pdf: Vec<u8>) -> Harness<'static, ThesisApp> {
    let root = demo_workspace(dir);
    let ws = Workspace::open(&root).unwrap();
    let mut lib = Library::load(&ws.library_path()).unwrap();
    let p = &mut lib.papers[0];
    p.annotations.clear();
    std::fs::write(ws.root.join(p.pdf.as_deref().unwrap()), pdf).unwrap();
    let id = p.id;
    lib.save(&ws.library_path()).unwrap();

    let mut h = harness(dir, root);
    h.run_steps(3);
    h.get_by_label("Library").click();
    h.run_steps(2);
    h.state_mut().ws.as_mut().unwrap().lib_ui.selected = Some(id);
    h.run_steps(2);
    h.get_by_label_contains("Read PDF").click();
    assert!(step_until(&mut h, Duration::from_secs(20), |a| a.ws.as_ref().unwrap().library.get(id).unwrap().open_count > 0));
    h.state_mut().ws.as_mut().unwrap().reader.tool = Tool::Highlight;
    h.run_steps(10);
    h
}

fn cursor_at(h: &mut Harness<'static, ThesisApp>, p: Pos2) -> CursorIcon {
    h.hover_at(p);
    h.step();
    h.output().platform_output.cursor_icon
}

/// The first place, going down from `from`, where the pointer is over text
/// (once the PDF's text has been read).
fn find_text(h: &mut Harness<'static, ThesisApp>, from: Pos2) -> Pos2 {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        for i in 0..60 {
            let p = from + vec2(0.0, 6.0 * i as f32);
            if cursor_at(h, p) == CursorIcon::Text {
                return p;
            }
        }
    }
    panic!("no text under the pointer");
}

fn highlights(h: &Harness<'static, ThesisApp>) -> Vec<([f32; 4], Vec<[f32; 4]>)> {
    let papers = &h.state().ws.as_ref().unwrap().library.papers;
    papers[0].annotations.iter().map(|a| match &a.kind {
        AnnotationKind::Highlight { rect, lines } => (*rect, lines.clone()),
        k => panic!("not a highlight: {k:?}"),
    }).collect()
}

#[test]
fn the_highlighter_selects_text_and_draws_boxes_elsewhere() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = open_reader(dir.path(), crate::pdfview::tiny_pdf());
    let zoom = h.state().ws.as_ref().unwrap().reader.zoom;
    // The text is at the top left of the page, below the toolbar's Fit button.
    let below_fit = h.get_by_label("↔ Fit").rect().left_bottom() + vec2(20.0, 20.0);
    let start = find_text(&mut h, below_fit);

    // Dragged down to the second line: a box on each line, not one big one.
    mouse_drag(&mut h, start, start + vec2(10.0, 20.0) * zoom);
    let found = highlights(&h);
    assert_eq!(found.len(), 1);
    let (rect, lines) = &found[0];
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!((lines[1][0] - 72.0).abs() < 1.0, "the second line from its start: {lines:?}");
    assert!(lines[0][2] > lines[1][2], "the first line to its end: {lines:?}");
    assert_eq!((rect[1], rect[3]), (lines[0][1], lines[1][3]));

    // Away from text it draws a box, as before.
    let blank = start + vec2(0.0, 200.0) * zoom;
    assert_eq!(cursor_at(&mut h, blank), CursorIcon::Crosshair);
    mouse_drag(&mut h, blank, blank + vec2(100.0, 50.0));
    let found = highlights(&h);
    assert_eq!(found.len(), 2);
    let (rect, lines) = &found[1];
    assert!(lines.is_empty());
    assert!((rect[2] - rect[0] - 100.0 / zoom).abs() < 1.0 && (rect[3] - rect[1] - 50.0 / zoom).abs() < 1.0, "from where the button went down: {rect:?}");
}

fn copied(h: &Harness<'static, ThesisApp>) -> Option<String> {
    h.output().platform_output.commands.iter().find_map(|c| match c {
        egui::OutputCommand::CopyText(t) => Some(t.clone()),
        _ => None,
    })
}

/// Presses ⌘C (which reaches egui as this event) and returns what was copied.
fn copy(h: &mut Harness<'static, ThesisApp>) -> Option<String> {
    h.event(egui::Event::Copy);
    h.step();
    copied(h)
}

/// Clicks `n` times in quick succession: all in one frame, as the frames of
/// this harness are too long for a double-click.
fn many_clicks(h: &mut Harness<'static, ThesisApp>, pos: Pos2, n: usize) {
    h.hover_at(pos);
    h.run_steps(2);
    for pressed in [true, false].repeat(n) {
        h.input_mut().events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
    }
    h.run_steps(2);
}

#[test]
fn the_mouse_tool_selects_and_copies_text() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = open_reader(dir.path(), sample_pdf::sample_pdf());
    h.get_by_label("Mouse").click();
    h.run_steps(2);
    assert_eq!(h.state().ws.as_ref().unwrap().reader.tool, Tool::Select);
    let zoom = h.state().ws.as_ref().unwrap().reader.zoom;
    let below_fit = h.get_by_label("↔ Fit").rect().left_bottom() + vec2(0.0, 20.0);
    // The page is as wide as the pane: find its left margin at 72 points.
    let title = find_text(&mut h, below_fit + vec2(80.0 * zoom, 0.0));
    assert_eq!(copy(&mut h), None, "nothing is selected yet");
    // The toolbar fits beside the notes, all of its buttons in reach.
    let notes = h.get_by_label("📝 Notes").rect();
    assert!(h.get_all_by_label("↗").all(|b| b.rect().right() < notes.left()));

    // From the first line of the paragraph (52 points below the top of the title) into the second.
    let first = title + vec2(0.0, 52.0 * zoom);
    let scroll = h.state().ws.as_ref().unwrap().reader.scroll_offset();
    mouse_drag(&mut h, first - vec2(110.0 * zoom, 0.0), first + vec2(500.0, 18.0) * zoom);
    let text = copy(&mut h).expect("the selection is copied");
    assert_eq!(text, "Transformers use attention only, without recurrence or convolutions.\nThey train faster and translate better than RNN baselines.");
    assert!(highlights(&h).is_empty(), "selecting adds no highlight");
    assert_eq!(h.state().ws.as_ref().unwrap().reader.scroll_offset(), scroll, "the page stays put");

    // ⌘C goes to a text box being written in, not to the pages.
    let notes = h.get_by_label("💡 Ideas").rect().left_bottom() + vec2(40.0, 40.0);
    mouse_click(&mut h, notes);
    assert_eq!(copy(&mut h), None);

    // Right-click → Copy.
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: first, button: egui::PointerButton::Secondary, pressed, modifiers: egui::Modifiers::NONE });
        h.step();
    }
    h.run_steps(2);
    h.get_by_label("Copy").click();
    h.step();
    assert_eq!(copied(&h), Some(text.clone()));
    h.run_steps(2);

    // A click clears the selection.
    mouse_click(&mut h, first);
    assert_eq!(copy(&mut h), None);

    // Selecting takes ⌘C back from the text box.
    mouse_click(&mut h, notes);
    mouse_drag(&mut h, first - vec2(110.0 * zoom, 0.0), first + vec2(500.0, 0.0) * zoom);
    assert!(copy(&mut h).is_some_and(|t| t.starts_with("Transformers") && t.ends_with("convolutions.")));

    // A double-click selects a word, a triple-click the line.
    h.run_steps(5);
    many_clicks(&mut h, first, 2);
    let word = copy(&mut h).expect("a word");
    assert!(!word.contains(' ') && text.contains(&word), "{word}");
    h.run_steps(5);
    many_clicks(&mut h, first, 3);
    assert_eq!(copy(&mut h).as_deref(), text.lines().next());

    // Another tool drops the selection.
    h.get_by_label("✋").click();
    h.run_steps(2);
    assert_eq!(copy(&mut h), None);
}

/// Held below the pane, the drag scrolls on and selects into the next page.
#[test]
fn a_selection_goes_on_over_the_next_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = open_reader(dir.path(), sample_pdf::sample_pdf());
    h.state_mut().ws.as_mut().unwrap().reader.tool = Tool::Select;
    h.run_steps(2);
    let zoom = h.state().ws.as_ref().unwrap().reader.zoom;
    let below_fit = h.get_by_label("↔ Fit").rect().left_bottom() + vec2(80.0 * zoom, 20.0);
    let title = find_text(&mut h, below_fit);

    h.event(egui::Event::PointerButton { pos: title, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
    h.step();
    let below = Pos2::new(title.x + 400.0, 1000.0);
    h.hover_at(below);
    h.run_steps(200);
    assert_eq!(h.state().ws.as_ref().unwrap().reader.current_page, 1, "scrolled to the second page");
    h.event(egui::Event::PointerButton { pos: below, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
    h.run_steps(2);
    let text = copy(&mut h).expect("a selection");
    assert!(text.contains("English constituency trees well.\nModel\nEncoder and decoder"), "{text}");
    assert!(text.ends_with("wrap every sub-layer."), "{text}");
}

#[test]
fn delete_removes_the_annotation_clicked_with_the_mouse_tool() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = open_reader(dir.path(), sample_pdf::sample_pdf());
    let zoom = h.state().ws.as_ref().unwrap().reader.zoom;
    let below_fit = h.get_by_label("↔ Fit").rect().left_bottom() + vec2(80.0 * zoom, 20.0);
    let title = find_text(&mut h, below_fit);
    let line = title + vec2(0.0, 52.0 * zoom);
    for y in [0.0, 36.0] {
        mouse_drag(&mut h, line + vec2(0.0, y * zoom), line + vec2(100.0, y) * zoom);
    }
    let made = highlights(&h);
    assert_eq!(made.len(), 2);

    h.state_mut().ws.as_mut().unwrap().reader.tool = Tool::Select;
    h.run_steps(2);
    h.key_press(egui::Key::Delete);
    h.run_steps(2);
    assert_eq!(highlights(&h).len(), 2, "none was clicked");

    // In its comment, the key is for the text.
    let on_highlight = line + vec2(50.0 * zoom, 0.0);
    mouse_click(&mut h, on_highlight);
    let editor = h.get_by_label("Highlight").rect();
    mouse_click(&mut h, editor.left_bottom() + vec2(20.0, 25.0));
    h.event(egui::Event::Text("ab".into()));
    h.key_press(egui::Key::Backspace);
    h.run_steps(2);
    let comment = |h: &Harness<'static, ThesisApp>| h.state().ws.as_ref().unwrap().library.papers[0].annotations[0].text.clone();
    assert_eq!((highlights(&h).len(), comment(&h).as_str()), (2, "a"));

    // Clicked again, the key deletes that highlight and closes its editor.
    h.run_steps(5);
    mouse_click(&mut h, on_highlight);
    h.key_press(egui::Key::Backspace);
    h.run_steps(2);
    assert_eq!(highlights(&h), made[1..]);
    assert!(h.state().ws.as_ref().unwrap().reader.open_editor().is_none());

    h.run_steps(5);
    mouse_click(&mut h, on_highlight + vec2(0.0, 36.0 * zoom));
    h.key_press(egui::Key::Delete);
    h.run_steps(2);
    assert!(highlights(&h).is_empty());

    // ⌘Z brings it back.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(2);
    assert_eq!(highlights(&h), made[1..]);
}
