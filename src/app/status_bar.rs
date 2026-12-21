//! The slim status line at the bottom of the window.

use super::{Anchor, View, WsState};

impl WsState {
    /// Slim status line at the bottom of the window.
    pub(super) fn status_bar(&mut self, ui: &mut egui::Ui) {
        let p = crate::theme::current(ui);
        let frame = egui::Frame::new().fill(p.sidebar).inner_margin(egui::Margin::symmetric(12, 3));
        let bar = egui::Panel::bottom("status-bar").resizable(false).exact_size(24.0).frame(frame).show_separator_line(false).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                let small = |t: String| egui::RichText::new(t).small().color(p.muted);
                ui.label(small(self.ws.name()));
                if self.job.is_some() {
                    ui.spinner();
                    let secs = self.job.as_ref().map(|j| j.started.elapsed().as_secs()).unwrap_or(0);
                    ui.label(small(format!("Compiling… {secs}s")));
                } else if let Some(o) = &self.last_outcome {
                    let color = if o.success { p.success } else { p.warning };
                    ui.label(egui::RichText::new(&o.summary).small().color(color));
                }
                if self.view == View::Write
                    && let Some(vim) = &self.editor.vim
                {
                    vim_status(ui, vim, &p);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(small(format!("{} words", self.scan.words)));
                    ui.label(small(format!("{} cited", self.scan.citations.len())));
                    if self.view == View::Write
                        && let Some(doc) = self.editor.active_doc()
                    {
                        ui.label(small(format!("Ln {}", doc.cursor_line())));
                    }
                });
            });
        });
        self.anchor(Anchor::StatusBar, bar.response.rect);
    }
}

/// Vim's mode and the keys typed so far, or the `:` / `/` command line
/// being typed, as vim shows them at the bottom of its window.
fn vim_status(ui: &mut egui::Ui, vim: &crate::vim::Vim, p: &crate::theme::Palette) {
    ui.add(egui::Separator::default().vertical().spacing(12.0));
    if let Some(cmd) = &vim.command {
        // The command line: what's typed plus a caret, in the text colour.
        let r = ui.label(egui::RichText::new(cmd).monospace().color(p.text));
        // A caret after it, like vim's cursor on its command line.
        let caret = egui::Rect::from_min_size(egui::pos2(r.rect.right() + 1.0, r.rect.top()), egui::vec2(1.5, r.rect.height()));
        ui.painter().rect_filled(caret, 0.0, p.text);
        r.on_hover_text("Enter runs it, Esc cancels");
        return;
    }
    let insert = vim.mode == crate::vim::Mode::Insert;
    let mode = format!("-- {} --", vim.mode_name());
    ui.label(egui::RichText::new(mode).small().monospace().color(if insert { p.success } else { p.accent }));
    let pending = vim.pending();
    if !pending.is_empty() {
        ui.label(egui::RichText::new(pending).monospace().color(p.text));
    }
}
