//! Drawing each icon with strokes and shapes, so it stays sharp at any size.

use super::*;

pub(super) struct Pen<'a> {
    painter: &'a egui::Painter,
    rect: Rect,
    stroke: Stroke,
}

impl Pen<'_> {
    fn p(&self, x: f32, y: f32) -> Pos2 {
        self.rect.min + vec2(x * self.rect.width(), y * self.rect.height())
    }
    fn s(&self, v: f32) -> f32 {
        v * self.rect.width()
    }
    fn line(&self, pts: &[(f32, f32)]) {
        let pts: Vec<Pos2> = pts.iter().map(|&(x, y)| self.p(x, y)).collect();
        self.painter.add(PathShape::line(pts, self.stroke));
    }
    fn closed(&self, pts: &[(f32, f32)]) {
        let pts: Vec<Pos2> = pts.iter().map(|&(x, y)| self.p(x, y)).collect();
        self.painter.add(PathShape::closed_line(pts, self.stroke));
    }
    fn circle(&self, x: f32, y: f32, r: f32) {
        self.painter.circle_stroke(self.p(x, y), self.s(r), self.stroke);
    }
}

/// Points of a gear outline with `teeth` teeth.
pub fn gear_points(teeth: usize, outer: f32, inner: f32) -> Vec<(f32, f32)> {
    let mut pts = Vec::with_capacity(teeth * 4);
    let step = TAU / teeth as f32;
    for i in 0..teeth {
        let a = i as f32 * step;
        for (da, r) in [(-0.30, inner), (-0.17, outer), (0.17, outer), (0.30, inner)] {
            let ang = a + da * step * 1.6;
            pts.push((0.5 + r * ang.cos(), 0.5 + r * ang.sin()));
        }
    }
    pts
}

/// The closed outline `corners` with each corner rounded off, starting `cut`
/// away from it.
pub fn rounded(corners: &[(f32, f32)], cut: f32) -> Vec<(f32, f32)> {
    let n = corners.len();
    let toward = |a: (f32, f32), b: (f32, f32)| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let t = cut / (dx * dx + dy * dy).sqrt();
        (a.0 + dx * t, a.1 + dy * t)
    };
    let mut pts = Vec::with_capacity(n * 5);
    for i in 0..n {
        let c = corners[i];
        let (from, to) = (toward(c, corners[(i + n - 1) % n]), toward(c, corners[(i + 1) % n]));
        for k in 0..=4 {
            // quadratic bezier from one side to the other, via the corner
            let t = k as f32 / 4.0;
            let u = 1.0 - t;
            pts.push((u * u * from.0 + 2.0 * u * t * c.0 + t * t * to.0, u * u * from.1 + 2.0 * u * t * c.1 + t * t * to.1));
        }
    }
    pts
}

/// Outline of a crescent moon: outer circle minus a shifted inner circle.
pub fn crescent_points(samples: usize) -> Vec<(f32, f32)> {
    let (cx, cy, r_out) = (0.47_f32, 0.53_f32, 0.32_f32);
    let (ix, iy, r_in) = (0.63_f32, 0.39_f32, 0.27_f32);
    let (dx, dy) = (ix - cx, iy - cy);
    let d = (dx * dx + dy * dy).sqrt();
    let phi = dy.atan2(dx);
    let alpha = ((r_out * r_out + d * d - r_in * r_in) / (2.0 * r_out * d)).clamp(-1.0, 1.0).acos();
    let mut pts = Vec::with_capacity(samples * 2);
    // Outer arc: the long way around, away from the inner circle.
    for k in 0..=samples {
        let a = phi + alpha + (TAU - 2.0 * alpha) * k as f32 / samples as f32;
        pts.push((cx + r_out * a.cos(), cy + r_out * a.sin()));
    }
    // Inner arc back between the two intersection points, facing the outer centre.
    let p_end = pts[pts.len() - 1];
    let p_start = pts[0];
    let a_from = (p_end.1 - iy).atan2(p_end.0 - ix);
    let mut a_to = (p_start.1 - iy).atan2(p_start.0 - ix);
    let toward = phi + PI;
    // choose the direction whose midpoint faces the outer circle's centre
    let mid_cw = a_from + ((a_to - a_from).rem_euclid(TAU)) / 2.0;
    if (angle_diff(mid_cw, toward)).abs() > PI / 2.0 {
        a_to -= TAU;
    } else if a_to < a_from {
        a_to += TAU;
    }
    for k in 1..samples {
        let a = a_from + (a_to - a_from) * k as f32 / samples as f32;
        pts.push((ix + r_in * a.cos(), iy + r_in * a.sin()));
    }
    pts
}

