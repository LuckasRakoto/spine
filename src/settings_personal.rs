//! Settings > Personalization: theme, interface size, animations, the
//! library's delete confirmation and the sidebar tools.

use crate::config::AppConfig;
use crate::settings_view::{section_title, theme_card};
use crate::theme::{self, ThemeChoice};

pub fn personalization(ui: &mut egui::Ui, cfg: &mut AppConfig) {
    section_title(ui, "Personalization", "Make the app look the way you like.");
    ui.label(egui::RichText::new("Theme").strong());
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        for choice in ThemeChoice::ALL {
            if theme_card(ui, choice, cfg.theme == choice).clicked() {
                cfg.theme = choice;
            }
        }
    });
    ui.label(egui::RichText::new("System follows your computer's light/dark setting.").small().color(theme::current(ui).muted));
    ui.add_space(18.0);
    egui::Grid::new("personal-settings").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
        ui.label("Interface size");
        ui.horizontal(|ui| {
            for (label, z) in [("Small", 0.9_f32), ("Default", 1.0), ("Large", 1.15), ("Larger", 1.3)] {
                if ui.selectable_label((cfg.ui_zoom - z).abs() < 0.01, label).clicked() {
                    cfg.ui_zoom = z;
                }
            }
        });
        ui.end_row();
        ui.label("");
        ui.add(egui::Slider::new(&mut cfg.ui_zoom, 0.7..=2.0).fixed_decimals(2).text("custom"));
        ui.end_row();
        ui.label("Animations");
        ui.checkbox(&mut cfg.animations, "Slide panels in and out").on_hover_text(
            "The PDF, Chatbot, Files and Problems panels slide in and out, and menus fade, all in about a tenth of a second. Off: they appear and go at once.",
        );
        ui.end_row();
        ui.label("Library");
        ui.checkbox(&mut cfg.confirm_paper_delete, "Ask before deleting a paper")
            .on_hover_text(format!("Deleting a paper also moves its PDF to the {}. Off: it happens without asking.", crate::file_ops::trash_name()));
        ui.end_row();
    });
    ui.add_space(18.0);
    ui.label(egui::RichText::new("Sidebar").strong());
    ui.label(egui::RichText::new("The tools shown in the bar on the left. Write and Settings are always there; a hidden tool's shortcut still opens it.").small().color(theme::current(ui).muted));
    ui.add_space(4.0);
    for (id, name) in crate::config::SIDEBAR_TOOLS {
        let mut shown = cfg.shows_tool(id);
        if ui.checkbox(&mut shown, name).changed() {
            cfg.set_tool_shown(id, shown);
        }
    }
}
