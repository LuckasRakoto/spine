//! Whiteboards: free-form canvases for planning the thesis (mind maps,
//! chapter structure, argument maps). Items live in board coordinates;
//! the view maps them to the screen with a pan offset and a zoom factor.
//! Boards are stored in `.spine/whiteboards.json`.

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

/// The eight resize handles around a selection box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handle {
    NW,
    N,
    NE,
    E,
    SE,
    S,
    SW,
    W,
}

impl Handle {
    pub const ALL: [Handle; 8] = [Handle::NW, Handle::N, Handle::NE, Handle::E, Handle::SE, Handle::S, Handle::SW, Handle::W];
    pub const CORNERS: [Handle; 4] = [Handle::NW, Handle::NE, Handle::SE, Handle::SW];

    /// Where the handle sits on the box: 0 is the left/top edge, 1 the
    /// right/bottom edge and 0.5 the middle.
    pub fn anchor(self) -> [f32; 2] {
        match self {
            Handle::NW => [0.0, 0.0],
            Handle::N => [0.5, 0.0],
            Handle::NE => [1.0, 0.0],
            Handle::E => [1.0, 0.5],
            Handle::SE => [1.0, 1.0],
            Handle::S => [0.5, 1.0],
            Handle::SW => [0.0, 1.0],
            Handle::W => [0.0, 0.5],
        }
    }

    pub fn is_corner(self) -> bool {
        let [x, y] = self.anchor();
        x != 0.5 && y != 0.5
    }

    /// The handle's position on `r`.
    pub fn pos(self, r: &BRect) -> Point {
        let [ax, ay] = self.anchor();
        [r.min[0] + ax * r.width(), r.min[1] + ay * r.height()]
    }
}

/// The box `start` after dragging its `handle` to `p`, like resizing in a
/// drawing app. `keep_aspect` keeps the proportions (corner handles only),
/// `from_center` resizes symmetrically about the centre. A side never
/// crosses the opposite one: the box stays at least `min` wide and high
/// (or its starting size, if that was smaller, such as a flat line).
pub fn resize_box(start: &BRect, handle: Handle, p: Point, keep_aspect: bool, from_center: bool, min: f32) -> BRect {
    let [ax, ay] = handle.anchor();
    let (w0, h0) = (start.width(), start.height());
    let (min_w, min_h) = (min.min(w0), min.min(h0));
    let c = start.center();
    // New size along each axis, before keeping the aspect ratio.
    let size = |a: f32, p: f32, lo: f32, hi: f32, mid: f32, len0: f32, min_len: f32| -> f32 {
        if a == 0.5 || len0 < 0.01 {
            len0
        } else if from_center {
            (2.0 * (p - mid).abs()).max(min_len)
        } else if a == 1.0 {
            (p - lo).max(min_len)
        } else {
            (hi - p).max(min_len)
        }
    };
    let mut w = size(ax, p[0], start.min[0], start.max[0], c[0], w0, min_w);
    let mut h = size(ay, p[1], start.min[1], start.max[1], c[1], h0, min_h);
    if keep_aspect && handle.is_corner() && w0 > 0.0 && h0 > 0.0 {
        let s = (w / w0).max(h / h0);
        w = w0 * s;
        h = h0 * s;
    }
    // Place the box: the opposite side stays put (or the centre does).
    let place = |a: f32, lo: f32, hi: f32, mid: f32, len: f32| -> (f32, f32) {
        if a == 0.5 {
            (lo, hi)
        } else if from_center {
            (mid - len / 2.0, mid + len / 2.0)
        } else if a == 1.0 {
            (lo, lo + len)
        } else {
            (hi - len, hi)
        }
    };
    let (x0, x1) = place(ax, start.min[0], start.max[0], c[0], w);
    let (y0, y1) = place(ay, start.min[1], start.max[1], c[1], h);
    BRect { min: [x0, y0], max: [x1, y1] }
}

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
    /// Size of a text item as last drawn, in board units (not saved).
    #[serde(skip)]
    pub measured: Option<[f32; 2]>,
}

impl Item {
    pub fn new(id: u64, color: [u8; 3], kind: ItemKind) -> Self {
        Item { id, color, kind, measured: None }
    }

    /// The box the item is drawn in, without line widths: what a selection
    /// box surrounds and what resizing scales.
    pub fn frame(&self) -> BRect {
        match &self.kind {
            ItemKind::Stroke { points, .. } => {
                let first = points.first().copied().unwrap_or_default();
                points.iter().fold(BRect { min: first, max: first }, |r, p| r.union(&BRect { min: *p, max: *p }))
            }
            ItemKind::Rect { rect, .. } | ItemKind::Ellipse { rect, .. } => *rect,
            ItemKind::Arrow { from, to, .. } => BRect::from_points(*from, *to),
            _ => self.bounds(),
        }
    }

