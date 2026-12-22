use super::*;
use super::{geometry::*};

const RED: [u8; 3] = [255, 0, 0];

#[test]
fn rect_helpers() {
    let r = BRect::from_points([10.0, 20.0], [0.0, 0.0]);
    assert_eq!(r.min, [0.0, 0.0]);
    assert_eq!((r.width(), r.height()), (10.0, 20.0));
    assert!(r.contains([5.0, 5.0]) && !r.contains([11.0, 5.0]));
    assert!(r.intersects(&BRect::from_points([9.0, 19.0], [30.0, 30.0])));
    assert!(!r.intersects(&BRect::from_points([11.0, 0.0], [30.0, 30.0])));
    assert_eq!(r.center(), [5.0, 10.0]);
}

#[test]
fn segment_and_polyline_distance() {
    assert_eq!(dist_to_segment([5.0, 3.0], [0.0, 0.0], [10.0, 0.0]), 3.0);
    assert_eq!(dist_to_segment([-4.0, 3.0], [0.0, 0.0], [10.0, 0.0]), 5.0);
    assert_eq!(dist_to_segment([3.0, 4.0], [0.0, 0.0], [0.0, 0.0]), 5.0);
    assert_eq!(dist_to_polyline([10.0, 5.0], &[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]), 0.0);
    assert!(dist_to_polyline([0.0, 0.0], &[]).is_infinite());
}

#[test]
fn hit_testing_by_kind() {
    let mut b = Board::new(1, "t");
    let stroke = b.add(RED, ItemKind::Stroke { points: vec![[0.0, 0.0], [100.0, 0.0]], width: 2.0 });
    let frame = b.add(RED, ItemKind::Rect { rect: BRect::from_points([200.0, 0.0], [300.0, 100.0]), width: 2.0 });
    let note = b.add(RED, ItemKind::Note { rect: BRect::from_points([220.0, 20.0], [260.0, 60.0]), text: "x".into() });
    let ell = b.add(RED, ItemKind::Ellipse { rect: BRect::from_points([0.0, 200.0], [100.0, 300.0]), width: 2.0 });
    assert_eq!(b.hit([50.0, 3.0], 4.0), Some(stroke));
    assert_eq!(b.hit([50.0, 30.0], 4.0), None);
    // the frame is hit on its outline, not inside
    assert_eq!(b.hit([200.0, 50.0], 4.0), Some(frame));
    assert_eq!(b.hit([280.0, 80.0], 4.0), None);
    // the note on top of the frame wins
    assert_eq!(b.hit([240.0, 40.0], 4.0), Some(note));
    // ellipse outline, not its centre
    assert_eq!(b.hit([100.0, 250.0], 4.0), Some(ell));
    assert_eq!(b.hit([50.0, 250.0], 4.0), None);
    // ...but the select tool can pick empty shapes from inside
    assert_eq!(b.pick([50.0, 250.0], 4.0), Some(ell));
    assert_eq!(b.pick([280.0, 80.0], 4.0), Some(frame));
    assert_eq!(b.pick([240.0, 40.0], 4.0), Some(note));
    assert_eq!(b.pick([500.0, 500.0], 4.0), None);
}

#[test]
fn move_resize_and_bounds() {
    let mut it = Item::new(1, RED, ItemKind::Note { rect: BRect::from_points([0.0, 0.0], [100.0, 50.0]), text: String::new() });
    it.translate([10.0, 5.0]);
    assert_eq!(it.bounds(), BRect::from_points([10.0, 5.0], [110.0, 55.0]));
    let from = it.frame();
    it.scale(&from, &BRect::from_points([10.0, 5.0], [310.0, 105.0]));
    assert_eq!(it.bounds(), BRect::from_points([10.0, 5.0], [310.0, 105.0]));

    let mut arrow = Item::new(2, RED, ItemKind::Arrow { from: [0.0, 0.0], to: [10.0, 10.0], width: 2.0 });
    arrow.translate([5.0, 5.0]);
    assert_eq!(arrow.kind, ItemKind::Arrow { from: [5.0, 5.0], to: [15.0, 15.0], width: 2.0 });
    arrow.set_arrow_end(true, [50.0, 5.0]);
    assert_eq!(arrow.kind, ItemKind::Arrow { from: [5.0, 5.0], to: [50.0, 5.0], width: 2.0 });
    let text = Item::new(3, RED, ItemKind::Text { pos: [0.0, 0.0], text: "hello\nworld!!".into(), size: 20.0 });
    let b = text.bounds();
    assert!(b.width() > 50.0 && b.height() > 40.0);
}

