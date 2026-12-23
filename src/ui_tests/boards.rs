//! The whiteboard and the grapher, end to end.

use super::*;

/// Whiteboard: create a board, draw, add and edit a note, move it, undo,
/// pin a paper and jump to it, and check the board is saved.
#[test]
fn whiteboard_ui_flow() {
    use crate::whiteboard::ItemKind;
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    // Short frames, so two clicks can form a double-click.
    let cfg = dir.path().join("config.json");
    crate::config::AppConfig { theme: crate::theme::ThemeChoice::Dark, tour_seen: true, ..Default::default() }.save(&cfg).unwrap();
    let open = root.clone();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1500.0, 950.0))
        .with_step_dt(1.0 / 60.0)
        .build_eframe(move |cc| ThesisApp::with_config(cc, cfg, Some(open)));
    h.run_steps(3);
    fn ws<'a>(h: &'a Harness<'static, ThesisApp>) -> &'a crate::app::WsState {
        h.state().ws.as_ref().unwrap()
    }
    let count = |h: &Harness<'static, ThesisApp>, f: fn(&ItemKind) -> bool| crate::whiteboard_view::board_of(ws(h)).items.iter().filter(|i| f(&i.kind)).count();

    h.get_by_label("Whiteboard").click();
    h.run_steps(2);
    assert_eq!(ws(&h).view, View::Whiteboard);
    h.get_by_label("Blank board").click();
    h.run_steps(3);
    assert_eq!(ws(&h).boards.boards.len(), 1);

    // Draw a stroke with the pen.
    h.get_by_label("Pen").click();
    h.run_steps(1);
    let canvas = h.get_by_label("Whiteboard canvas").rect();
    let at = |x: f32, y: f32| canvas.min + egui::vec2(x, y);
    h.hover_at(at(100.0, 100.0));
    h.run_steps(1);
    h.drag_at(at(100.0, 100.0));
    h.run_steps(1);
    for i in 1..=10 {
        h.hover_at(at(100.0 + i as f32 * 15.0, 100.0 + (i % 3) as f32 * 10.0));
        h.run_steps(1);
    }
    h.drop_at(at(250.0, 110.0));
    h.run_steps(2);
    assert_eq!(count(&h, |k| matches!(k, ItemKind::Stroke { .. })), 1, "one stroke drawn");

    // Place a sticky note and type into it.
    h.get_by_label("Sticky note").click();
    h.run_steps(1);
    h.hover_at(at(400.0, 300.0));
    h.run_steps(1);
    h.drag_at(at(400.0, 300.0));
    h.run_steps(1);
    h.drop_at(at(400.0, 300.0));
    h.run_steps(3);
    assert!(ws(&h).board_ui.editing.is_some(), "new note is in edit mode");
    h.event(egui::Event::Text("Research question".into()));
    h.run_steps(2);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(ws(&h).board_ui.editing.is_none());
    let note = crate::whiteboard_view::board_of(ws(&h)).items.iter().find(|i| matches!(i.kind, ItemKind::Note { .. })).cloned().expect("note");
    assert!(matches!(&note.kind, ItemKind::Note { text, .. } if text == "Research question"));
    let before = note.bounds();

    // Drag the note with the select tool, then undo the move.
    assert_eq!(ws(&h).board_ui.tool, crate::whiteboard_view::BoardTool::Select);
    h.hover_at(at(400.0, 300.0));
    h.run_steps(1);
    h.drag_at(at(400.0, 300.0));
    h.run_steps(1);
    for i in 1..=5 {
        h.hover_at(at(400.0 + i as f32 * 20.0, 300.0));
        h.run_steps(1);
    }
    h.drop_at(at(500.0, 300.0));
    h.run_steps(2);
    let moved = crate::whiteboard_view::board_of(ws(&h)).get(note.id).unwrap().bounds();
    assert!(moved.min[0] > before.min[0] + 50.0, "note moved: {before:?} -> {moved:?}");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(2);
    assert_eq!(crate::whiteboard_view::board_of(ws(&h)).get(note.id).unwrap().bounds(), before, "undo restores the position");

    // Drag the pointer from one screen point to another.
    fn drag(h: &mut Harness<'static, ThesisApp>, from: egui::Pos2, to: egui::Pos2) {
        h.hover_at(from);
        h.run_steps(1);
        h.drag_at(from);
        h.run_steps(1);
        for i in 1..=6 {
            h.hover_at(from + (to - from) * (i as f32 / 6.0));
            h.run_steps(1);
        }
        h.drop_at(to);
        h.run_steps(2);
    }
    let to_screen = |h: &Harness<'static, ThesisApp>, q: [f32; 2]| {
        let b = crate::whiteboard_view::board_of(ws(h));
        canvas.min + egui::vec2(b.pan[0] + q[0] * b.zoom, b.pan[1] + q[1] * b.zoom)
    };

    // Resize the note from the bottom-right handle of its selection box.
    h.state_mut().ws.as_mut().unwrap().board_ui.selected = vec![note.id];
    h.run_steps(2);
    let corner = to_screen(&h, before.max) + egui::vec2(6.0, 6.0);
    drag(&mut h, corner, corner + egui::vec2(60.0, 40.0));
    let resized = crate::whiteboard_view::board_of(ws(&h)).get(note.id).unwrap().bounds();
    assert_eq!(resized.min, before.min, "the opposite corner stays put");
    assert!(resized.width() > before.width() + 40.0 && resized.height() > before.height() + 25.0, "note resized: {before:?} -> {resized:?}");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(2);
    assert_eq!(crate::whiteboard_view::board_of(ws(&h)).get(note.id).unwrap().bounds(), before, "undo restores the size");

    // Dragging over empty space selects what is inside, without panning.
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(ws(&h).board_ui.selected.is_empty());
    let pan = crate::whiteboard_view::board_of(ws(&h)).pan;
    let (a, z) = (to_screen(&h, before.min) - egui::vec2(20.0, 20.0), to_screen(&h, before.max) + egui::vec2(20.0, 20.0));
    drag(&mut h, a, z);
    assert_eq!(ws(&h).board_ui.selected, vec![note.id], "area selection picks the note");
    assert_eq!(crate::whiteboard_view::board_of(ws(&h)).pan, pan, "dragging empty space doesn't pan");

    // Arrow keys nudge the selection.
    h.key_press(egui::Key::ArrowRight);
    h.run_steps(2);
    assert_eq!(crate::whiteboard_view::board_of(ws(&h)).get(note.id).unwrap().bounds().min[0], before.min[0] + 1.0);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(2);

    // Pin a paper from the library, then double-click it to open it.
    let paper = ws(&h).library.papers[0].clone();
    h.get_by_label("Paper").click();
    h.run_steps(2);
    h.get_by_label_contains(&paper.entry.display_title()).click();
    h.run_steps(3);
    let card = crate::whiteboard_view::board_of(ws(&h)).items.iter().find(|i| matches!(i.kind, ItemKind::Paper { .. })).cloned().expect("paper card");
    assert!(matches!(card.kind, ItemKind::Paper { paper_id, .. } if paper_id == paper.id));
    let c = card.bounds().center();
    let b = crate::whiteboard_view::board_of(ws(&h));
    let screen = canvas.min + egui::vec2(b.pan[0] + c[0] * b.zoom, b.pan[1] + c[1] * b.zoom);
    h.hover_at(screen);
    // let the earlier picker click age, or this would count as a triple-click
    h.run_steps(40);
    for pressed in [true, false, true, false] {
        h.event(egui::Event::PointerButton { pos: screen, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        h.step();
    }
    h.run_steps(2);
    assert_eq!(ws(&h).view, View::Library, "double-clicking a paper card opens it");
    assert_eq!(ws(&h).lib_ui.selected, Some(paper.id));

    // Saved to .spine/whiteboards.json after a short delay.
    let path = root.join(".spine/whiteboards.json");
    assert!(step_until(&mut h, Duration::from_secs(30), |_| path.is_file()), "whiteboards saved");
    let saved = crate::whiteboard::Whiteboards::load(&path).unwrap();
    assert_eq!(saved.boards[0].items.len(), 3);

    // A board generated from the thesis outline has a note per chapter.
    h.state_mut().ws.as_mut().unwrap().board_from_outline();
    h.run_steps(1);
    let chapters = ws(&h).scan.outline.iter().filter(|o| o.level == ws(&h).scan.outline.iter().map(|o| o.level).min().unwrap()).count();
    assert!(chapters > 0);
    assert_eq!(count(&h, |k| matches!(k, ItemKind::Note { .. })), chapters);
}

#[test]
fn grapher_ui_flow_and_hidden_sidebar_tools() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root.clone());
    h.run_steps(3);
    h.get_by_label("Function grapher").click();
    h.run_steps(2);
    assert_eq!(h.state().ws.as_ref().unwrap().view, View::Grapher);
    h.get_by_label("Add function").click();
    h.run_steps(2);
    assert_eq!(h.state().ws.as_ref().unwrap().graph.curves.len(), 2);

    // Dragging the plot moves the window.
    let before = h.state().ws.as_ref().unwrap().graph.window;
    let plot = h.get_by_label("Function plot").rect();
    h.drag_at(plot.center());
    h.run_steps(1);
    h.hover_at(plot.center() + egui::vec2(60.0, 0.0));
    h.run_steps(1);
    h.drop_at(plot.center() + egui::vec2(100.0, 0.0));
    h.run_steps(2);
    let after = h.state().ws.as_ref().unwrap().graph.window;
    assert!(after.x_min < before.x_min, "dragging right shows what is to the left: {before:?} → {after:?}");
    assert!((after.width() - before.width()).abs() < 1e-9);

    // Saved to .spine/grapher.json after a short delay.
    let file = root.join(".spine/grapher.json");
    assert!(step_until(&mut h, Duration::from_secs(30), |_| file.is_file()));
    assert_eq!(crate::grapher::Graph::load(&file).unwrap().curves.len(), 2);

    // Hiding tools in Settings takes them out of the sidebar.
    h.get_by_label("Settings").click();
    h.run_steps(2);
    let checkbox = |h: &Harness<'static, ThesisApp>, name: &str| {
        h.get_all_by_label(name).find(|n| n.accesskit_node().role() == egui::accesskit::Role::CheckBox).expect("the checkbox").click();
    };
    checkbox(&h, "Function grapher");
    h.run_steps(1);
    checkbox(&h, "Whiteboard");
    h.run_steps(2);
    assert!(h.query_by_label("Function grapher").is_some(), "the checkbox stays");
    assert_eq!(h.state().config.hidden_tools, vec!["grapher".to_string(), "whiteboard".to_string()]);
    h.get_by_label("Write").click();
    h.run_steps(2);
    assert!(h.query_by_label("Function grapher").is_none());
    assert!(h.query_by_label("Whiteboard").is_none());
    assert!(h.query_by_label("Library").is_some());
}