    /// Scale the item from the box `from` to the box `to` (each point keeps
    /// its relative place). Text grows with the height of the box.
    pub fn scale(&mut self, from: &BRect, to: &BRect) {
        let sx = if from.width() > 0.01 { to.width() / from.width() } else { 1.0 };
        let sy = if from.height() > 0.01 { to.height() / from.height() } else { 1.0 };
        let map = |p: Point| [to.min[0] + (p[0] - from.min[0]) * sx, to.min[1] + (p[1] - from.min[1]) * sy];
        match &mut self.kind {
            ItemKind::Stroke { points, .. } => points.iter_mut().for_each(|p| *p = map(*p)),
            ItemKind::Note { rect, .. } | ItemKind::Paper { rect, .. } | ItemKind::Rect { rect, .. } | ItemKind::Ellipse { rect, .. } => {
                *rect = BRect::from_points(map(rect.min), map(rect.max));
            }
            ItemKind::Text { pos, size, .. } => {
                *pos = map(*pos);
                *size = (*size * sy).clamp(4.0, 400.0);
                if let Some(m) = &mut self.measured {
                    *m = [m[0] * sy, m[1] * sy];
                }
            }
            ItemKind::Arrow { from: a, to: b, .. } => {
                *a = map(*a);
                *b = map(*b);
            }
        }
    }

    /// Move one end of an arrow (`end`: the head, otherwise the tail).
    pub fn set_arrow_end(&mut self, end: bool, p: Point) {
        if let ItemKind::Arrow { from, to, .. } = &mut self.kind {
            if end {
                *to = p;
            } else {
                *from = p;
            }
        }
    }

    /// Approximate bounds; text size is measured when drawn, or estimated
    /// from its length.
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
            ItemKind::Text { pos, .. } if self.measured.is_some() => {
                let m = self.measured.unwrap_or_default();
                BRect::from_min_size(*pos, [m[0].max(8.0), m[1].max(8.0)])
            }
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

    pub fn text(&self) -> Option<&String> {
        match &self.kind {
            ItemKind::Note { text, .. } | ItemKind::Text { text, .. } => Some(text),
            _ => None,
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
        self.items.push(Item::new(id, color, kind));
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

    /// What a click with the select tool picks: the topmost item under `p`,
    /// or else the topmost shape whose inside `p` is in, so an empty frame
    /// can be grabbed anywhere (things drawn inside it still come first).
    pub fn pick(&self, p: Point, tol: f32) -> Option<u64> {
        self.hit(p, tol).or_else(|| {
            self.items
                .iter()
                .rev()
                .find(|i| match &i.kind {
                    ItemKind::Rect { rect, .. } => rect.contains(p),
                    ItemKind::Ellipse { rect, .. } => {
                        let c = rect.center();
                        let (rx, ry) = ((rect.width() / 2.0).max(1.0), (rect.height() / 2.0).max(1.0));
                        ((p[0] - c[0]) / rx).powi(2) + ((p[1] - c[1]) / ry).powi(2) <= 1.0
                    }
                    _ => false,
                })
                .map(|i| i.id)
        })
    }

    /// Ids of items entirely inside the rectangle (area selection).
    pub fn in_rect(&self, r: &BRect) -> Vec<u64> {
        self.items
            .iter()
            .filter(|i| {
                let f = i.frame();
                r.contains(f.min) && r.contains(f.max)
            })
            .map(|i| i.id)
            .collect()
    }

    pub fn bring_to_front(&mut self, id: u64) {
        if let Some(i) = self.items.iter().position(|it| it.id == id) {
            let it = self.items.remove(i);
            self.items.push(it);
        }
    }

    /// Put items behind everything else, keeping their order.
    pub fn send_to_back(&mut self, ids: &[u64]) {
        let (mut back, front): (Vec<Item>, Vec<Item>) = std::mem::take(&mut self.items).into_iter().partition(|i| ids.contains(&i.id));
        back.extend(front);
        self.items = back;
    }

    /// The box around the frames of the given items.
    pub fn frame_of(&self, ids: &[u64]) -> Option<BRect> {
        self.items.iter().filter(|i| ids.contains(&i.id)).map(Item::frame).reduce(|a, b| a.union(&b))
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