#[test]
fn resize_box_by_handle() {
    let r = BRect::from_points([0.0, 0.0], [100.0, 50.0]);
    // corner: the opposite corner stays put
    assert_eq!(resize_box(&r, Handle::SE, [200.0, 80.0], false, false, MIN_SIZE), BRect::from_points([0.0, 0.0], [200.0, 80.0]));
    assert_eq!(resize_box(&r, Handle::NW, [-50.0, -10.0], false, false, MIN_SIZE), BRect::from_points([-50.0, -10.0], [100.0, 50.0]));
    // side: only one axis changes
    assert_eq!(resize_box(&r, Handle::E, [150.0, 999.0], false, false, MIN_SIZE), BRect::from_points([0.0, 0.0], [150.0, 50.0]));
    assert_eq!(resize_box(&r, Handle::N, [999.0, 20.0], false, false, MIN_SIZE), BRect::from_points([0.0, 20.0], [100.0, 50.0]));
    // never past the opposite side
    assert_eq!(resize_box(&r, Handle::W, [500.0, 0.0], false, false, MIN_SIZE), BRect::from_points([100.0 - MIN_SIZE, 0.0], [100.0, 50.0]));
    // Shift keeps the proportions
    let k = resize_box(&r, Handle::SE, [200.0, 60.0], true, false, MIN_SIZE);
    assert_eq!(k, BRect::from_points([0.0, 0.0], [200.0, 100.0]));
    // Alt resizes about the centre
    assert_eq!(resize_box(&r, Handle::E, [110.0, 0.0], false, true, MIN_SIZE), BRect::from_points([-10.0, 0.0], [110.0, 50.0]));
    // a flat line keeps its zero height
    let flat = BRect::from_points([0.0, 0.0], [100.0, 0.0]);
    assert_eq!(resize_box(&flat, Handle::SE, [50.0, 40.0], false, false, MIN_SIZE), BRect::from_points([0.0, 0.0], [50.0, 0.0]));
}

#[test]
fn scaling_items_with_their_box() {
    let from = BRect::from_points([0.0, 0.0], [100.0, 100.0]);
    let to = BRect::from_points([100.0, 0.0], [300.0, 50.0]);
    let mut stroke = Item::new(1, RED, ItemKind::Stroke { points: vec![[0.0, 0.0], [50.0, 50.0], [100.0, 100.0]], width: 3.0 });
    stroke.scale(&from, &to);
    assert_eq!(stroke.kind, ItemKind::Stroke { points: vec![[100.0, 0.0], [200.0, 25.0], [300.0, 50.0]], width: 3.0 });
    let mut text = Item::new(2, RED, ItemKind::Text { pos: [0.0, 0.0], text: "hi".into(), size: 20.0 });
    text.scale(&from, &BRect::from_points([0.0, 0.0], [200.0, 200.0]));
    assert!(matches!(text.kind, ItemKind::Text { size, .. } if size == 40.0), "text grows with its box");
    // a horizontal arrow has no height to scale
    let mut arrow = Item::new(3, RED, ItemKind::Arrow { from: [0.0, 10.0], to: [100.0, 10.0], width: 2.0 });
    let f = arrow.frame();
    arrow.scale(&f, &BRect::from_points([0.0, 10.0], [50.0, 10.0]));
    assert_eq!(arrow.kind, ItemKind::Arrow { from: [0.0, 10.0], to: [50.0, 10.0], width: 2.0 });
    // measured text bounds win over the estimate
    let mut t = Item::new(4, RED, ItemKind::Text { pos: [0.0, 0.0], text: "x".into(), size: 20.0 });
    t.measured = Some([30.0, 24.0]);
    assert_eq!(t.bounds(), BRect::from_points([0.0, 0.0], [30.0, 24.0]));
}

#[test]
fn undo_redo_and_editing() {
    let mut b = Board::new(1, "t");
    b.checkpoint();
    let a = b.add(RED, ItemKind::Text { pos: [0.0, 0.0], text: "a".into(), size: 18.0 });
    b.checkpoint();
    b.get_mut(a).unwrap().translate([5.0, 0.0]);
    assert!(b.undo());
    assert_eq!(b.get(a).unwrap().bounds().min, [0.0, 0.0]);
    assert!(b.undo());
    assert!(b.items.is_empty());
    assert!(!b.undo());
    assert!(b.redo() && b.redo());
    assert_eq!(b.get(a).unwrap().bounds().min, [5.0, 0.0]);
    assert!(!b.redo());
    // a new change clears the redo stack
    b.undo();
    b.checkpoint();
    b.remove(a);
    assert!(!b.can_redo());
    // undo history is bounded
    for _ in 0..(MAX_UNDO + 20) {
        b.checkpoint();
    }
    assert_eq!(b.undo.len(), MAX_UNDO);
}

