//! The wheel for how much was done in a day, and the face in it, which gets more
//! excited as the wheel goes up.

use crate::calendar::worklog::{MAX_EFFORT, effort_text};
use crate::theme;
use egui::epaint::PathShape;
use egui::{Color32, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, pos2, vec2};
use std::f32::consts::{PI, TAU};

/// The wheel's arc: from the lower left, clockwise over the top.
const START: f32 = 0.75 * PI;
const SWEEP: f32 = 1.5 * PI;

/// A day worked without saying how much.
pub const PLAIN: Color32 = Color32::from_rgb(166, 172, 184);

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t.clamp(0.0, 1.0))
}

/// Calm blue, then yellow, then orange. `t` goes from 0 to 1.
pub fn effort_color(t: f32) -> Color32 {
    let (calm, happy, wild) = (Color32::from_rgb(142, 164, 210), Color32::from_rgb(252, 205, 80), Color32::from_rgb(255, 138, 76));
    if t < 0.5 { mix(calm, happy, t * 2.0) } else { mix(happy, wild, t * 2.0 - 1.0) }
}

/// 1..=10 as 0..=1.
pub fn level(effort: u8) -> f32 {
    (effort.clamp(1, MAX_EFFORT) - 1) as f32 / (MAX_EFFORT - 1) as f32
}

/// A face as excited as `t` (0 to 1); None: a plain grey one, for a day
/// without an answer.
pub fn paint_face(painter: &Painter, c: Pos2, r: f32, t: Option<f32>) {
    let ink = Color32::from_rgb(56, 42, 36);
    let fill = t.map_or(PLAIN, effort_color);
    let t = t.unwrap_or(0.0).clamp(0.0, 1.0);
    let at = |x: f32, y: f32| c + vec2(x * r, y * r);
    let line = Stroke::new((r * 0.075).max(1.0), ink);
    painter.circle_filled(c, r, fill);
    // Too small for more than eyes and a mouth.
    let small = r < 14.0;

    // Cheeks warm up.
    let blush = ((t - 0.4) / 0.6).clamp(0.0, 1.0);
    if !small && blush > 0.0 {
        for x in [-0.6, 0.6] {
            painter.circle_filled(at(x, 0.2), r * 0.17, Color32::from_rgb(240, 90, 90).gamma_multiply(0.45 * blush));
        }
    }

    // Eyes: half closed, then open, then wide, then arches of joy.
    for x in [-0.34, 0.34] {
        let eye = at(x, -0.2);
        if t > 0.94 {
            let arch: Vec<Pos2> = (0..=10).map(|i| PI + PI * i as f32 / 10.0).map(|a| eye + vec2(a.cos() * 0.17, a.sin() * 0.2 + 0.08) * r).collect();
            painter.add(PathShape::line(arch, line));
        } else if t < 0.06 {
            painter.line_segment([eye - vec2(r * 0.13, 0.0), eye + vec2(r * 0.13, 0.0)], line);
        } else {
            let size = 0.09 + 0.07 * t;
            painter.add(Shape::ellipse_filled(eye, vec2(size * r, (size + 0.05 * t) * r), ink));
            if !small && t > 0.45 {
                painter.circle_filled(eye + vec2(0.04, -0.07) * r, r * 0.05, Color32::WHITE);
            }
            // Eyebrows go up.
            if !small {
                let y = -0.24 - 0.22 * t;
                painter.line_segment([eye + vec2(-0.12, y) * r, eye + vec2(0.12, y) * r], Stroke::new(line.width * 0.8, ink));
            }
        }
    }

    // The mouth: a flat line that bends into a smile, then opens.
    let (half, bend) = (0.2 + 0.26 * t, 0.02 + 0.3 * t);
    let open = ((t - 0.5) / 0.5).clamp(0.0, 1.0);
    let curve = |depth: f32| -> Vec<Pos2> {
        (0..=16)
            .map(|i| {
                let u = i as f32 / 8.0 - 1.0;
                at(u * half, 0.28 + depth * (1.0 - u * u) - bend * 0.3)
            })
            .collect()
    };
    if open > 0.0 {
        let lower = curve(bend + 0.28 * open);
        let mut shape = lower.clone();
        let mut upper = curve(bend * 0.35);
        upper.reverse();
        // The shape isn't convex, so it's filled as a strip of triangles.
        let mut mesh = egui::Mesh::default();
        for (&l, &u) in lower.iter().zip(upper.iter().rev()) {
            let n = mesh.vertices.len() as u32;
            mesh.colored_vertex(l, ink);
            mesh.colored_vertex(u, ink);
            if n > 0 {
                mesh.add_triangle(n - 2, n - 1, n);
                mesh.add_triangle(n - 1, n, n + 1);
            }
        }
        painter.add(Shape::mesh(mesh));
        shape.extend(upper);
        painter.add(PathShape::closed_line(shape, Stroke::new(line.width * 0.6, ink)));
        if !small {
            painter.add(Shape::ellipse_filled(at(0.0, 0.2 + bend * 0.9 + 0.13 * open), vec2(half * 0.4, 0.09 * open) * r, Color32::from_rgb(236, 98, 98)));
        }
    } else {
        painter.add(PathShape::line(curve(bend), line));
    }
}

