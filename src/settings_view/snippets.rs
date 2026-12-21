//! Settings > Snippets: the project's snippets, added, edited and removed.

use super::*;

impl WsState {
    /// Settings > Snippets: the thesis's snippets, saved as they're edited.
    pub(super) fn snippets_section(&mut self, ui: &mut egui::Ui) {
        use crate::snippets::{self, Snippet};
        let p = theme::current(ui);
        section_title(
            ui,
            "Snippets",
            "Reusable pieces of LaTeX for this project. They're saved in the project folder, so they go into source control with it.",
        );
        ui.label(
            egui::RichText::new(
                "Type a trigger in the editor and press Tab or Enter (Shift+Enter for a plain new line), or use Snippets in the editor toolbar. In the body, $1, $2 … are places to fill in (Tab moves to the next one), ${1:text} fills in a default, and $0 is where the cursor ends. A $ not followed by a number is ordinary text, so $x$ works as math.",
            )
            .small()
            .color(p.muted),
        );
        ui.add_space(4.0);
        ui.label(egui::RichText::new(format!("Stored in {}", snippets::path(&self.ws.root).strip_prefix(&self.ws.root).unwrap_or(&snippets::path(&self.ws.root)).display())).small().monospace().color(p.muted));
        ui.add_space(10.0);
        if let Some(e) = &self.snippets_locked {
            ui.colored_label(p.error, format!("The snippets file couldn't be read, so editing is off to keep it safe. Fix or delete the file, then reopen the project.\n{e}"));
            return;
        }
        let before = self.editor.snippets.clone();
        ui.horizontal(|ui| {
            if crate::icons::accent_button(ui, crate::icons::Icon::Plus, "New snippet").clicked() {
                self.editor.snippets.insert(0, Snippet { trigger: String::new(), description: String::new(), body: String::new() });
            }
            let missing: Vec<Snippet> = snippets::examples().into_iter().filter(|e| !self.editor.snippets.iter().any(|s| s.trigger == e.trigger)).collect();
            if ui
                .add_enabled(!missing.is_empty(), egui::Button::new("Add examples"))
                .on_hover_text("Figure, table, equation, lists, section, TODO")
                .clicked()
            {
                self.editor.snippets.extend(missing);
            }
        });
        ui.add_space(8.0);
        let problems = snippets::problems(&self.editor.snippets);
        let mut delete = None;
        let n = self.editor.snippets.len();
        for (i, sn) in self.editor.snippets.iter_mut().enumerate() {
            egui::Frame::new().fill(p.surface).stroke(egui::Stroke::new(1.0, p.border)).corner_radius(6.0).inner_margin(10).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label("Trigger");
                    ui.add(egui::TextEdit::singleline(&mut sn.trigger).font(egui::TextStyle::Monospace).desired_width(110.0).hint_text("fig"))
                        .accessible_name(format!("Snippet {} trigger", i + 1));
                    ui.label("Description");
                    ui.add(egui::TextEdit::singleline(&mut sn.description).desired_width(260.0).hint_text("What it inserts"))
                        .accessible_name(format!("Snippet {} description", i + 1));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Delete").accessible_name(format!("Delete snippet {}", i + 1)).clicked() {
                            delete = Some(i);
                        }
                    });
                });
                ui.add(
                    egui::TextEdit::multiline(&mut sn.body)
                        .font(egui::TextStyle::Monospace)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        .hint_text("\\begin{figure}\n  $1\n\\end{figure}"),
                )
                .accessible_name(format!("Snippet {} body", i + 1));
                for (_, msg) in problems.iter().filter(|(j, _)| *j == i) {
                    ui.colored_label(p.error, msg);
                }
            });
            ui.add_space(6.0);
        }
        if let Some(i) = delete {
            let gone = self.editor.snippets.remove(i);
            let name = if gone.trigger.is_empty() { "the snippet".to_string() } else { format!("“{}”", gone.trigger) };
            self.toasts.info(format!("Deleted {name}. Source control keeps earlier versions of the snippets file."));
        }
        if n == 0 {
            ui.weak("No snippets yet. Add one, or start from the examples.");
        }
        if self.editor.snippets != before
            && let Err(e) = snippets::save(&self.ws.root, &self.editor.snippets)
        {
            self.toasts.error(format!("Could not save the snippets: {e}"));
        }
    }
}
