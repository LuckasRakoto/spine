//! What the editor draws over its text box: indentation guides, line
//! numbers, the line a PDF jump landed on, the chatbot's proposed change,
//! a snippet's stops and vim's block cursor.

use egui::text::CCursor;
use egui::text_edit::TextEditOutput;

use std::time::Instant;

use super::{Review, byte_to_char, indent_levels, line_start_byte};

/// Where character `b` (a byte offset) of `text` is drawn on screen.
fn pos_of(out: &TextEditOutput, text: &str, b: usize) -> egui::Rect {
    out.galley.pos_from_cursor(CCursor::new(byte_to_char(text, b.min(text.len())))).translate(out.galley_pos.to_vec2())
}

/// Indentation guides: a line at each level, on the first row of each line
/// (a wrapped row starts at the left edge, over text).
pub(super) fn indent_guides(ui: &egui::Ui, out: &TextEditOutput, text: &str, fallback: usize, font_size: f32) {
    let (levels, unit) = indent_levels(text, fallback);
    let painter = ui.painter();
    let clip = ui.clip_rect();
    let space = ui.fonts_mut(|f| f.glyph_width(&egui::FontId::monospace(font_size), ' '));
    let p = crate::theme::current(ui);
    let stroke = egui::Stroke::new(1.0, p.border.lerp_to_gamma(p.muted, 0.35));
    let mut line = 0usize;
    let mut new_line = true;
    for row in &out.galley.rows {
        let y = out.galley_pos.y + row.pos.y;
        let h = row.row.height();
        if new_line && y + h >= clip.min.y && y <= clip.max.y {
            let cols = levels.get(line).copied().unwrap_or(0);
            for c in (0..cols).step_by(unit) {
                let x = (out.galley_pos.x + row.pos.x + c as f32 * space).round() + 0.5;
                painter.vline(x, y..=y + h, stroke);
            }
        }
        new_line = row.ends_with_newline;
        if row.ends_with_newline {
            line += 1;
        }
    }
}

/// Line numbers in the gutter, on the first row of each line.
pub(super) fn line_numbers(ui: &egui::Ui, out: &TextEditOutput, font_size: f32) {
    let painter = ui.painter();
    let clip = ui.clip_rect();
    let color = ui.visuals().weak_text_color();
    let font = egui::FontId::monospace(font_size * 0.85);
    let mut line = 1usize;
    let mut new_line = true;
    for row in &out.galley.rows {
        let y = out.galley_pos.y + row.pos.y;
        let h = row.row.height();
        if new_line && y + h >= clip.min.y && y <= clip.max.y {
            painter.text(egui::pos2(out.galley_pos.x - 8.0, y + h / 2.0), egui::Align2::RIGHT_CENTER, line.to_string(), font.clone(), color);
        }
        new_line = row.ends_with_newline;
        if row.ends_with_newline {
            line += 1;
        }
    }
}

/// The line a jump from the PDF landed on, fading out.
pub(super) fn jump_flash(ui: &egui::Ui, out: &TextEditOutput, text: &str, flash: &mut Option<(usize, Instant)>) {
    const FLASH_SECS: f32 = 1.5;
    let Some((line, t0)) = *flash else { return };
    let age = t0.elapsed().as_secs_f32();
    if age > FLASH_SECS {
        *flash = None;
        return;
    }
    let start = line_start_byte(text, line);
    let end = text[start..].find('\n').map_or(text.len(), |n| start + n);
    let (a, b) = (pos_of(out, text, start), pos_of(out, text, end));
    let clip = ui.clip_rect();
    let rect = egui::Rect::from_min_max(egui::pos2(clip.min.x, a.min.y), egui::pos2(clip.max.x, b.max.y));
    let fade = 1.0 - age / FLASH_SECS;
    ui.painter().rect_filled(rect, 0.0, ui.visuals().selection.bg_fill.gamma_multiply(0.6 * fade));
    ui.ctx().request_repaint();
}