/// The wheel. Drag around it, click on it, or use the arrow keys. Returns
/// the response, marked as changed when `effort` changed.
pub fn effort_wheel(ui: &mut egui::Ui, effort: &mut Option<u8>) -> Response {
    let p = theme::current(ui);
    let size = 190.0;
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), size - 18.0), Sense::hover());
    let c = pos2(area.center().x, area.top() + size / 2.0);
    let id = ui.scope_id().with("effort-wheel");
    let mut response = ui.interact(Rect::from_center_size(c, vec2(size, size)).intersect(area), id, Sense::click_and_drag());
    let radius = size / 2.0 - 12.0;
    let before = *effort;
    if let Some(pos) = response.interact_pointer_pos().filter(|_| response.dragged() || response.clicked()) {
        response.request_focus();
        let d = pos - c;
        // The face itself doesn't turn the wheel: near the centre a small
        // move would be a big turn.
        if d.length() > radius * 0.35 {
            let turned = (d.y.atan2(d.x) - START).rem_euclid(TAU);
            // In the gap at the bottom, the nearer end.
            let t = if turned > SWEEP + (TAU - SWEEP) / 2.0 { 0.0 } else { (turned / SWEEP).min(1.0) };
            *effort = Some(1 + (t * (MAX_EFFORT - 1) as f32).round() as u8);
        }
    }
    if response.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() }));
        let step = ui.input(|i| {
            let n = |k| i.num_presses(k) as i32;
            n(egui::Key::ArrowUp) + n(egui::Key::ArrowRight) - n(egui::Key::ArrowDown) - n(egui::Key::ArrowLeft)
        });
        if step != 0 {
            *effort = Some((effort.unwrap_or(0) as i32 + step).clamp(1, MAX_EFFORT as i32) as u8);
        }
    }
    if *effort != before {
        response.mark_changed();
    }

    // The face glides to its new look.
    let t = ui.ctx().animate_value_with_time(id.with("level"), effort.map_or(0.0, level), ui.style().animation_time * 2.0);
    let painter = ui.painter();
    let arc = |to: f32| -> Vec<Pos2> { (0..=48).map(|i| START + SWEEP * to * i as f32 / 48.0).map(|a| c + vec2(a.cos(), a.sin()) * radius).collect() };
    painter.add(PathShape::line(arc(1.0), Stroke::new(9.0, p.border)));
    for i in 0..MAX_EFFORT {
        let a = START + SWEEP * level(i + 1);
        painter.circle_filled(c + vec2(a.cos(), a.sin()) * radius, 1.6, p.muted);
    }
    if effort.is_some() {
        // The part turned so far, in the colours it went through.
        let done = arc(t);
        for (i, w) in done.windows(2).enumerate() {
            painter.line_segment([w[0], w[1]], Stroke::new(9.0, effort_color(t * i as f32 / 48.0)));
        }
        painter.circle_filled(done[0], 4.5, effort_color(0.0));
    }
    let a = START + SWEEP * t;
    let knob = c + vec2(a.cos(), a.sin()) * radius;
    let ring = if response.has_focus() || response.hovered() { p.accent } else { p.muted };
    painter.circle(knob, 9.0, p.surface, Stroke::new(2.5, ring));

    // Rays around a very productive day.
    let rays = ((t - 0.75) / 0.25).clamp(0.0, 1.0);
    let face = radius * 0.6;
    if rays > 0.0 && effort.is_some() {
        for i in 0..12 {
            let a = TAU * i as f32 / 12.0;
            let dir = vec2(a.cos(), a.sin());
            painter.line_segment([c + dir * (face + 5.0), c + dir * (face + 5.0 + 9.0 * rays)], Stroke::new(2.5, effort_color(t).gamma_multiply(rays)));
        }
    }
    paint_face(painter, c, face, effort.map(|_| t));
    let label = match *effort {
        Some(m) => format!("Work done: {} of {MAX_EFFORT}, {}", m, effort_text(m)),
        None => "Work done: not set".to_string(),
    };
    response.widget_info(|| egui::WidgetInfo::slider(true, effort.unwrap_or(0) as f64, &label));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
