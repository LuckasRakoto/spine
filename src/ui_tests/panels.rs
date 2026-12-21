//! The side panels keep their size whatever they hold.

use super::*;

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
