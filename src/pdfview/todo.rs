//! Writing a TODO from the thesis preview: the toolbar's button, and the
//! window that opens where the page is clicked. The app puts the TODO in the
//! source.

use super::*;

/// A TODO being written.
#[derive(Clone, Debug)]
pub struct TodoDraft {
    /// Where the page was clicked: (page, x, y) in PDF points.
    pub at: (usize, f32, f32),
    /// The source line it goes above (from 1), and the text of the file that
    /// line is counted in.
    pub file: PathBuf,
    pub line: usize,
    pub source: String,
    /// The file's name, as shown.
    pub rel: String,
    pub text: String,
    pub focus: bool,
}

impl PdfViewer {
    pub(super) fn todo_button(&mut self, ui: &mut egui::Ui) {
        let on = self.tool == Tool::Todo;
        // The first Esc closes the window, the next one leaves the tool.
        let leave = on && self.todo.is_none() && self.active && ui.input(|i| i.key_pressed(egui::Key::Escape));
        if Tool::Todo.button(ui, on).on_hover_text(Tool::Todo.hint()).clicked() || leave {
            self.tool = if on { Tool::Browse } else { Tool::Todo };
            self.todo = None;
        }
    }
}

/// The window of the TODO being written, beside its place on the page drawn
/// at `r`. Closes it, and returns the TODO, when it's to be added.
pub(super) fn popup(ui: &egui::Ui, todo: &mut Option<TodoDraft>, r: Rect, zoom: f32) -> Option<TodoDraft> {
    let draft = todo.as_mut()?;
    let (_, x, y) = draft.at;
    let accent = crate::theme::current(ui).accent;
    let spot = r.min + vec2(x, y) * zoom;
    ui.painter().circle(spot, 5.0, accent, Stroke::new(1.5, Color32::WHITE));

    let (mut add, mut close) = (false, false);
    // Below the line clicked, to keep it readable.
    let pos = comments::beside([x, y, x, y], r, zoom, ui.clip_rect()) + vec2(0.0, 14.0);
    egui::Area::new(egui::Id::unique("pdf-todo")).fixed_pos(pos).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_width(280.0);
            ui.horizontal(|ui| {
                ui.strong("TODO");
                ui.add(egui::Label::new(egui::RichText::new(format!("above {}:{}", draft.rel, draft.line)).weak()).truncate());
            });
            let code = draft.source.lines().nth(draft.line - 1).unwrap_or_default().trim();
            ui.add(egui::Label::new(egui::RichText::new(code).monospace().weak()).truncate());
            let te = ui.add(egui::TextEdit::singleline(&mut draft.text).hint_text("What is left to do here?").desired_width(f32::INFINITY));
            if std::mem::take(&mut draft.focus) {
                te.request_focus();
            }
            let ready = !draft.text.trim().is_empty();
            // Taken, or the editor the TODO is shown in would get it too.
            add = ready && te.lost_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
            ui.horizontal(|ui| {
                add |= ui.add_enabled(ready, egui::Button::new("Add TODO")).clicked();
                close = ui.button("Cancel").clicked();
            });
        });
    });
    close |= ui.input(|i| i.key_pressed(egui::Key::Escape));
    if add {
        return todo.take();
    }
    if close {
        *todo = None;
    }
    None
}
