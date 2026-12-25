//! The welcome screen (no project open) and the new-thesis dialog.

use super::*;

impl ThesisApp {
    pub(super) fn new_thesis_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.new_dialog else { return };
        match dialog.show(ctx) {
            crate::new_thesis::DialogResult::Open => {}
            crate::new_thesis::DialogResult::Cancel => self.new_dialog = None,
            crate::new_thesis::DialogResult::Create { root, title, author, template } => match Workspace::create(&root, &title, &author, template) {
                Ok(ws) => {
                    self.new_dialog = None;
                    self.show_workspace(ctx, ws);
                }
                Err(e) => self.toasts.error(e),
            },
            crate::new_thesis::DialogResult::Cloned(root) => {
                self.new_dialog = None;
                self.open_workspace(ctx, &root);
            }
        }
    }

    pub(super) fn welcome_ui(&mut self, ui: &mut egui::Ui) -> Option<AppAction> {
        let ctx = ui.ctx().clone();
        let p = crate::theme::current(ui);
        let mut action = None;
        // Theme toggle in the corner, so light mode is reachable before a thesis is open.
        egui::Panel::left("welcome-sidebar")
            .resizable(false)
            .exact_size(56.0)
            .frame(egui::Frame::new().fill(p.sidebar).inner_margin(egui::Margin::symmetric(8, 10)))
            .show_separator_line(false)
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    let menu = icons::sidebar_button(ui, Icon::Menu, false, "Menu", "New, open and quit");
                    egui::Popup::menu(&menu).align(egui::RectAlign::RIGHT_START).show(|ui| {
                        ui.set_min_width(220.0);
                        file_menu_section(ui, &mut self.config, None, &mut action);
                        ui.separator();
                        if ui.add(egui::Button::new("Quit").shortcut_text(shortcut_text(ui.ctx(), crate::keymap::Command::Quit))).clicked() {
                            action = Some(AppAction::Quit);
                        }
                    });
                });
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                    if self.welcome_settings && icons::sidebar_button(ui, Icon::Close, false, "Close settings", "Back to New project and Open").clicked() {
                        self.welcome_settings = false;
                    }
                    if icons::sidebar_button(ui, Icon::Settings, self.welcome_settings, "Settings", "Personalization, editor, shortcuts, AI and help").clicked() {
                        self.welcome_settings = !self.welcome_settings;
                    }
                    let dark = ui.visuals().dark_mode;
                    let (icon, title) = if dark { (Icon::Sun, "Light mode") } else { (Icon::Moon, "Dark mode") };
                    if icons::sidebar_button(ui, icon, false, title, "Switch the colour theme").clicked() {
                        self.config.theme = crate::theme::ThemeChoice::toggled(ui.ctx().theme());
                    }
                });
            });
        if self.welcome_settings {
            self.prefs.app_settings_view(ui, &mut self.config, &mut self.toasts);
            return action;
        }
        egui::CentralPanel::default().show(ui, |ui| {
            let width = 640.0_f32.min(ui.available_width() - 32.0);
            ui.add_space((ui.available_height() * 0.12).min(90.0));
            ui.vertical_centered(|ui| {
                ui.set_max_width(width);
                ui.label(egui::RichText::new("Spine").size(30.0).strong().color(p.text));
                ui.label(egui::RichText::new("Write, compile and organise your projects. Fully offline.").color(p.muted));
                ui.add_space(28.0);
            });
            let card = |ui: &mut egui::Ui, add: &mut dyn FnMut(&mut egui::Ui)| {
                egui::Frame::new()
                    .fill(p.surface)
                    .stroke(egui::Stroke::new(1.0, p.border))
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::same(18))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        add(ui)
                    });
            };
            ui.vertical_centered(|ui| {
                ui.set_max_width(width);
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    card(ui, &mut |ui| {
                        ui.label(egui::RichText::new("New project").size(16.0).strong());
                        ui.label(egui::RichText::new("Start from the full template (title page, chapters, bibliography) or from an empty project.").color(p.muted));
                        ui.add_space(6.0);
                        if icons::accent_button(ui, Icon::Plus, "New project…").clicked() {
                            action = Some(AppAction::NewThesis);
                        }
                    });
                    ui.add_space(12.0);
                    card(ui, &mut |ui| {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Open").size(16.0).strong());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button("Open folder…").clicked() {
                                    action = Some(AppAction::OpenThesis);
                                }
                            });
                        });
                        ui.add_space(4.0);
                        let mut open = None;
                        for path in self.config.recent_workspaces.clone() {
                            let exists = path.is_dir();
                            let name = recent_name(&path);
                            let parent = path.parent().map(|d| d.display().to_string()).unwrap_or_default();
                            let job = {
                                let mut job = egui::text::LayoutJob::default();
                                let body = egui::TextStyle::Body.resolve(ui.style());
                                let small = egui::TextStyle::Small.resolve(ui.style());
                                job.append(&name, 0.0, egui::TextFormat::simple(body, if exists { p.text } else { p.muted }));
                                job.append(&format!("   {parent}"), 0.0, egui::TextFormat::simple(small, p.muted));
                                job
                            };
                            recent_row(ui, &mut self.config, &path, 28.0, |ui| {
                                let button = egui::Button::new((job, egui::Atom::grow())).frame_when_inactive(false).truncate().min_size(egui::vec2(ui.available_width(), 28.0));
                                if ui.add_enabled(exists, button).on_hover_text(crate::new_thesis::pretty_path(&path)).clicked() {
                                    open = Some(path.clone());
                                }
                            });
                        }
                        if self.config.recent_workspaces.is_empty() {
                            ui.label(egui::RichText::new("No recent projects yet").color(p.muted));
                        }
                        if let Some(path) = open {
                            action = Some(AppAction::OpenRecent(path));
                        }
                    });
                    ui.add_space(12.0);
                    ui.label(egui::RichText::new(format!("Preferences are stored in {}", self.config_file.path.display())).small().color(p.muted));
                });
            });
        });
        let _ = &ctx;
        action
    }
}
