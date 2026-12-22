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
