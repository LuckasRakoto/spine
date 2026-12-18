//! Whiteboards: free-form canvases for planning the thesis (mind maps,
//! chapter structure, argument maps). Items live in board coordinates;
//! the view maps them to the screen with a pan offset and a zoom factor.
//! Boards are stored in `.thesis/whiteboards.json`.

use serde::{Deserialize, Serialize};
use std::path::Path;

pub type Point = [f32; 2];

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BRect {
    pub min: Point,
    pub max: Point,
}

impl BRect {
    /// The rectangle spanned by two corners, in any order.
    pub fn from_points(a: Point, b: Point) -> Self {
        BRect { min: [a[0].min(b[0]), a[1].min(b[1])], max: [a[0].max(b[0]), a[1].max(b[1])] }
    }
    pub fn from_min_size(min: Point, size: [f32; 2]) -> Self {
        BRect { min, max: [min[0] + size[0], min[1] + size[1]] }
    }
    pub fn width(&self) -> f32 {
        self.max[0] - self.min[0]
    }
    pub fn height(&self) -> f32 {
        self.max[1] - self.min[1]
    }
    pub fn center(&self) -> Point {
        [(self.min[0] + self.max[0]) / 2.0, (self.min[1] + self.max[1]) / 2.0]
    }
    pub fn contains(&self, p: Point) -> bool {
        p[0] >= self.min[0] && p[0] <= self.max[0] && p[1] >= self.min[1] && p[1] <= self.max[1]
    }
    pub fn expand(&self, by: f32) -> Self {
        BRect { min: [self.min[0] - by, self.min[1] - by], max: [self.max[0] + by, self.max[1] + by] }
    }
    pub fn translate(&mut self, d: Point) {
        self.min = add(self.min, d);
        self.max = add(self.max, d);
    }
    pub fn union(&self, o: &BRect) -> BRect {
        BRect { min: [self.min[0].min(o.min[0]), self.min[1].min(o.min[1])], max: [self.max[0].max(o.max[0]), self.max[1].max(o.max[1])] }
    }
    pub fn intersects(&self, o: &BRect) -> bool {
        self.min[0] <= o.max[0] && o.min[0] <= self.max[0] && self.min[1] <= o.max[1] && o.min[1] <= self.max[1]
    }
}

fn add(a: Point, b: Point) -> Point {
    [a[0] + b[0], a[1] + b[1]]
}

/// Distance from `p` to the segment `a`–`b`.
pub fn dist_to_segment(p: Point, a: Point, b: Point) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 { 0.0 } else { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0) };
    let (cx, cy) = (a[0] + t * dx, a[1] + t * dy);
    ((p[0] - cx).powi(2) + (p[1] - cy).powi(2)).sqrt()
}

pub fn dist_to_polyline(p: Point, pts: &[Point]) -> f32 {
    match pts {
        [] => f32::INFINITY,
        [only] => ((p[0] - only[0]).powi(2) + (p[1] - only[1]).powi(2)).sqrt(),
        _ => pts.windows(2).map(|w| dist_to_segment(p, w[0], w[1])).fold(f32::INFINITY, f32::min),
    }
}