pub(super) fn angle_diff(a: f32, b: f32) -> f32 {
    (a - b + PI).rem_euclid(TAU) - PI
}

/// Paint `icon` inside `rect` with line colour `color`.
pub fn paint(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let w = (rect.width() / 13.0).max(1.2);
    let pen = Pen { painter, rect, stroke: Stroke::new(w, color) };
    match icon {
        Icon::Write => {
            // notebook
            pen.closed(&[(0.20, 0.12), (0.68, 0.12), (0.68, 0.88), (0.20, 0.88)]);
            for y in [0.28, 0.50, 0.72] {
                pen.line(&[(0.12, y), (0.27, y)]);
            }
            pen.line(&[(0.34, 0.32), (0.56, 0.32)]);
            pen.line(&[(0.34, 0.46), (0.52, 0.46)]);
            // pen, crossing the notebook's lower right corner
            pen.closed(&[(0.84, 0.30), (0.93, 0.39), (0.62, 0.76), (0.53, 0.67)]);
            pen.line(&[(0.53, 0.67), (0.49, 0.83), (0.62, 0.76)]);
        }
        Icon::Menu => {
            for y in [0.28, 0.5, 0.72] {
                pen.line(&[(0.18, y), (0.82, y)]);
            }
        }
        Icon::Library => {
            pen.closed(&[(0.50, 0.30), (0.40, 0.23), (0.08, 0.22), (0.08, 0.76), (0.38, 0.77), (0.50, 0.84)]);
            pen.closed(&[(0.50, 0.30), (0.60, 0.23), (0.92, 0.22), (0.92, 0.76), (0.62, 0.77), (0.50, 0.84)]);
            pen.line(&[(0.50, 0.30), (0.50, 0.84)]);
            for y in [0.38, 0.50, 0.62] {
                pen.line(&[(0.17, y), (0.40, y + 0.01)]);
                pen.line(&[(0.60, y + 0.01), (0.83, y)]);
            }
        }
        Icon::Settings => {
            pen.closed(&gear_points(8, 0.42, 0.31));
            pen.circle(0.5, 0.5, 0.13);
        }
        Icon::Sun => {
            pen.circle(0.5, 0.5, 0.17);
            for i in 0..8 {
                let a = i as f32 * TAU / 8.0;
                pen.line(&[(0.5 + 0.28 * a.cos(), 0.5 + 0.28 * a.sin()), (0.5 + 0.40 * a.cos(), 0.5 + 0.40 * a.sin())]);
            }
        }
        Icon::Moon => pen.closed(&crescent_points(24)),
        Icon::Folder => {
            pen.closed(&[(0.10, 0.24), (0.38, 0.24), (0.47, 0.34), (0.90, 0.34), (0.90, 0.80), (0.10, 0.80)]);
            pen.line(&[(0.10, 0.44), (0.90, 0.44)]);
        }
        Icon::Play => {
            let pts = vec![pen.p(0.28, 0.18), pen.p(0.82, 0.50), pen.p(0.28, 0.82)];
            painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        Icon::Stop => {
            painter.rect_filled(Rect::from_min_max(pen.p(0.24, 0.24), pen.p(0.76, 0.76)), 2.0, color);
        }
        Icon::Git => {
            // main line with two commits, and a branch curving off to a third
            pen.line(&[(0.32, 0.30), (0.32, 0.70)]);
            pen.circle(0.32, 0.20, 0.10);
            pen.circle(0.32, 0.80, 0.10);
            pen.circle(0.72, 0.30, 0.10);
            let curve: Vec<(f32, f32)> = (0..=12)
                .map(|i| {
                    let t = i as f32 / 12.0;
                    // quadratic bezier from (0.72,0.40) via (0.72,0.62) to (0.32,0.66)
                    let (x0, y0, x1, y1, x2, y2) = (0.72, 0.40, 0.72, 0.64, 0.33, 0.66);
                    let u = 1.0 - t;
                    (u * u * x0 + 2.0 * u * t * x1 + t * t * x2, u * u * y0 + 2.0 * u * t * y1 + t * t * y2)
                })
                .collect();
            pen.line(&curve);
        }
        Icon::File => {
            pen.closed(&[(0.24, 0.10), (0.60, 0.10), (0.78, 0.28), (0.78, 0.90), (0.24, 0.90)]);
            pen.line(&[(0.60, 0.10), (0.60, 0.28), (0.78, 0.28)]);
        }
        Icon::Plus => {
            pen.line(&[(0.5, 0.18), (0.5, 0.82)]);
            pen.line(&[(0.18, 0.5), (0.82, 0.5)]);
        }
        Icon::Minus => pen.line(&[(0.18, 0.5), (0.82, 0.5)]),
        Icon::Close => {
            pen.line(&[(0.24, 0.24), (0.76, 0.76)]);
            pen.line(&[(0.76, 0.24), (0.24, 0.76)]);
        }
        Icon::Check => pen.line(&[(0.18, 0.52), (0.40, 0.74), (0.82, 0.28)]),
        Icon::Refresh => {
            let arc: Vec<(f32, f32)> = (0..=16)
                .map(|i| {
                    let a = -PI * 0.35 + (TAU * 0.8) * i as f32 / 16.0;
                    (0.5 + 0.32 * a.cos(), 0.5 + 0.32 * a.sin())
                })
                .collect();
            let end = arc[0];
            pen.line(&arc);
            pen.line(&[(end.0 - 0.16, end.1 - 0.04), end, (end.0 + 0.02, end.1 - 0.17)]);
        }
        Icon::Undo => {
            pen.line(&[(0.30, 0.18), (0.16, 0.34), (0.30, 0.50)]);
            let arc: Vec<(f32, f32)> = (0..=12)
                .map(|i| {
                    let a = -PI / 2.0 + PI * i as f32 / 12.0;
                    (0.56 + 0.26 * a.cos(), 0.60 + 0.26 * a.sin())
                })
                .collect();
            let mut pts = vec![(0.16, 0.34)];
            pts.extend(arc);
            pts.push((0.34, 0.86));
            pen.line(&pts);
        }
        Icon::Upload | Icon::Download => {
            pen.line(&[(0.16, 0.62), (0.16, 0.84), (0.84, 0.84), (0.84, 0.62)]);
            pen.line(&[(0.5, 0.14), (0.5, 0.64)]);
            if icon == Icon::Upload {
                pen.line(&[(0.32, 0.32), (0.5, 0.14), (0.68, 0.32)]);
            } else {
                pen.line(&[(0.32, 0.46), (0.5, 0.64), (0.68, 0.46)]);
            }
        }
        Icon::Help => {
            pen.circle(0.5, 0.5, 0.40);
            let arc: Vec<(f32, f32)> = (0..=10)
                .map(|i| {
                    let a = PI * 1.05 + PI * 1.25 * i as f32 / 10.0;
                    (0.5 + 0.14 * a.cos(), 0.40 + 0.13 * a.sin())
                })
                .collect();
            let last = arc[arc.len() - 1];
            let mut pts = arc;
            pts.push((0.5, last.1 + 0.07));
            pts.push((0.5, 0.60));
            pen.line(&pts);
            painter.circle_filled(pen.p(0.5, 0.73), pen.s(0.045), color);
        }
        Icon::Redo => {
            pen.line(&[(0.70, 0.18), (0.84, 0.34), (0.70, 0.50)]);
            let arc: Vec<(f32, f32)> = (0..=12)
                .map(|i| {
                    let a = -PI / 2.0 + PI * i as f32 / 12.0;
                    (0.44 - 0.26 * a.cos(), 0.60 + 0.26 * a.sin())
                })
                .collect();
            let mut pts = vec![(0.84, 0.34)];
            pts.extend(arc);
            pts.push((0.66, 0.86));
            pen.line(&pts);
        }
        Icon::Whiteboard => {
            pen.closed(&[(0.10, 0.14), (0.90, 0.14), (0.90, 0.66), (0.10, 0.66)]);
            pen.line(&[(0.38, 0.66), (0.26, 0.90)]);
            pen.line(&[(0.62, 0.66), (0.74, 0.90)]);
            pen.line(&[(0.50, 0.06), (0.50, 0.14)]);
            pen.line(&[(0.22, 0.50), (0.38, 0.32), (0.52, 0.44), (0.72, 0.26)]);
        }
        Icon::Quote => {
            for x in [0.20, 0.54] {
                painter.circle_filled(pen.p(x + 0.12, 0.38), pen.s(0.10), color);
                pen.line(&[(x + 0.21, 0.40), (x + 0.19, 0.56), (x + 0.06, 0.70)]);
            }
        }
        Icon::Target => {
            pen.circle(0.5, 0.5, 0.28);
            painter.circle_filled(pen.p(0.5, 0.5), pen.s(0.07), color);
            pen.line(&[(0.5, 0.06), (0.5, 0.22)]);
            pen.line(&[(0.5, 0.78), (0.5, 0.94)]);
            pen.line(&[(0.06, 0.5), (0.22, 0.5)]);
            pen.line(&[(0.78, 0.5), (0.94, 0.5)]);
        }
        Icon::Search => {
            pen.circle(0.42, 0.42, 0.26);
            pen.line(&[(0.61, 0.61), (0.86, 0.86)]);
        }
        Icon::Braces => {
            for (x0, x1, x2) in [(0.40, 0.30, 0.18), (0.60, 0.70, 0.82)] {
                pen.line(&[(x0, 0.14), (x1, 0.20), (x1, 0.42), (x2, 0.50), (x1, 0.58), (x1, 0.80), (x0, 0.86)]);
            }
        }
        Icon::Format => {
            for (x, y) in [(0.12, 0.20), (0.36, 0.40), (0.36, 0.60), (0.12, 0.80)] {
                pen.line(&[(x, y), (0.88, y)]);
            }
        }
        Icon::Wrap => {
            pen.line(&[(0.12, 0.24), (0.88, 0.24)]);
            pen.line(&[(0.12, 0.76), (0.40, 0.76)]);
            let arc: Vec<(f32, f32)> = (0..=10)
                .map(|i| {
                    let a = -PI / 2.0 + PI * i as f32 / 10.0;
                    (0.66 + 0.16 * a.cos(), 0.66 + 0.16 * a.sin())
                })
                .collect();
            let mut pts = vec![(0.12, 0.50)];
            pts.extend(arc);
            pts.push((0.56, 0.82));
            pen.line(&pts);
            pen.line(&[(0.66, 0.70), (0.54, 0.82), (0.66, 0.94)]);
        }
        Icon::Warning => {
            pen.closed(&[(0.50, 0.12), (0.92, 0.86), (0.08, 0.86)]);
            pen.line(&[(0.50, 0.38), (0.50, 0.62)]);
            painter.circle_filled(pen.p(0.5, 0.74), pen.s(0.045), color);
        }
        Icon::Preview => {
            pen.closed(&[(0.10, 0.18), (0.90, 0.18), (0.90, 0.82), (0.10, 0.82)]);
            pen.line(&[(0.56, 0.18), (0.56, 0.82)]);
            for y in [0.36, 0.50, 0.64] {
                pen.line(&[(0.66, y), (0.80, y)]);
            }
        }
        Icon::Chat => {
            pen.closed(&[(0.12, 0.18), (0.88, 0.18), (0.88, 0.68), (0.46, 0.68), (0.28, 0.86), (0.28, 0.68), (0.12, 0.68)]);
            for x in [0.32, 0.50, 0.68] {
                painter.circle_filled(pen.p(x, 0.43), pen.s(0.05), color);
            }
        }
        Icon::Grapher => {
            // axes with arrow heads
            pen.line(&[(0.14, 0.86), (0.14, 0.10)]);
            pen.line(&[(0.06, 0.20), (0.14, 0.10), (0.22, 0.20)]);
            pen.line(&[(0.14, 0.86), (0.90, 0.86)]);
            pen.line(&[(0.80, 0.78), (0.90, 0.86), (0.80, 0.94)]);
            // a wave
            let wave: Vec<(f32, f32)> = (0..=16)
                .map(|i| {
                    let t = i as f32 / 16.0;
                    (0.24 + 0.64 * t, 0.50 - 0.24 * (t * TAU).sin())
                })
                .collect();
            pen.line(&wave);
        }
        Icon::Calendar => {
            pen.closed(&[(0.12, 0.20), (0.88, 0.20), (0.88, 0.88), (0.12, 0.88)]);
            pen.line(&[(0.12, 0.40), (0.88, 0.40)]);
            pen.line(&[(0.32, 0.10), (0.32, 0.28)]);
            pen.line(&[(0.68, 0.10), (0.68, 0.28)]);
            // a day done
            pen.line(&[(0.34, 0.64), (0.46, 0.75), (0.68, 0.53)]);
        }
        Icon::Pointer => {
            // Rounded corners: a sharp tip would grow a spike at this size.
            pen.closed(&rounded(&[(0.14, 0.12), (0.90, 0.42), (0.57, 0.55), (0.44, 0.88)], 0.07));
        }
        Icon::External => {
            pen.line(&[(0.44, 0.20), (0.20, 0.20), (0.20, 0.80), (0.80, 0.80), (0.80, 0.56)]);
            pen.line(&[(0.48, 0.52), (0.82, 0.18)]);
            pen.line(&[(0.58, 0.18), (0.82, 0.18), (0.82, 0.42)]);
        }
    }
}
