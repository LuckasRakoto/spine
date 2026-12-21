//! Side panels slide in and out.

use super::*;

type H = Harness<'static, ThesisApp>;

fn editor_width(h: &H) -> f32 {
    h.get_by_label("Editor: main.tex").rect().width()
}

fn click_toggle(h: &H, label: &str) {
    h.get_all_by_label(label).find(|n| n.accesskit_node().role() == egui::accesskit::Role::Button).expect("the toolbar button").click();
}

/// The editor's width over the next 12 frames (a fifth of a second at 60 fps).
fn widths(h: &mut H) -> Vec<f32> {
    (0..12)
        .map(|_| {
            h.step();
            editor_width(h)
        })
        .collect()
}

/// With animations on, `widths` go from `open` to `closed` over several
/// frames, in about a tenth of a second; off, at once.
fn check_slide(widths: &[f32], closed: f32, open: f32, animations: bool) {
    let between = widths.iter().filter(|&&w| w < closed - 1.0 && w > open + 1.0).count();
    if animations {
        assert!(between >= 3, "slides in over several frames: {widths:?}");
        let last_between = widths.iter().rposition(|&w| w > open + 1.0).unwrap();
        assert!(last_between <= 9, "done in about a tenth of a second (6 frames at 60 fps): {widths:?}");
    } else {
        assert_eq!(between, 0, "at once: {widths:?}");
    }
}

/// With animations on, the PDF panel slides in over about a tenth of a
/// second (the editor narrows bit by bit); off, it's there at once.
#[test]
fn panels_slide_in_quickly_with_animations_on() {
    for animations in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let root = demo_workspace(dir.path());
        let config = crate::config::AppConfig { tour_seen: true, animations, ..Default::default() };
        let mut h = harness_with_step(dir.path(), root, config, 1.0 / 60.0);
        h.run_steps(5);
        assert!(h.state().ws.as_ref().unwrap().show_preview);
        click_toggle(&h, "PDF");
        h.run_steps(30);
        let without = editor_width(&h);
        click_toggle(&h, "PDF");
        h.run_steps(30);
        let with = editor_width(&h);
        assert!(with < without - 200.0, "the PDF takes room: {with} vs {without}");

        // Again, frame by frame.
        click_toggle(&h, "PDF");
        h.run_steps(30);
        click_toggle(&h, "PDF");
        check_slide(&widths(&mut h), without, with, animations);
    }
}

/// The Chatbot panel slides in like the PDF, the very first time too: it
/// starts closed and isn't drawn then, and used to appear at once on its
/// first opening.
#[test]
fn chatbot_slides_in_from_its_first_opening() {
    for animations in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let root = demo_workspace(dir.path());
        let config = crate::config::AppConfig { tour_seen: true, animations, ..Default::default() };
        let mut h = harness_with_step(dir.path(), root, config, 1.0 / 60.0);
        h.run_steps(5);
        assert!(!h.state().ws.as_ref().unwrap().show_assistant);
        let without = editor_width(&h);
        click_toggle(&h, "Chatbot");
        let first = widths(&mut h);
        h.run_steps(30);
        let with = editor_width(&h);
        assert!(with < without - 200.0, "the chatbot takes room: {with} vs {without}");
        check_slide(&first, without, with, animations);

        // Closed and opened again.
        click_toggle(&h, "Chatbot");
        h.run_steps(30);
        assert_eq!(editor_width(&h), without);
        click_toggle(&h, "Chatbot");
        check_slide(&widths(&mut h), without, with, animations);
    }
}
