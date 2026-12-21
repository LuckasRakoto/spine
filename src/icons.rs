//! Vector line icons drawn with the painter, so they stay crisp at any zoom
//! and follow the theme colours. Coordinates are in a unit square.

use crate::theme;
use egui::epaint::PathShape;
use egui::{Color32, Pos2, Rect, Response, Sense, Shape, Stroke, Vec2, pos2, vec2};
use std::f32::consts::{PI, TAU};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    /// Three lines: the app menu.
    Menu,
    /// Notebook with a pen: the writing / editor view.
    Write,
    /// Open book: the paper library.
    Library,
    Settings,
    Sun,
    Moon,
    /// Folder: switch thesis.
    Folder,
    Play,
    Stop,
    /// Branching roots: source control.
    Git,
    File,
    Plus,
    Minus,
    Refresh,
    /// Curved arrow back: discard / roll back.
    Undo,
    Check,
    /// Arrow up into a tray: push.
    Upload,
    /// Arrow down into a tray: pull.
    Download,
    /// Question mark in a circle: help and the guided tour.
    Help,
    Close,
    /// Box with an arrow: open outside the app.
    External,
    /// Easel with a sketch: whiteboards.
    Whiteboard,
    /// Mirror image of Undo.
    Redo,
    /// Two quotation marks: cite.
    Quote,
    /// Crosshair: show the cursor's place in the PDF.
    Target,
    /// Magnifying glass: find and replace.
    Search,
    /// Curly braces: snippets.
    Braces,
    /// Lines with a return arrow: wrap long lines.
    Wrap,
    /// Warning triangle: problems.
    Warning,
    /// Window with a pane on the right: the PDF preview.
    Preview,
    /// Speech bubble: the chatbot.
    Chat,
    /// Axes with a curve: the function grapher.
    Grapher,
}

struct Pen<'a> {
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

fn angle_diff(a: f32, b: f32) -> f32 {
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
        Icon::External => {
            pen.line(&[(0.44, 0.20), (0.20, 0.20), (0.20, 0.80), (0.80, 0.80), (0.80, 0.56)]);
            pen.line(&[(0.48, 0.52), (0.82, 0.18)]);
            pen.line(&[(0.58, 0.18), (0.82, 0.18), (0.82, 0.42)]);
        }
    }
}

/// An icon-only sidebar button with a tooltip (title + description).
/// `selected` draws the accent pill and side indicator.
pub fn sidebar_button(ui: &mut egui::Ui, icon: Icon, selected: bool, title: &str, description: &str) -> Response {
    let size = Vec2::splat(40.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let p = theme::current(ui);
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let hovered = response.hovered();
        if selected {
            painter.rect_filled(rect, 8.0, p.accent_soft);
            let bar = Rect::from_min_size(pos2(ui.max_rect().left(), rect.top() + 9.0), vec2(3.0, rect.height() - 18.0));
            painter.rect_filled(bar, 2.0, p.accent);
        } else if hovered {
            painter.rect_filled(rect, 8.0, ui.visuals().widgets.hovered.weak_bg_fill);
        }
        let color = if selected { p.accent } else if hovered { p.text } else { p.muted };
        paint(painter, Rect::from_center_size(rect.center(), Vec2::splat(22.0)), icon, color);
    }
    let response = response.accessible_name(title);
    let (title, description) = (title.to_string(), description.to_string());
    response.on_hover_ui(move |ui| {
        ui.strong(title);
        if !description.is_empty() {
            ui.weak(description);
        }
    })
}

/// Draw a small count badge at the top-right of a sidebar button.
pub fn badge(ui: &egui::Ui, rect: Rect, count: usize) {
    if count == 0 {
        return;
    }
    let p = theme::current(ui);
    let text = if count > 99 { "99+".to_string() } else { count.to_string() };
    let font = egui::FontId::proportional(10.0);
    let galley = ui.painter().layout_no_wrap(text, font, p.on_accent);
    let w = (galley.size().x + 8.0).max(16.0);
    let r = Rect::from_center_size(pos2(rect.right() - 7.0, rect.top() + 8.0), vec2(w, 16.0));
    ui.painter().rect_filled(r, 8.0, p.accent);
    ui.painter().galley(r.center() - galley.size() / 2.0, galley, p.on_accent);
}