/// Smallest size of resizable items, in board units.
pub const MIN_SIZE: f32 = 24.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ItemKind {
    /// Freehand pen stroke.
    Stroke { points: Vec<Point>, width: f32 },
    /// A sticky note with text.
    Note { rect: BRect, text: String },
    /// Free text without a background.
    Text { pos: Point, text: String, size: f32 },
    Rect { rect: BRect, width: f32 },
    Ellipse { rect: BRect, width: f32 },
    Arrow { from: Point, to: Point, width: f32 },
    /// A card linked to a paper in the library.
    Paper { rect: BRect, paper_id: u64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: u64,
    /// RGB colour.
    pub color: [u8; 3],
    #[serde(flatten)]
    pub kind: ItemKind,
}

impl Item {
    /// Approximate bounds; text size is estimated from its length.
    pub fn bounds(&self) -> BRect {
        match &self.kind {
            ItemKind::Stroke { points, width } => {
                let mut r = BRect { min: points.first().copied().unwrap_or_default(), max: points.first().copied().unwrap_or_default() };
                for p in points {
                    r = r.union(&BRect { min: *p, max: *p });
                }
                r.expand(width / 2.0)
            }
            ItemKind::Note { rect, .. } | ItemKind::Paper { rect, .. } => *rect,
            ItemKind::Rect { rect, width } | ItemKind::Ellipse { rect, width } => rect.expand(width / 2.0),
            ItemKind::Text { pos, text, size } => {
                let lines = text.lines().count().max(1) as f32;
                let longest = text.lines().map(|l| l.chars().count()).max().unwrap_or(0).max(4) as f32;
                BRect::from_min_size(*pos, [longest * size * 0.55, lines * size * 1.3])
            }
            ItemKind::Arrow { from, to, width } => BRect::from_points(*from, *to).expand(width.max(6.0)),
        }
    }

    /// Whether the board point `p` touches this item (`tol` in board units).
    pub fn hit(&self, p: Point, tol: f32) -> bool {
        match &self.kind {
            ItemKind::Stroke { points, width } => dist_to_polyline(p, points) <= tol + width / 2.0,
            ItemKind::Arrow { from, to, width } => dist_to_segment(p, *from, *to) <= tol + width / 2.0,
            ItemKind::Rect { rect, width } => {
                // Outline only, so things drawn inside a frame stay clickable.
                let outer = rect.expand(tol + width / 2.0);
                let inner = rect.expand(-(tol + width / 2.0));
                outer.contains(p) && !(inner.width() > 0.0 && inner.height() > 0.0 && inner.contains(p))
            }
            ItemKind::Ellipse { rect, width } => {
                let c = rect.center();
                let (rx, ry) = ((rect.width() / 2.0).max(1.0), (rect.height() / 2.0).max(1.0));
                let (dx, dy) = ((p[0] - c[0]) / rx, (p[1] - c[1]) / ry);
                let d = (dx * dx + dy * dy).sqrt();
                // distance to the outline, approximately, in board units
                ((d - 1.0) * rx.min(ry)).abs() <= tol + width / 2.0
            }
            ItemKind::Note { .. } | ItemKind::Paper { .. } | ItemKind::Text { .. } => self.bounds().expand(tol).contains(p),
        }
    }

    pub fn translate(&mut self, d: Point) {
        match &mut self.kind {
            ItemKind::Stroke { points, .. } => points.iter_mut().for_each(|p| *p = add(*p, d)),
            ItemKind::Note { rect, .. } | ItemKind::Paper { rect, .. } | ItemKind::Rect { rect, .. } | ItemKind::Ellipse { rect, .. } => rect.translate(d),
            ItemKind::Text { pos, .. } => *pos = add(*pos, d),
            ItemKind::Arrow { from, to, .. } => {
                *from = add(*from, d);
                *to = add(*to, d);
            }
        }
    }

    /// The resizable rectangle, for items that have one.
    pub fn rect_mut(&mut self) -> Option<&mut BRect> {
        match &mut self.kind {
            ItemKind::Note { rect, .. } | ItemKind::Paper { rect, .. } | ItemKind::Rect { rect, .. } | ItemKind::Ellipse { rect, .. } => Some(rect),
            _ => None,
        }
    }

    /// Move the bottom-right corner to `corner`, keeping a minimum size.
    pub fn resize_to(&mut self, corner: Point) {
        if let Some(r) = self.rect_mut() {
            r.max = [corner[0].max(r.min[0] + MIN_SIZE), corner[1].max(r.min[1] + MIN_SIZE)];
        }
    }

    pub fn text_mut(&mut self) -> Option<&mut String> {
        match &mut self.kind {
            ItemKind::Note { text, .. } | ItemKind::Text { text, .. } => Some(text),
            _ => None,
        }
    }

    /// Items that disappear when they are empty (an abandoned text box).
    pub fn is_empty(&self) -> bool {
        match &self.kind {
            ItemKind::Text { text, .. } => text.trim().is_empty(),
            ItemKind::Stroke { points, .. } => points.is_empty(),
            _ => false,
        }
    }
}

const MAX_UNDO: usize = 100;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Board {
    pub id: u64,
    pub name: String,
    pub items: Vec<Item>,
    pub next_id: u64,
    /// Screen offset of the board origin and zoom, restored on reopen.
    #[serde(default)]
    pub pan: [f32; 2],
    #[serde(default = "one")]
    pub zoom: f32,
    #[serde(skip)]
    undo: Vec<Vec<Item>>,
    #[serde(skip)]
    redo: Vec<Vec<Item>>,
}

fn one() -> f32 {
    1.0
}

impl Board {
    pub fn new(id: u64, name: impl Into<String>) -> Self {
        Board { id, name: name.into(), items: Vec::new(), next_id: 1, pan: [40.0, 40.0], zoom: 1.0, undo: Vec::new(), redo: Vec::new() }
    }

    /// Remember the current state so the next change can be undone.
    pub fn checkpoint(&mut self) {
        self.undo.push(self.items.clone());
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        match self.undo.pop() {
            Some(prev) => {
                self.redo.push(std::mem::replace(&mut self.items, prev));
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self) -> bool {
        match self.redo.pop() {
            Some(next) => {
                self.undo.push(std::mem::replace(&mut self.items, next));
                true
            }
            None => false,
        }
    }

    /// Add an item (call `checkpoint` first); returns its id.
    pub fn add(&mut self, color: [u8; 3], kind: ItemKind) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.items.push(Item { id, color, kind });
        id
    }

    pub fn get(&self, id: u64) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }
    pub fn get_mut(&mut self, id: u64) -> Option<&mut Item> {
        self.items.iter_mut().find(|i| i.id == id)
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|i| i.id != id);
        self.items.len() != before
    }

    /// Topmost item under `p` (items later in the list are drawn on top).
    pub fn hit(&self, p: Point, tol: f32) -> Option<u64> {
        self.items.iter().rev().find(|i| i.hit(p, tol)).map(|i| i.id)
    }

    /// Ids of items inside the rectangle.
    pub fn in_rect(&self, r: &BRect) -> Vec<u64> {
        self.items.iter().filter(|i| r.intersects(&i.bounds())).map(|i| i.id).collect()
    }

    pub fn bring_to_front(&mut self, id: u64) {
        if let Some(i) = self.items.iter().position(|it| it.id == id) {
            let it = self.items.remove(i);
            self.items.push(it);
        }
    }

    /// Remove empty leftovers (blank text boxes).
    pub fn prune_empty(&mut self) {
        self.items.retain(|i| !i.is_empty());
    }

    /// Bounds of everything on the board.
    pub fn content_bounds(&self) -> Option<BRect> {
        self.items.iter().map(Item::bounds).reduce(|a, b| a.union(&b))
    }

    /// Duplicate items, offset slightly; returns the new ids.
    pub fn duplicate(&mut self, ids: &[u64]) -> Vec<u64> {
        let copies: Vec<Item> = self.items.iter().filter(|i| ids.contains(&i.id)).cloned().collect();
        copies
            .into_iter()
            .map(|mut it| {
                it.translate([20.0, 20.0]);
                let id = self.next_id;
                self.next_id += 1;
                it.id = id;
                self.items.push(it);
                id
            })
            .collect()
    }
}