/// The chatbot's change: added words in green, a red mark where words went.
pub(super) fn review_marks(ui: &egui::Ui, out: &TextEditOutput, text: &str, review: Option<&Review>) {
    let Some(r) = review else { return };
    if r.range.end > text.len() {
        return;
    }
    let p = crate::theme::current(ui);
    let pos = |b: usize| pos_of(out, text, b);
    let left = out.galley_pos.x;
    let right = out.galley_pos.x + out.galley.rect.width();
    let painter = ui.painter();
    for a in &r.added {
        let (s, e) = (pos(a.start), pos(a.end));
        if (s.min.y - e.min.y).abs() < 1.0 {
            painter.rect_filled(egui::Rect::from_min_max(s.min, egui::pos2(e.max.x.max(s.min.x + 2.0), e.max.y)), 2.0, p.success.gamma_multiply(0.25));
        } else {
            painter.rect_filled(egui::Rect::from_min_max(s.min, egui::pos2(right, s.max.y)), 0.0, p.success.gamma_multiply(0.25));
            if e.min.y > s.max.y + 0.5 {
                painter.rect_filled(egui::Rect::from_min_max(egui::pos2(left, s.max.y), egui::pos2(right, e.min.y)), 0.0, p.success.gamma_multiply(0.25));
            }
            painter.rect_filled(egui::Rect::from_min_max(egui::pos2(left, e.min.y), e.max), 0.0, p.success.gamma_multiply(0.25));
        }
    }
    for (at, gone) in &r.removed {
        let c = pos(*at);
        let mark = egui::Rect::from_min_max(egui::pos2(c.min.x - 1.0, c.min.y), egui::pos2(c.min.x + 1.5, c.max.y));
        painter.rect_filled(mark, 0.0, p.error);
        let hover = ui.interact(mark.expand2(egui::vec2(3.0, 0.0)), ui.scope_id().with(("review-removed", at)), egui::Sense::hover());
        hover.on_hover_text(format!("Taken out: {gone}"));
    }
}

/// Outline the stops of a snippet being filled in.
pub(super) fn snippet_stops(ui: &egui::Ui, out: &TextEditOutput, text: &str, snippet: Option<&crate::snippets::Session>) {
    let Some(sn) = snippet else { return };
    let stroke = egui::Stroke::new(1.0, ui.visuals().selection.stroke.color.gamma_multiply(0.7));
    for (i, r) in sn.stops.iter().enumerate() {
        if i == sn.stops.len() - 1 && r.is_empty() {
            continue; // $0 isn't drawn
        }
        let (a, b) = (pos_of(out, text, r.start), pos_of(out, text, r.end));
        if (a.min.y - b.min.y).abs() < 1.0 {
            let rect = egui::Rect::from_min_max(a.min, egui::pos2(b.max.x.max(a.min.x + 2.0), b.max.y)).expand2(egui::vec2(1.0, 0.0));
            ui.painter().rect_stroke(rect, 2.0, stroke, egui::StrokeKind::Outside);
        }
    }
}

/// Vim normal / visual mode: a block cursor on the character.
pub(super) fn block_cursor(ui: &egui::Ui, out: &TextEditOutput, text: &str, cursor: usize, font_size: f32, caret_color: egui::Color32) {
    let r = pos_of(out, text, cursor);
    let w = font_size * 0.6;
    let block = egui::Rect::from_min_size(r.min, egui::vec2(w, r.height().max(font_size)));
    ui.painter().rect_filled(block, 1.0, caret_color.gamma_multiply(0.55));
}

/// The wavy line under a misspelled word drawn in `word`.
pub(super) fn wavy_line(ui: &egui::Ui, word: egui::Rect, color: egui::Color32) {
    const STEP: f32 = 2.0;
    let y = word.max.y - 1.5;
    let steps = (word.width() / STEP).ceil().max(1.0) as usize;
    let points = (0..=steps)
        .map(|i| egui::pos2((word.min.x + i as f32 * STEP).min(word.max.x), if i % 2 == 0 { y + 1.0 } else { y - 1.0 }))
        .collect();
    ui.painter().add(egui::Shape::line(points, egui::Stroke::new(1.2, color)));
}
