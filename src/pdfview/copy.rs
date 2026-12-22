//! The mouse tool: selecting the text of the pages and copying it, and
//! deleting the clicked annotation with the Delete key.

use super::find::{PageText, PdfFind};
use super::select::{self, caret_at};
use super::{PdfViewer, TEXT_TOLERANCE, Tool, on_screen};
use crate::library::Paper;
use egui::{Color32, Key, PointerButton, Pos2, Rect, Response, Ui, vec2};

/// The colour over selected text. Pages are white in every theme.
const SELECTED: Color32 = Color32::from_rgba_unmultiplied_const(50, 120, 255, 80);

/// A place between two characters: the page, then the character after it.
type Caret = (usize, usize);

/// The selected text: from one caret to the other, in either order.
#[derive(Default)]
pub(super) struct TextSelection {
    range: Option<(Caret, Caret)>,
    dragging: bool,
}

impl TextSelection {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn dragging(&self) -> bool {
        self.dragging
    }

    /// The selected part of a page with `len` characters.
    fn on_page(&self, page: usize, len: usize) -> Option<(usize, usize)> {
        let (a, b) = self.range?;
        let (from, to) = (a.min(b), a.max(b));
        let start = if page == from.0 { from.1 } else { 0 };
        let end = if page == to.0 { to.1 } else { len };
        ((from.0..=to.0).contains(&page) && start < end && end <= len).then_some((start, end))
    }

    /// The selected text, with the lines as they are on the pages.
    pub fn text(&self, find: &PdfFind) -> String {
        let Some((a, b)) = self.range else { return String::new() };
        let parts = (a.0.min(b.0)..=a.0.max(b.0)).filter_map(|page| {
            let t = find.page_text(page)?;
            let (from, to) = self.on_page(page, t.chars.len())?;
            Some(select::text_between(t, from, to))
        });
        parts.filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n")
    }

    /// Takes the mouse. `pages` are the visible pages, where they are
    /// drawn, and `on_link` is whether a click here belongs to a link.
    pub fn interact(&mut self, ui: &mut Ui, response: &Response, find: &PdfFind, pages: &[(usize, Rect)], zoom: f32, on_link: bool) {
        // The page at the height of `p` (or the nearest), and `p` on it.
        let on_page = |p: Pos2| {
            let off = |r: Rect| (p.y - p.y.clamp(r.min.y, r.max.y)).abs();
            let &(page, r) = pages.iter().min_by(|a, b| off(a.1).total_cmp(&off(b.1)))?;
            Some((page, ((p - r.min) / zoom).to_pos2()))
        };
        let caret = |p: Pos2| {
            let (page, at) = on_page(p)?;
            Some((page, caret_at(find.page_text(page)?, at)?))
        };
        let pointer = response.interact_pointer_pos();

        let started = response.drag_started_by(PointerButton::Primary);
        if started || response.clicked() {
            // ⌘C is for the pages now, not for a note being written.
            ui.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
            self.clear();
        }
        if started && let Some(at) = ui.input(|i| i.pointer.press_origin()).or(pointer).and_then(caret) {
            self.range = Some((at, at));
            self.dragging = true;
        }
        if self.dragging && let Some(p) = pointer {
            if let (Some((_, head)), Some(at)) = (&mut self.range, caret(p)) {
                *head = at;
            }
            // Past the top or bottom edge, the document scrolls along.
            let view = ui.clip_rect();
            let past = p.y - p.y.clamp(view.min.y, view.max.y);
            if past != 0.0 {
                ui.scroll_with_delta_animation(vec2(0.0, -past.clamp(-40.0, 40.0) * 0.5), egui::style::ScrollAnimation::none());
                ui.ctx().request_repaint();
            }
        }
        if response.drag_stopped() {
            self.dragging = false;
        }

        // A double-click selects the word, a triple-click the line.
        if (response.double_clicked() || response.triple_clicked())
            && !on_link
            && let Some((page, at)) = pointer.and_then(on_page)
            && let Some(t) = find.page_text(page).filter(|t| select::over_text(t, at, TEXT_TOLERANCE))
        {
            let around = if response.triple_clicked() { select::line_at(t, at) } else { select::word_at(t, at) };
            self.range = around.map(|r| ((page, r.start), (page, r.end)));
        }

        response.context_menu(|ui| {
            let any = !self.text(find).is_empty();
            if ui.add_enabled(any, egui::Button::new("Copy")).clicked() {
                self.copy(ui.ctx(), find);
                ui.close();
            }
        });
    }

    /// Copies the selection on ⌘C, unless a text box has the keyboard.
    pub fn copy_key(&self, ctx: &egui::Context, find: &PdfFind) {
        if !ctx.egui_wants_keyboard_input() && ctx.input(|i| i.events.contains(&egui::Event::Copy)) {
            self.copy(ctx, find);
        }
    }

    fn copy(&self, ctx: &egui::Context, find: &PdfFind) {
        let text = self.text(find);
        if !text.is_empty() {
            ctx.copy_text(text);
        }
    }

    /// Draws the selection on one page, drawn at `r` with `zoom`.
    pub fn paint(&self, painter: &egui::Painter, text: Option<&PageText>, page: usize, r: Rect, zoom: f32) {
        if let Some(t) = text
            && let Some((from, to)) = self.on_page(page, t.chars.len())
        {
            for b in select::selection(t, from, to) {
                painter.rect_filled(on_screen(&b, r, zoom), 1.0, SELECTED);
            }
        }
    }
}

impl PdfViewer {
    /// Delete (or Backspace, the Mac's delete key) removes the annotation
    /// clicked with the mouse tool, unless a text box has the keyboard, like
    /// its comment. Returns whether it did. Other tools drop the selection.
    pub(super) fn mouse_tool_keys(&mut self, ctx: &egui::Context, paper: Option<&mut Paper>) -> bool {
        if self.tool != Tool::Select {
            self.selected.clear();
            return false;
        }
        let (Some(paper), Some(id)) = (paper, self.editing) else { return false };
        let pressed = ctx.input(|i| i.modifiers.is_none() && (i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace)));
        if !pressed || !self.active || ctx.egui_wants_keyboard_input() {
            return false;
        }
        paper.remove_annotation(id);
        self.editing = None;
        true
    }
}