#[test]
fn ordering_duplicates_and_pruning() {
    let mut b = Board::new(1, "t");
    let x = b.add(RED, ItemKind::Note { rect: BRect::from_points([0.0, 0.0], [50.0, 50.0]), text: "x".into() });
    let y = b.add(RED, ItemKind::Note { rect: BRect::from_points([0.0, 0.0], [50.0, 50.0]), text: "y".into() });
    assert_eq!(b.hit([10.0, 10.0], 0.0), Some(y));
    b.bring_to_front(x);
    assert_eq!(b.hit([10.0, 10.0], 0.0), Some(x));
    let copies = b.duplicate(&[x]);
    assert_eq!(copies.len(), 1);
    assert_eq!(b.get(copies[0]).unwrap().bounds().min, [20.0, 20.0]);
    assert_ne!(copies[0], x);
    b.add(RED, ItemKind::Text { pos: [0.0, 0.0], text: "  ".into(), size: 18.0 });
    b.prune_empty();
    assert_eq!(b.items.len(), 3);
    // only items entirely inside the area
    assert!(b.in_rect(&BRect::from_points([60.0, 60.0], [80.0, 80.0])).is_empty());
    assert_eq!(b.in_rect(&BRect::from_points([15.0, 15.0], [80.0, 80.0])), vec![copies[0]]);
    b.send_to_back(&[copies[0]]);
    assert_eq!(b.items[0].id, copies[0]);
    assert_eq!(b.frame_of(&[x, copies[0]]), Some(BRect::from_points([0.0, 0.0], [70.0, 70.0])));
    assert!(b.content_bounds().unwrap().max == [70.0, 70.0]);
}

#[test]
fn zoom_keeps_anchor_fixed_and_fit_centres_content() {
    let (pan, zoom) = zoom_about([0.0, 0.0], 1.0, 2.0, [100.0, 100.0]);
    assert_eq!(zoom, 2.0);
    // board point under the anchor stays under it
    let board_x = (100.0 - 0.0) / 1.0;
    assert_eq!(pan[0] + board_x * zoom, 100.0);
    let (_, z) = zoom_about([0.0, 0.0], 1.0, 1000.0, [0.0, 0.0]);
    assert_eq!(z, MAX_ZOOM);

    let content = BRect::from_points([0.0, 0.0], [200.0, 100.0]);
    let (pan, zoom) = fit(&content, [400.0, 400.0], 0.0);
    assert_eq!(zoom, 2.0);
    assert_eq!([pan[0] + 100.0 * zoom, pan[1] + 50.0 * zoom], [200.0, 200.0]);
}

#[test]
fn boards_create_delete_and_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(".spine/whiteboards.json");
    let mut wb = Whiteboards::load(&path).unwrap();
    assert!(wb.boards.is_empty());
    let a = wb.create("Chapter plan");
    let b = wb.create("Chapter plan");
    assert_eq!(wb.boards[1].name, "Chapter plan 2");
    assert_eq!(wb.active, Some(b));
    let board = wb.active_mut().unwrap();
    board.add(RED, ItemKind::Paper { rect: BRect::from_points([0.0, 0.0], [10.0, 10.0]), paper_id: 7 });
    board.add(RED, ItemKind::Stroke { points: vec![[1.0, 2.0], [3.0, 4.0]], width: 3.0 });
    wb.save(&path).unwrap();
    let loaded = Whiteboards::load(&path).unwrap();
    assert_eq!(loaded.boards[1].items, wb.boards[1].items);
    assert_eq!(loaded.next_board_id, wb.next_board_id);
    let json = std::fs::read_to_string(&path).unwrap();
    // Looking around isn't a change to the file git tracks.
    wb.boards[1].pan = [-500.0, 80.0];
    wb.boards[1].zoom = 3.0;
    wb.active = Some(a);
    wb.save(&path).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), json);
    wb.active = Some(b);
    // Files of older versions still open where they were left.
    let old = r#"{"boards": [{"id": 1, "name": "A", "items": [], "next_id": 1, "pan": [5.0, 6.0], "zoom": 2.0}], "next_board_id": 2, "active": 1}"#;
    std::fs::write(&path, old).unwrap();
    let old = Whiteboards::load(&path).unwrap();
    assert_eq!((old.active, old.boards[0].pan, old.boards[0].zoom), (Some(1), [5.0, 6.0], 2.0));
    assert!(json.contains("\"type\": \"paper\""), "readable tagged JSON");
    wb.delete(b);
    assert_eq!(wb.active, Some(a));
    wb.delete(a);
    assert_eq!(wb.active, None);
    std::fs::write(&path, "{broken").unwrap();
    assert!(Whiteboards::load(&path).is_err());
}
