//! Whiteboards: free-form canvases for planning the thesis (mind maps,
//! chapter structure, argument maps). Items live in board coordinates;
//! the view maps them to the screen with a pan offset and a zoom factor.
//! Boards are stored in `.spine/whiteboards.json`, which git tracks; where
//! you are on them is kept apart (`whiteboard_view::places`).

use serde::{Deserialize, Serialize};
use std::path::Path;

mod geometry;

use geometry::add;

pub(crate) use geometry::{Handle, MIN_SIZE, dist_to_polyline, dist_to_segment, fit, resize_box, zoom_about};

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
    /// Screen offset of the board origin and zoom. Read from files of older
    /// versions, but not written: git would show a change on every scroll.
    #[serde(default, skip_serializing)]
    pub pan: [f32; 2],
    #[serde(default = "one", skip_serializing)]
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Whiteboards {
    pub boards: Vec<Board>,
    pub next_board_id: u64,
    /// The open board (not written either).
    #[serde(default, skip_serializing)]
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
mod tests;
