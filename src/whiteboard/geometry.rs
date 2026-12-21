//! Geometry on the board: distances for hit tests, resizing by a handle, and
//! fitting or zooming the view.

use super::*;

pub(super) fn add(a: Point, b: Point) -> Point {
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
