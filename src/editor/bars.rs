//! The strips above the text: the file tabs, the find / replace bar and the
//! bar to keep or undo the chatbot's change.

use super::*;

impl Editor {
    pub(super) fn tabs(&mut self, ui: &mut egui::Ui) {
        let mut activate = None;
        let mut close = None;
        egui::ScrollArea::horizontal().id_salt("editor-tabs").show(ui, |ui| {
            ui.horizontal(|ui| {
                for (i, d) in self.docs.iter().enumerate() {
                    let name = Path::new(&d.rel).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let label = if d.dirty { format!("• {name}") } else { name };
                    let selected = self.active == Some(i);
                    ui.scope(|ui| {
                        let r = ui.selectable_label(selected, label).on_hover_text(&d.rel);
                        if r.clicked() {
                            activate = Some(i);
                        }
                        if r.middle_clicked() {
                            close = Some(i);
                        }
                        if ui.small_button("×").on_hover_text(crate::keymap::hint(ui.ctx(), "Close", crate::keymap::Command::CloseTab)).clicked() {
                            close = Some(i);
                        }
                    });
                    ui.separator();
                }
            });
        });
        if let Some(i) = activate {
            self.active = Some(i);
        }
        if let Some(i) = close {
            self.request_close(i);
        }
    }

    /// Keep or Undo the chatbot's change, while it is shown in the text.
    pub(super) fn review_bar(&mut self, ui: &mut egui::Ui) {
        let Some(r) = self.active_doc().and_then(|d| d.review.as_ref()) else { return };
        let p = crate::theme::current(ui);
        let what = match (r.added.len(), r.removed.len()) {
            (0, _) => "red marks: words taken out",
            (_, 0) => "green: added",
            _ => "green: added, red marks: taken out",
        };
        let mut end = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("Chatbot change").strong().color(p.success)).on_hover_text(what);
            if ui.small_button("Keep").on_hover_text("Keep the change and stop showing it").clicked() {
                end = Some(false);
            }
            if ui.small_button("Undo").on_hover_text("Put the passage back as it was").clicked() {
                end = Some(true);
            }
            ui.weak(egui::RichText::new(what).small());
        });
        if let Some(undo) = end {
            self.end_review(undo);
        }
    }

    pub(super) fn find_bar(&mut self, ui: &mut egui::Ui) {
        let Some(idx) = self.active else { return };
        let mut select = None;
        let mut close = false;
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut self.find.query).hint_text("Find").desired_width(180.0));
            if self.find.focus {
                r.request_focus();
                self.find.focus = false;
            }
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let shift = ui.input(|i| i.modifiers.shift);
            let doc = &self.docs[idx];
            let n = count_matches(&doc.text, &self.find.query, self.find.case_sensitive);
            ui.weak(format!("{n} found"));
            if ui.button("⏶").on_hover_text(crate::keymap::hint(ui.ctx(), "Previous", crate::keymap::Command::FindPrevious)).clicked() || (enter && shift) {
                select = find(&doc.text, &self.find.query, doc.cursor.saturating_sub(1), self.find.case_sensitive, true);
            }
            if ui.button("⏷").on_hover_text(crate::keymap::hint(ui.ctx(), "Next (Enter)", crate::keymap::Command::FindNext)).clicked() || (enter && !shift) {
                select = find(&doc.text, &self.find.query, doc.cursor, self.find.case_sensitive, false);
            }
            if enter {
                r.request_focus();
            }
            ui.toggle_value(&mut self.find.case_sensitive, "Aa").on_hover_text("Match case");
            ui.separator();
            ui.add(egui::TextEdit::singleline(&mut self.find.replacement).hint_text("Replace").desired_width(140.0));
            if ui.button("Replace").clicked() {
                let doc = &mut self.docs[idx];
                if let Some(r) = find(&doc.text, &self.find.query, doc.cursor.saturating_sub(self.find.query.len()), self.find.case_sensitive, false) {
                    doc.text.replace_range(r.clone(), &self.find.replacement);
                    doc.dirty = true;
                    doc.last_edit = Some(Instant::now());
                    let end = r.start + self.find.replacement.len();
                    select = find(&doc.text, &self.find.query, end, self.find.case_sensitive, false).or(Some(end..end));
                }
            }
            if ui.button("All").on_hover_text("Replace all").clicked() {
                let doc = &mut self.docs[idx];
                let (t, n) = replace_all(&doc.text, &self.find.query, &self.find.replacement, self.find.case_sensitive);
                if n > 0 {
                    doc.text = t;
                    doc.dirty = true;
                    doc.last_edit = Some(Instant::now());
                }
            }
            if ui.button("✖").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                close = true;
            }
        });
        if let Some(r) = select {
            self.docs[idx].select(r);
        }
        if close {
            self.find.open = false;
        }
    }

    pub fn open_find(&mut self) {
        self.find.open = true;
        self.find.focus = true;
        // Pre-fill with the current selection-free word? keep the last query.
    }

    pub fn find_next(&mut self, backwards: bool) {
        let q = self.find.query.clone();
        let cs = self.find.case_sensitive;
        if let Some(doc) = self.active_doc_mut() {
            let from = if backwards { doc.cursor.saturating_sub(1) } else { doc.cursor };
            if let Some(r) = find(&doc.text, &q, from, cs, backwards) {
                doc.select(r);
            }
        }
    }
}
