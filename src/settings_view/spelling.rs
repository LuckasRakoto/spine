//! Settings > Project > Spelling: the languages checked, and the project's
//! own words.

use super::*;
use crate::spell::{ProjectWords, SpellCheck, WordEdit};

impl WsState {
    pub(super) fn spelling_section(&mut self, ui: &mut egui::Ui) {
        let p = theme::current(ui);
        ui.add_space(20.0);
        ui.label(egui::RichText::new("Spelling").strong());
        ui.label(egui::RichText::new("Misspelled words are underlined in .tex files. Right-click one for corrections.").color(p.muted));
        ui.add_space(6.0);
        let document = self.editor.spelling.document.label();
        ui.horizontal(|ui| {
            let label = ui.label("Language");
            let choice = &mut self.ws.settings.spelling;
            let name = |c: SpellCheck| if c == SpellCheck::Auto { format!("{} ({document})", c.label()) } else { c.label().to_string() };
            egui::ComboBox::from_id_salt("spelling")
                .selected_text(name(*choice))
                .show_ui(ui, |ui| {
                    for c in SpellCheck::ALL {
                        ui.selectable_value(choice, c, name(c));
                    }
                })
                .response
                .labelled_by(label.id)
                .on_hover_text("The document's languages are the ones it loads with babel or polyglossia, English when there are none.");
        });
        ui.add_space(12.0);
        ui.label(egui::RichText::new("Dictionary").strong());
        ui.label(egui::RichText::new("Names and terms of this project that aren't mistakes. They're saved with it, so they go into source control.").color(p.muted));
        ui.add_space(6.0);
        if let Some(e) = &self.editor.spelling.locked {
            let file = ProjectWords::path(&self.ws.root);
            ui.colored_label(p.error, format!("{} couldn't be read, so editing is off to keep it safe. Fix or delete the file, then reopen the project.\n{e}", file.display()));
            return;
        }
        let mut edit = None;
        ui.horizontal(|ui| {
            let new = &mut self.prefs.new_word;
            let field = ui.add(egui::TextEdit::singleline(new).desired_width(200.0).hint_text("New word"));
            let _ = field.clone().accessible_name("New dictionary word");
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            // Only single words are looked up.
            let ok = !new.trim().is_empty() && !new.trim().contains(char::is_whitespace);
            let add = ui.add_enabled(ok, egui::Button::new("Add word")).on_disabled_hover_text("Type one word, without spaces").clicked();
            if ok && (add || enter) {
                edit = Some(WordEdit::Add(std::mem::take(new).trim().to_string()));
            }
        });
        ui.add_space(6.0);
        let words = self.editor.spelling.words.list();
        if words.is_empty() {
            ui.weak("No words yet. Right-click an underlined word in the editor to add it.");
        }
        ui.horizontal_wrapped(|ui| {
            for w in words {
                if ui.button(format!("{w}  ×")).on_hover_text("Remove from the dictionary").accessible_name(format!("Remove {w} from the dictionary")).clicked() {
                    edit = Some(WordEdit::Remove(w.clone()));
                }
            }
        });
        if let Some(edit) = edit {
            self.edit_dictionary(&edit);
        }
    }
}
