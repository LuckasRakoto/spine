//! Side panels slide in and out, and keep their size whatever they hold.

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

/// Resizing the window keeps each panel's share of it: the PDF doesn't take
/// the whole window when it gets narrower, and comes back as it was when it
/// grows again. Dragging the PDF's edge sets its new share.
#[test]
fn panels_keep_their_share_when_the_window_is_resized() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root);
    h.run_steps(5);
    assert!(h.state().ws.as_ref().unwrap().show_preview);
    let editor = |h: &Harness<'static, ThesisApp>| h.get_by_label("Editor: main.tex").rect();
    // The PDF fills the window right of the editor.
    let pdf_share = |h: &Harness<'static, ThesisApp>, w: f32| (w - editor(h).right()) / w;

    let at_1500 = pdf_share(&h, 1500.0);
    let editor_1500 = editor(&h).width() / 1500.0;
    assert!((0.3..0.5).contains(&at_1500), "the PDF's default share: {at_1500}");

    h.set_size(egui::vec2(900.0, 700.0));
    h.run_steps(5);
    let at_900 = pdf_share(&h, 900.0);
    assert!((at_900 - at_1500).abs() < 0.03, "same share at 900: {at_900} vs {at_1500}");
    assert!(editor(&h).width() > 250.0, "the editor keeps room: {:?}", editor(&h));

    h.set_size(egui::vec2(1500.0, 950.0));
    h.run_steps(5);
    assert!((pdf_share(&h, 1500.0) - at_1500).abs() < 0.005, "back as it was");
    assert!((editor(&h).width() / 1500.0 - editor_1500).abs() < 0.005, "the editor too");

    // Drag the PDF's edge 300 points to the right: it gets narrower.
    let from = egui::pos2(editor(&h).right() + 6.0, 500.0);
    let to = from + egui::vec2(300.0, 0.0);
    let drag_edge = |h: &mut Harness<'static, ThesisApp>| {
        h.event(egui::Event::PointerMoved(from));
        h.step();
        h.event(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
        h.step();
        for i in 1..=10 {
            h.event(egui::Event::PointerMoved(from + (to - from) * (i as f32 / 10.0)));
            h.step();
        }
        h.event(egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
        h.run_steps(3);
    };
    drag_edge(&mut h);
    let dragged = pdf_share(&h, 1500.0);
    assert!(dragged < at_1500 - 0.1, "the drag made the PDF narrower: {dragged} vs {at_1500}");
    h.set_size(egui::vec2(1000.0, 700.0));
    h.run_steps(5);
    let after = pdf_share(&h, 1000.0);
    assert!((after - dragged).abs() < 0.03, "the dragged share holds: {after} vs {dragged}");
}

/// A heading longer than the Outline is wide scrolls inside the panel: it
/// used to widen the panel past what it paints, leaving a black gap between
/// the outline and the editor.
#[test]
fn long_outline_titles_scroll_inside_the_panel() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    std::fs::write(
        root.join("chapters/introduction.tex"),
        "\\chapter{Introduction}\n\\section{Ensembles, paramètres et variables de décisions du problème maître et du sous-problème}\n",
    )
    .unwrap();
    let mut h = harness(dir.path(), root.clone());
    h.run_steps(3);
    {
        let ws = h.state_mut().ws.as_mut().unwrap();
        ws.left_tab = crate::app::LeftTab::Outline;
        ws.request_scan();
    }
    let scanned = step_until(&mut h, Duration::from_secs(10), |a| {
        a.ws.as_ref().is_some_and(|w| w.scan.outline.iter().any(|i| i.title.contains("sous-problème")))
    });
    assert!(scanned, "the long heading is in the outline");
    h.run_steps(5);
    let panel = h.state().ws.as_ref().unwrap().anchors[&crate::tour::Anchor::Files];
    // The panel keeps its share of the window (16% of 1500 points).
    assert!(panel.width() < 260.0, "the panel stays at its share: {panel:?}");
    let compile = h.get_by_label("Compile").rect();
    assert!(compile.left() - panel.right() < 40.0, "the editor starts right after the panel: {panel:?} {compile:?}");
}

/// ⌘F searches the pane clicked last: the PDF after a click in it, the
/// source after a click in the editor.
#[test]
fn find_goes_to_the_pane_in_use() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let pdf = dir.path().join("t.pdf");
    std::fs::write(&pdf, crate::pdfview::tiny_pdf()).unwrap();
    let mut h = harness(dir.path(), root);
    h.run_steps(3);
    h.state_mut().ws.as_mut().unwrap().preview.load(&pdf);
    for _ in 0..50 {
        h.run_steps(1);
        if h.state().ws.as_ref().unwrap().preview.page_count() == 1 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(h.state().ws.as_ref().unwrap().preview.page_count(), 1);

    // A click in the PDF's toolbar, then ⌘F: the PDF's find bar.
    h.get_by_label("+").click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
    h.run_steps(2);
    let ws = h.state().ws.as_ref().unwrap();
    assert!(ws.preview.find_is_open());
    assert!(!ws.editor.find.open, "the editor's find stays closed");
    h.event(egui::Event::Text("brave".into())); // the find field has the focus
    for _ in 0..50 {
        h.run_steps(1);
        if h.get_all_by_label("1 / 1").count() == 2 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    // "1 / 1" twice: the page number, and the one match.
    assert_eq!(h.get_all_by_label("1 / 1").count(), 2, "one match in the PDF");

    // A click in the editor, then ⌘F: the editor's find bar.
    h.get_by_label("Editor: main.tex").click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
    h.run_steps(2);
    let ws = h.state().ws.as_ref().unwrap();
    assert!(ws.editor.find.open);
    assert!(!ws.preview.active);
}