/// A small frameless icon button with a tooltip.
pub fn icon_button(ui: &mut egui::Ui, icon: Icon, tooltip: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
    let p = theme::current(ui);
    if ui.is_rect_visible(rect) {
        let enabled = ui.is_enabled();
        if response.hovered() && enabled {
            ui.painter().rect_filled(rect, 5.0, ui.visuals().widgets.hovered.weak_bg_fill);
        }
        let color = if !enabled {
            p.muted.gamma_multiply(0.5)
        } else if response.hovered() {
            p.text
        } else {
            p.muted
        };
        paint(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(15.0)), icon, color);
    }
    response.accessible_name(tooltip).on_hover_text(tooltip)
}

/// Tooltip for a toolbar icon: the name, and what it does underneath.
fn name_and_hint(response: Response, name: &str, hint: &str) -> Response {
    let (name, hint) = (name.to_string(), hint.to_string());
    response.on_hover_ui(move |ui| {
        ui.strong(name);
        if !hint.is_empty() {
            ui.weak(hint);
        }
    })
}

/// An icon-only toolbar button. Hovering shows its name and `hint`.
pub fn toolbar_button(ui: &mut egui::Ui, icon: Icon, name: &str, hint: &str) -> Response {
    toolbar_icon(ui, icon, name, hint, None, 0, None)
}

/// An icon-only toolbar toggle: highlighted while `on`. `count` > 0 shows a
/// small badge (problems).
pub fn toolbar_toggle(ui: &mut egui::Ui, on: &mut bool, icon: Icon, name: &str, hint: &str, count: usize) -> Response {
    let mut r = toolbar_icon(ui, icon, name, hint, Some(*on), count, None);
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    r
}

/// An icon-only button filled with the accent colour (Compile).
pub fn toolbar_accent_button(ui: &mut egui::Ui, icon: Icon, name: &str, hint: &str) -> Response {
    let p = theme::current(ui);
    toolbar_icon(ui, icon, name, hint, None, 0, Some(p.accent))
}

fn toolbar_icon(ui: &mut egui::Ui, icon: Icon, name: &str, hint: &str, selected: Option<bool>, count: usize, fill: Option<Color32>) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    let enabled = ui.is_enabled();
    let label = if count > 0 { format!("{name} ({count})") } else { name.to_string() };
    response.widget_info(|| match selected {
        Some(on) => egui::WidgetInfo::selected(egui::Role::Button, enabled, on, &label),
        None => egui::WidgetInfo::labeled(egui::Role::Button, enabled, &label),
    });
    if ui.is_rect_visible(rect) {
        let p = theme::current(ui);
        let painter = ui.painter();
        let hovered = response.hovered() && enabled;
        let on = selected == Some(true);
        let color = if let Some(fill) = fill {
            painter.rect_filled(rect, 6.0, if hovered { fill.gamma_multiply(0.85) } else { fill });
            p.on_accent
        } else {
            if on {
                painter.rect_filled(rect, 6.0, p.accent_soft);
            } else if hovered {
                painter.rect_filled(rect, 6.0, ui.visuals().widgets.hovered.weak_bg_fill);
            }
            if on {
                p.accent
            } else if hovered {
                p.text
            } else {
                p.muted
            }
        };
        let color = if enabled { color } else { color.gamma_multiply(0.5) };
        paint(painter, Rect::from_center_size(rect.center(), Vec2::splat(16.0)), icon, color);
        if count > 0 {
            let text = if count > 99 { "99+".to_string() } else { count.to_string() };
            let galley = painter.layout_no_wrap(text, egui::FontId::proportional(9.0), p.on_accent);
            let w = (galley.size().x + 6.0).max(13.0);
            let r = Rect::from_center_size(pos2(rect.right() - 4.0, rect.top() + 4.0), vec2(w, 13.0));
            painter.rect_filled(r, 6.5, p.error);
            painter.galley(r.center() - galley.size() / 2.0, galley, p.on_accent);
        }
    }
    name_and_hint(response.accessible_name(label), name, hint)
}