/// Scrolling around a board and opening another one don't touch the file git
/// tracks, and are remembered when the project is opened again.
#[test]
fn looking_around_a_board_is_not_a_change() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root.clone());
    h.run_steps(3);
    h.get_by_label("Whiteboard").click();
    h.run_steps(2);
    {
        let w = h.state_mut().ws.as_mut().unwrap();
        w.boards.create("First");
        w.boards.create("Second");
        w.boards_changed();
        w.save_boards_now();
    }
    h.run_steps(2);
    let path = root.join(".spine/whiteboards.json");
    let saved = std::fs::read_to_string(&path).unwrap();

    h.get_by_label("First").click();
    h.run_steps(2);
    let canvas = h.get_by_label("Whiteboard canvas").rect();
    h.hover_at(canvas.center());
    h.run_steps(1);
    h.event(egui::Event::MouseWheel { source: egui::MouseWheelSource::Unknown, unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -120.0), phase: egui::TouchPhase::Move, modifiers: egui::Modifiers::NONE });
    h.run_steps(30);
    let board = crate::whiteboard_view::board_of(h.state().ws.as_ref().unwrap()).clone();
    assert_eq!(board.name, "First");
    assert!(board.pan[1] < 0.0, "scrolled: {:?}", board.pan);
    h.state_mut().shutdown_for_test();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), saved, "the tracked file didn't change");
    drop(h);

    let mut h = harness(dir.path(), root);
    h.run_steps(3);
    let again = crate::whiteboard_view::board_of(h.state().ws.as_ref().unwrap());
    assert_eq!((again.id, again.pan, again.zoom), (board.id, board.pan, board.zoom));
}
