//! Dragging the PDF around with the mouse, in the thesis preview and with the
//! paper reader's hand tool.

use super::*;
use crate::pdfview::{PdfViewer, Tool};
use egui::{CursorIcon, Event, Modifiers, PointerButton, Pos2, Vec2, vec2};

type H = Harness<'static, ThesisApp>;
type Viewer = fn(&H) -> &PdfViewer;

fn preview(h: &H) -> &PdfViewer {
    &h.state().ws.as_ref().unwrap().preview
}

fn reader(h: &H) -> &PdfViewer {
    &h.state().ws.as_ref().unwrap().reader
}

fn button(h: &mut H, pos: Pos2, pressed: bool) {
    h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    h.step();
}

/// Press at `from`, move by `by` in steps and hold still, so that letting go
/// doesn't throw the page. Returns the cursor shown before and during.
fn drag(h: &mut H, from: Pos2, by: Vec2) -> (CursorIcon, CursorIcon) {
    h.hover_at(from);
    h.run_steps(3);
    let before = h.output().platform_output.cursor_icon;
    button(h, from, true);
    for i in 1..=10 {
        h.event(Event::PointerMoved(from + by * (i as f32 / 10.0)));
        h.step();
    }
    let during = h.output().platform_output.cursor_icon;
    h.run_steps(20);
    button(h, from + by, false);
    h.run_steps(5);
    (before, during)
}

/// The page follows the mouse both ways, and the cursor is a hand.
fn check_drag(h: &mut H, viewer: Viewer, at: Pos2) {
    let start = viewer(h).scroll_offset();
    let cursors = drag(h, at, vec2(-60.0, -200.0));
    assert_eq!(cursors, (CursorIcon::Grab, CursorIcon::Grabbing));
    let moved = viewer(h).scroll_offset() - start;
    assert!((moved - vec2(60.0, 200.0)).length() < 15.0, "the page follows the mouse: {moved:?}");
    drag(h, at, vec2(60.0, 200.0));
    let back = viewer(h).scroll_offset() - start;
    assert!(back.length() < 15.0, "and back: {back:?}");
}

fn open(dir: &Path) -> H {
    let root = demo_workspace(dir);
    let config = crate::config::AppConfig { tour_seen: true, ..Default::default() };
    let mut h = harness_with_step(dir, root, config, 1.0 / 60.0);
    h.run_steps(3);
    h
}

/// Zoom in, so the page is wider than its pane too. (Not further than needed:
/// the headless tests take textures up to 2048 pixels.)
fn zoom_in(h: &mut H, times: usize) {
    for _ in 0..times {
        h.get_by_label("+").click();
        h.run_steps(2);
    }
}

#[test]
fn the_mouse_drags_the_thesis_preview() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = open(dir.path());
    let pdf = dir.path().join("sample.pdf");
    std::fs::write(&pdf, sample_pdf::sample_pdf()).unwrap();
    h.state_mut().ws.as_mut().unwrap().preview.load(&pdf);
    assert!(step_until(&mut h, Duration::from_secs(10), |a| a.ws.as_ref().unwrap().preview.page_count() == 2));
    zoom_in(&mut h, 5);
    let at = h.state().ws.as_ref().unwrap().anchors[&crate::tour::Anchor::Preview].center();
    check_drag(&mut h, preview, at);
}

/// Only the hand tool moves the page, and a plain click with it still opens
/// an annotation.
#[test]
fn the_hand_tool_drags_the_paper_reader() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = open(dir.path());
    h.get_by_label("Library").click();
    h.run_steps(3);
    let id = h.state().ws.as_ref().unwrap().library.papers[0].id;
    h.state_mut().ws.as_mut().unwrap().lib_ui.selected = Some(id);
    h.run_steps(3);
    h.get_by_label_contains("Read PDF").click();
    assert!(step_until(&mut h, Duration::from_secs(10), |a| a.ws.as_ref().unwrap().reader.page_count() > 0));
    h.run_steps(20);
    let annotations = |h: &H| h.state().ws.as_ref().unwrap().library.get(id).unwrap().annotations.len();
    let count = annotations(&h);

    // The hand's button is in the reader's toolbar, above the pages.
    let hand = h.get_by_label("✋").rect();
    let at = hand.center() + vec2(100.0, 400.0);

    // A click still selects: look down the page for the highlight.
    let hit = (0..30).any(|i| {
        mouse_click(&mut h, Pos2::new(at.x - 200.0, hand.bottom() + 20.0 + 20.0 * i as f32));
        reader(&h).open_editor().is_some()
    });
    assert!(hit, "clicking the highlight opens its editor");
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(reader(&h).open_editor().is_none());

    zoom_in(&mut h, 1);
    check_drag(&mut h, reader, at);
    assert_eq!(annotations(&h), count, "dragging draws nothing");

    // The highlighter draws with the same drag, and the page stays put.
    h.state_mut().ws.as_mut().unwrap().reader.tool = Tool::Highlight;
    h.run_steps(2);
    let start = reader(&h).scroll_offset();
    drag(&mut h, at, vec2(-60.0, -200.0));
    assert_eq!(reader(&h).scroll_offset(), start);
    assert_eq!(annotations(&h), count + 1);
}
