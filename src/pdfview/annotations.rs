//! Drawing and editing the paper annotations shown on the PDF pages.

use crate::library::{AnnotationKind, Paper, ANNOTATION_COLORS, STICKY_SIZE};
use egui::{Color32, Pos2, Rect, Sense, Stroke, vec2};

pub(super) fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

pub(super) fn highlight_fill(c: [u8; 3]) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], 90)
}

pub(super) fn draw_annotations(painter: &egui::Painter, paper: &Paper, page: usize, r: Rect, zoom: f32, editing: Option<u64>) {
    for a in paper.annotations.iter().filter(|a| a.page == page) {
        let selected = editing == Some(a.id);
        match &a.kind {
            AnnotationKind::Highlight { rect } => {
                let rr = Rect::from_min_max(r.min + vec2(rect[0], rect[1]) * zoom, r.min + vec2(rect[2], rect[3]) * zoom);
                painter.rect_filled(rr, 1.0, highlight_fill(a.color));
                if selected {
                    painter.rect_stroke(rr, 1.0, Stroke::new(1.5, rgb(a.color)), egui::StrokeKind::Outside);
                }
                if !a.text.is_empty() {
                    // little speech-bubble marker for commented highlights
                    painter.circle_filled(rr.right_top(), 4.0, rgb(a.color));
                }
            }
            AnnotationKind::Ink { points, width } => {
                let pts: Vec<Pos2> = points.iter().map(|p| r.min + vec2(p[0], p[1]) * zoom).collect();
                let w = if selected { width * zoom + 2.0 } else { width * zoom };
                painter.add(egui::Shape::line(pts, Stroke::new(w, rgb(a.color))));
            }
            AnnotationKind::Sticky { pos } => {
                let s = STICKY_SIZE * zoom;
                let rr = Rect::from_min_size(r.min + vec2(pos[0], pos[1]) * zoom, vec2(s, s));
                painter.rect_filled(rr.translate(vec2(1.5, 1.5)), 2.0, Color32::from_black_alpha(60));
                painter.rect_filled(rr, 2.0, rgb(a.color));
                // folded corner
                let fold = s * 0.3;
                painter.add(egui::Shape::convex_polygon(
                    vec![rr.right_bottom() - vec2(fold, 0.0), rr.right_bottom() - vec2(0.0, fold), rr.right_bottom()],
                    Color32::from_black_alpha(50),
                    Stroke::NONE,
                ));
                for k in 1..=3 {
                    let y = rr.min.y + s * (k as f32) / 4.5;
                    painter.line_segment([Pos2::new(rr.min.x + s * 0.18, y), Pos2::new(rr.max.x - s * 0.18, y)], Stroke::new(1.0, Color32::from_black_alpha(90)));
                }
                if selected {
                    painter.rect_stroke(rr, 2.0, Stroke::new(2.0, Color32::BLACK), egui::StrokeKind::Outside);
                }
            }
        }
    }
}

/// Floating editor for one annotation. Returns (close requested, changed).
pub(super) fn annotation_editor(ctx: &egui::Context, id: egui::Id, pos: Pos2, paper: &mut Paper, ann_id: u64, focus: &mut bool) -> (bool, bool) {
    let mut close = false;
    let mut changed = false;
    let mut delete = false;
    egui::Area::new(id).fixed_pos(pos).order(egui::Order::Foreground).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_width(280.0);
            let Some(a) = paper.annotation_mut(ann_id) else { return };
            ui.horizontal(|ui| {
                ui.strong(a.kind_label());
                ui.weak(format!("p. {}", a.page + 1));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("✖").on_hover_text("Close (Esc)").clicked() {
                        close = true;
                    }
                });
            });
            let hint = if matches!(a.kind, AnnotationKind::Sticky { .. }) { "Write your note…" } else { "Add a comment…" };
            let te = ui.add(egui::TextEdit::multiline(&mut a.text).hint_text(hint).desired_rows(4).desired_width(f32::INFINITY));
            if *focus {
                te.request_focus();
                *focus = false;
            }
            changed |= te.changed();
            ui.horizontal(|ui| {
                for (name, c) in ANNOTATION_COLORS {
                    let (rect, r) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::click());
                    ui.painter().circle_filled(rect.center(), 6.0, rgb(c));
                    if a.color == c {
                        ui.painter().circle_stroke(rect.center(), 7.5, Stroke::new(1.5, ui.visuals().strong_text_color()));
                    }
                    if r.on_hover_text(name).clicked() {
                        a.color = c;
                        changed = true;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("🗑 Delete").clicked() {
                        delete = true;
                    }
                });
            });
        });
    });
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        close = true;
    }
    if delete {
        paper.remove_annotation(ann_id);
        changed = true;
        close = true;
    } else if changed {
        paper.touch();
    }
    (close, changed)
}