/// A full-width selectable row with an icon, as in a file tree.
pub fn list_row(ui: &mut egui::Ui, icon: Icon, text: egui::RichText, selected: bool) -> Response {
    let p = theme::current(ui);
    let h = 24.0;
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    // Named for screen readers (the text is painted, not a label).
    let name = text.text().to_string();
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, ui.is_enabled(), selected, &name));
    if ui.is_rect_visible(rect) {
        if selected {
            ui.painter().rect_filled(rect, 5.0, p.accent_soft);
        } else if response.hovered() {
            ui.painter().rect_filled(rect, 5.0, ui.visuals().widgets.hovered.weak_bg_fill);
        }
        let icon_rect = Rect::from_center_size(pos2(rect.left() + 13.0, rect.center().y), Vec2::splat(14.0));
        paint(ui.painter(), icon_rect, icon, if selected { p.accent } else { p.muted });
        let color = if selected { p.accent } else { p.text };
        let galley = egui::WidgetText::from(text.color(color)).into_galley(ui, Some(egui::TextWrapMode::Truncate), rect.width() - 30.0, egui::TextStyle::Body);
        ui.painter().galley(pos2(rect.left() + 26.0, rect.center().y - galley.size().y / 2.0), galley, color);
    }
    response
}

/// A filled accent button with an icon and a label.
pub fn accent_button(ui: &mut egui::Ui, icon: Icon, label: &str) -> Response {
    let p = theme::current(ui);
    labeled_button(ui, icon, label, Some(p.accent), p.on_accent)
}

/// A regular (unfilled) button with an icon and a label.
pub fn secondary_button(ui: &mut egui::Ui, icon: Icon, label: &str) -> Response {
    let p = theme::current(ui);
    labeled_button(ui, icon, label, None, p.text)
}

fn labeled_button(ui: &mut egui::Ui, icon: Icon, label: &str, fill: Option<Color32>, fg: Color32) -> Response {
    let text = egui::RichText::new(format!("     {label}")).color(fg);
    let mut b = egui::Button::new(text).corner_radius(6.0);
    if let Some(fill) = fill {
        b = b.fill(fill);
    }
    let r = ui.add(b);
    let icon_rect = Rect::from_center_size(pos2(r.rect.left() + 16.0, r.rect.center().y), Vec2::splat(12.0));
    let fg = if ui.is_enabled() { fg } else { fg.gamma_multiply(0.5) };
    paint(ui.painter(), icon_rect, icon, fg);
    r.accessible_name(label)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gear_outline_has_four_points_per_tooth_inside_the_unit_square() {
        let pts = gear_points(8, 0.42, 0.31);
        assert_eq!(pts.len(), 32);
        assert!(pts.iter().all(|&(x, y)| (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y)));
        let radii: Vec<f32> = pts.iter().map(|&(x, y)| ((x - 0.5).powi(2) + (y - 0.5).powi(2)).sqrt()).collect();
        assert!(radii.iter().all(|r| (*r - 0.42).abs() < 1e-4 || (*r - 0.31).abs() < 1e-4));
    }

    #[test]
    fn crescent_is_a_closed_outline_outside_the_inner_circle() {
        let pts = crescent_points(24);
        assert!(pts.len() > 40);
        assert!(pts.iter().all(|&(x, y)| (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y)));
        // Every point lies on the outer circle or on the inner circle (the cut).
        for &(x, y) in &pts {
            let on_outer = (((x - 0.47).powi(2) + (y - 0.53).powi(2)).sqrt() - 0.32).abs() < 1e-3;
            let on_inner = (((x - 0.63).powi(2) + (y - 0.39).powi(2)).sqrt() - 0.27).abs() < 1e-3;
            assert!(on_outer || on_inner);
        }
        // The cut side must bulge toward the outer centre (that's what makes it a crescent):
        // inner-arc points are inside the outer circle.
        let inner_arc: Vec<_> = pts.iter().filter(|&&(x, y)| (((x - 0.63).powi(2) + (y - 0.39).powi(2)).sqrt() - 0.27).abs() < 1e-3).collect();
        assert!(inner_arc.iter().all(|&&(x, y)| ((x - 0.47).powi(2) + (y - 0.53).powi(2)).sqrt() <= 0.3201));
    }

    #[test]
    fn angle_difference_wraps() {
        assert!((angle_diff(0.1, TAU - 0.1) - 0.2).abs() < 1e-5);
        assert!((angle_diff(PI, 0.0).abs() - PI).abs() < 1e-5);
    }
}
