//! Annotations on a paper's PDF: highlights, ink and sticky notes, and how
//! they are hit by the pointer.

use super::*;

/// Annotation colours offered by the reader (RGB).
pub const ANNOTATION_COLORS: [(&str, [u8; 3]); 5] = [
    ("Yellow", [255, 221, 0]),

    ("Green", [80, 220, 100]),

    ("Pink", [255, 105, 180]),

    ("Blue", [80, 160, 255]),

    ("Orange", [255, 150, 40]),

];

/// What an annotation looks like. All coordinates are PDF points measured
/// from the top-left corner of the page, so they are independent of zoom.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AnnotationKind {
    /// Translucent marker rectangle: `[x0, y0, x1, y1]`. For highlighted
    /// text, `lines` has a box for each line and `rect` goes around them all
    /// (which is what versions of Spine without `lines` show).
    Highlight {
        rect: [f32; 4],
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        lines: Vec<[f32; 4]>,
    },
    /// Freehand pen stroke.
    Ink { points: Vec<[f32; 2]>, width: f32 },
    /// Post-it note anchored at a point.
    Sticky { pos: [f32; 2] },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Annotation {
    pub id: u64,
    /// 0-based page index.
    pub page: usize,
    pub color: [u8; 3],
    pub kind: AnnotationKind,
    /// Text of a post-it, or a comment attached to a highlight / stroke.
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub created: u64,
}

impl Annotation {
    pub fn kind_label(&self) -> &'static str {
        match self.kind {
            AnnotationKind::Highlight { .. } => "Highlight",
            AnnotationKind::Ink { .. } => "Drawing",
            AnnotationKind::Sticky { .. } => "Note",
        }
    }

    /// Bounding box in page points `[x0, y0, x1, y1]`.
    pub fn bounds(&self) -> [f32; 4] {
        match &self.kind {
            AnnotationKind::Highlight { rect, .. } => normalize_rect(*rect),
            AnnotationKind::Ink { points, width } => {
                let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
                for p in points {
                    b[0] = b[0].min(p[0]);
                    b[1] = b[1].min(p[1]);
                    b[2] = b[2].max(p[0]);
                    b[3] = b[3].max(p[1]);
                }
                if points.is_empty() {
                    return [0.0; 4];
                }
                let w = width / 2.0;
                [b[0] - w, b[1] - w, b[2] + w, b[3] + w]
            }
            AnnotationKind::Sticky { pos } => [pos[0], pos[1], pos[0] + STICKY_SIZE, pos[1] + STICKY_SIZE],
        }
    }

    /// Whether a point (page coordinates) hits this annotation, with a tolerance.
    pub fn hit(&self, x: f32, y: f32, tolerance: f32) -> bool {
        match &self.kind {
            AnnotationKind::Ink { points, width } => {
                let t = tolerance + width / 2.0;
                points.windows(2).any(|w| dist_to_segment([x, y], w[0], w[1]) <= t)
                    || points.first().is_some_and(|p| ((p[0] - x).powi(2) + (p[1] - y).powi(2)).sqrt() <= t)
            }
            AnnotationKind::Highlight { lines, .. } if !lines.is_empty() => lines.iter().any(|b| in_box(b, x, y, tolerance)),
            _ => in_box(&self.bounds(), x, y, tolerance),
        }
    }
}

/// Side length of a post-it icon, in page points.
pub const STICKY_SIZE: f32 = 18.0;

fn in_box(b: &[f32; 4], x: f32, y: f32, tolerance: f32) -> bool {
    x >= b[0] - tolerance && x <= b[2] + tolerance && y >= b[1] - tolerance && y <= b[3] + tolerance
}

pub fn normalize_rect(r: [f32; 4]) -> [f32; 4] {
    [r[0].min(r[2]), r[1].min(r[3]), r[0].max(r[2]), r[1].max(r[3])]
}

pub(super) fn dist_to_segment(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 { 0.0 } else { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0) };
    let (cx, cy) = (a[0] + t * dx, a[1] + t * dy);
    ((p[0] - cx).powi(2) + (p[1] - cy).powi(2)).sqrt()
}
