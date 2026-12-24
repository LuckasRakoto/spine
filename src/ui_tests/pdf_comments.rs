//! The comments other apps saved in a paper's PDF: in the reader and in the
//! overview.

use super::*;
use crate::pdfview::{Tool, commented_pdf};
use egui::{CursorIcon, Pos2, vec2};

type H = Harness<'static, ThesisApp>;

fn open_text(h: &H) -> Option<String> {
    h.state().ws.as_ref().unwrap().reader.open_comment_text().map(str::to_string)
}

/// The middle of the note at 72, 72 on the first page.
fn find_note(h: &mut H) -> Pos2 {
    let zoom = h.state().ws.as_ref().unwrap().reader.zoom;
    let fit = h.get_by_label("↔ Fit").rect();
    let left = h.get_by_label("−").rect().left() + 12.0 + 82.0 * zoom;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        for i in 0..60 {
            let p = Pos2::new(left, fit.bottom() + 4.0 * i as f32);
            h.hover_at(p);
            h.run_steps(2);
            if h.output().platform_output.cursor_icon == CursorIcon::PointingHand {
                return p + vec2(0.0, 6.0);
            }
        }
    }
    panic!("no note under the pointer");
}

#[test]
fn a_comment_from_another_app_opens_with_a_click() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = reader::open_reader(dir.path(), commented_pdf());
    h.state_mut().ws.as_mut().unwrap().reader.tool = Tool::Browse;
    h.run_steps(2);
    let note = find_note(&mut h);
    mouse_click(&mut h, note);
    h.run_steps(2);
    assert_eq!(open_text(&h).as_deref(), Some("Is this claim\nsupported?"));
    h.get_by_label("Yes, see –2.");
    assert_eq!(h.get_all_by_label("Dr. Reed").count(), 2, "the comment and the second reply");
    assert!(h.state().ws.as_ref().unwrap().library.papers[0].annotations.is_empty(), "it isn't copied to the library");

    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert_eq!(open_text(&h), None);

    // With the mouse tool too; a click elsewhere closes it.
    h.state_mut().ws.as_mut().unwrap().reader.tool = Tool::Select;
    h.run_steps(5);
    mouse_click(&mut h, note);
    h.run_steps(5);
    assert!(open_text(&h).is_some());
    mouse_click(&mut h, note + vec2(0.0, 250.0));
    assert_eq!(open_text(&h), None);
}

#[test]
fn the_overview_lists_the_comments_and_opens_them_in_the_reader() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = reader::open_reader(dir.path(), commented_pdf());
    h.state_mut().ws.as_mut().unwrap().lib_ui.tab = crate::library_view::PaperTab::Overview;
    let start = Instant::now();
    while h.query_by_label("💬 Comments in the PDF (4)").is_none() {
        assert!(start.elapsed() < Duration::from_secs(20), "the comments are listed");
        h.step();
    }
    h.get_by_label("Rephrase");
    h.get_by_label("Good.");
    h.get_by_label("p. 2").scroll_to_me();
    h.run_steps(20);
    h.get_by_label("p. 2").click();
    assert!(step_until(&mut h, Duration::from_secs(10), |a| a.ws.as_ref().unwrap().reader.open_comment_text() == Some("été")));
    h.run_steps(5);
    assert_eq!(h.state().ws.as_ref().unwrap().reader.current_page, 1);
}