/// Fit a rectangle into a viewport: returns (pan, zoom).
pub fn fit(content: &BRect, viewport: [f32; 2], margin: f32) -> ([f32; 2], f32) {
    let w = content.width().max(1.0);
    let h = content.height().max(1.0);
    let zoom = ((viewport[0] - 2.0 * margin) / w).min((viewport[1] - 2.0 * margin) / h).clamp(MIN_ZOOM, 2.0);
    let c = content.center();
    let pan = [viewport[0] / 2.0 - c[0] * zoom, viewport[1] / 2.0 - c[1] * zoom];
    (pan, zoom)
}

pub const MIN_ZOOM: f32 = 0.1;
pub const MAX_ZOOM: f32 = 5.0;

/// Zoom by `factor` keeping the screen point `anchor` (relative to the
/// canvas) fixed. Returns the new (pan, zoom).
pub fn zoom_about(pan: [f32; 2], zoom: f32, factor: f32, anchor: [f32; 2]) -> ([f32; 2], f32) {
    let new_zoom = (zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
    let f = new_zoom / zoom;
    let pan = [anchor[0] - (anchor[0] - pan[0]) * f, anchor[1] - (anchor[1] - pan[1]) * f];
    (pan, new_zoom)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Whiteboards {
    pub boards: Vec<Board>,
    pub next_board_id: u64,
    #[serde(default)]
    pub active: Option<u64>,
}

impl Default for Whiteboards {
    fn default() -> Self {
        Whiteboards { boards: Vec::new(), next_board_id: 1, active: None }
    }
}

impl Whiteboards {
    pub fn load(path: &Path) -> Result<Self, String> {
        match std::fs::read_to_string(path) {
            Ok(s) => serde_json::from_str(&s).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        crate::fsutil::write_atomic(path, json.as_bytes()).map_err(|e| e.to_string())
    }

    /// Create a board and make it active; the name is made unique.
    pub fn create(&mut self, name: &str) -> u64 {
        let base = if name.trim().is_empty() { "Board" } else { name.trim() };
        let mut name = base.to_string();
        let mut n = 2;
        while self.boards.iter().any(|b| b.name == name) {
            name = format!("{base} {n}");
            n += 1;
        }
        let id = self.next_board_id;
        self.next_board_id += 1;
        self.boards.push(Board::new(id, name));
        self.active = Some(id);
        id
    }

    pub fn delete(&mut self, id: u64) {
        self.boards.retain(|b| b.id != id);
        if self.active == Some(id) {
            self.active = self.boards.first().map(|b| b.id);
        }
    }

    pub fn active_mut(&mut self) -> Option<&mut Board> {
        let id = self.active?;
        self.boards.iter_mut().find(|b| b.id == id)
    }

    pub fn active(&self) -> Option<&Board> {
        let id = self.active?;
        self.boards.iter().find(|b| b.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    }

    #[test]
    fn move_resize_and_bounds() {
        let mut it = Item { id: 1, color: RED, kind: ItemKind::Note { rect: BRect::from_points([0.0, 0.0], [100.0, 50.0]), text: String::new() } };
        it.translate([10.0, 5.0]);
        assert_eq!(it.bounds(), BRect::from_points([10.0, 5.0], [110.0, 55.0]));
        it.resize_to([0.0, 0.0]);
        assert_eq!(it.bounds().width(), MIN_SIZE, "never smaller than the minimum");
        it.resize_to([300.0, 200.0]);
        assert_eq!(it.bounds().max, [300.0, 200.0]);

        let mut arrow = Item { id: 2, color: RED, kind: ItemKind::Arrow { from: [0.0, 0.0], to: [10.0, 10.0], width: 2.0 } };
        arrow.translate([5.0, 5.0]);
        assert_eq!(arrow.kind, ItemKind::Arrow { from: [5.0, 5.0], to: [15.0, 15.0], width: 2.0 });
        assert!(arrow.rect_mut().is_none());
        let text = Item { id: 3, color: RED, kind: ItemKind::Text { pos: [0.0, 0.0], text: "hello\nworld!!".into(), size: 20.0 } };
        let b = text.bounds();
        assert!(b.width() > 50.0 && b.height() > 40.0);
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
        assert_eq!(b.in_rect(&BRect::from_points([60.0, 60.0], [80.0, 80.0])), vec![copies[0]]);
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
        let path = dir.path().join(".thesis/whiteboards.json");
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
        assert_eq!(loaded, wb);
        let json = std::fs::read_to_string(&path).unwrap();
        assert!(json.contains("\"type\": \"paper\""), "readable tagged JSON");
        wb.delete(b);
        assert_eq!(wb.active, Some(a));
        wb.delete(a);
        assert_eq!(wb.active, None);
        std::fs::write(&path, "{broken").unwrap();
        assert!(Whiteboards::load(&path).is_err());
    }
}
