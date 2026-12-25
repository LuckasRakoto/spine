//! The side panel: the project's files and outline, and the app menu.

use super::*;
use crate::tools::Tool;

/// New / Open / Open recent: shared by the welcome screen and the thesis menu.
pub(super) fn file_menu_section(ui: &mut egui::Ui, cfg: &mut AppConfig, current: Option<&Path>, action: &mut Option<AppAction>) {
    let ctx = ui.ctx().clone();
    if ui.add(egui::Button::new("New project…").shortcut_text(shortcut_text(&ctx, crate::keymap::Command::NewThesis))).clicked() {
        *action = Some(AppAction::NewThesis);
    }
    if ui.add(egui::Button::new("Open project…").shortcut_text(shortcut_text(&ctx, crate::keymap::Command::OpenThesis))).clicked() {
        *action = Some(AppAction::OpenThesis);
    }
    let others: Vec<PathBuf> = cfg.recent_workspaces.iter().filter(|p| Some(p.as_path()) != current).cloned().collect();
    ui.add_enabled_ui(!others.is_empty(), |ui| {
        // Stays open while projects are removed; opening one closes it.
        let stay = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        egui::containers::menu::SubMenuButton::new("Open recent").config(stay).ui(ui, |ui| {
            ui.set_width(260.0);
            for p in &others {
                let name = recent_name(p);
                recent_row(ui, cfg, p, 26.0, |ui| {
                    let button = egui::Button::new((name, egui::Atom::grow())).truncate().min_size(egui::vec2(ui.available_width(), 26.0));
                    if ui.add_enabled(p.is_dir(), button).on_hover_text(crate::new_thesis::pretty_path(p)).clicked() {
                        *action = Some(AppAction::OpenRecent(p.clone()));
                        ui.close();
                    }
                });
            }
        });
    });
}

/// A project's name in the recent lists: its folder's.
pub(super) fn recent_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| path.display().to_string())
}

/// A row of a recent list, `height` tall: `open` draws the project's button
/// in the width left by the small × at the end, which takes the project off
/// the list (also when its folder is gone).
pub(super) fn recent_row(ui: &mut egui::Ui, cfg: &mut AppConfig, path: &Path, height: f32, open: impl FnOnce(&mut egui::Ui)) {
    let size = egui::vec2(ui.available_width(), height);
    ui.allocate_ui_with_layout(size, egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let tip = format!("Remove {} from the recent projects (its files are kept)", recent_name(path));
        if icons::icon_button(ui, Icon::Close, &tip).clicked() {
            cfg.forget_recent(path);
        }
        open(ui);
    });
}

impl WsState {
    /// The single navigation bar on the left: views at the top, theme,
    /// settings and "switch thesis" at the bottom. Every icon has a tooltip.
    pub(super) fn sidebar(&mut self, ui: &mut egui::Ui, cfg: &mut AppConfig, action: &mut Option<AppAction>) {
        let p = crate::theme::current(ui);
        let frame = egui::Frame::new().fill(p.sidebar).inner_margin(egui::Margin::symmetric(8, 10));
        egui::Panel::left("sidebar").resizable(false).exact_size(56.0).frame(frame).show_separator_line(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.vertical_centered(|ui| {
                let menu = icons::sidebar_button(ui, Icon::Menu, false, "Menu", "New, open, save, import and export");
                self.anchor(Anchor::SidebarMenu, menu.rect);
                egui::Popup::menu(&menu).align(egui::RectAlign::RIGHT_START).show(|ui| {
                    ui.set_min_width(240.0);
                    self.app_menu(ui, cfg, action);
                });
                // separate the menu from the views
                let (line, _) = ui.allocate_exact_size(egui::vec2(28.0, 7.0), egui::Sense::hover());
                ui.painter().hline(line.x_range(), line.center().y, egui::Stroke::new(1.0, p.border));
                self.tool_buttons(ui, cfg);
            });
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                if icons::sidebar_button(ui, Icon::Folder, false, "Switch project", &format!("Close “{}” and open another", self.ws.name())).clicked() {
                    *action = Some(AppAction::CloseWorkspace);
                }
                let settings = icons::sidebar_button(ui, Icon::Settings, self.view == View::Settings, "Settings", "Personalization, project, compiler and help");
                self.anchor(Anchor::SidebarSettings, settings.rect);
                if settings.clicked() {
                    self.view = View::Settings;
                }
                let dark = ui.visuals().dark_mode;
                let (icon, title) = if dark { (Icon::Sun, "Light mode") } else { (Icon::Moon, "Dark mode") };
                let toggle = icons::sidebar_button(ui, icon, false, title, "Switch the colour theme");
                self.anchor(Anchor::SidebarTheme, toggle.rect);
                if toggle.clicked() {
                    cfg.theme = crate::theme::ThemeChoice::toggled(ui.ctx().theme());
                }
            });
        });
    }

    /// The tools' icons, in the user's order. Dragging one moves it.
    fn tool_buttons(&mut self, ui: &mut egui::Ui, cfg: &mut AppConfig) {
        let tools = cfg.shown_tools();
        let buttons: Vec<(Icon, egui::Response)> = tools.iter().map(|&t| self.tool_button(ui, t)).collect();
        let Some(from) = buttons.iter().position(|(_, r)| r.dragged() || r.drag_stopped()) else { return };
        let (icon, held) = &buttons[from];
        let Some(pointer) = held.interact_pointer_pos() else { return };
        // The gap it would go into: 0 is above the first icon.
        let gap = buttons.iter().filter(|(_, r)| r.rect.center().y < pointer.y).count();
        let moves = gap != from && gap != from + 1;
        if held.drag_stopped() {
            // Esc stops a drag too, with the button still down: nothing moves.
            if moves && ui.input(|i| i.pointer.primary_released()) {
                cfg.move_tool(tools[from], tools.get(gap).copied());
            }
            return;
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        let p = crate::theme::current(ui);
        let half_space = ui.spacing().item_spacing.y / 2.0;
        if moves {
            let y = buttons.get(gap).map_or_else(|| buttons[gap - 1].1.rect.bottom() + half_space, |(_, r)| r.rect.top() - half_space);
            ui.painter().hline(held.rect.x_range(), y, egui::Stroke::new(2.0, p.accent));
        }
        let (first, last) = (buttons[0].1.rect.center().y, buttons[buttons.len() - 1].1.rect.center().y);
        // Beside the bar, so it doesn't cover the line.
        let center = egui::pos2(held.rect.right() + 32.0, pointer.y.clamp(first - 20.0, last + 20.0));
        let above = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, held.id.with("dragged")));
        icons::dragged_icon(&above, &p, *icon, center);
    }

    fn tool_button(&mut self, ui: &mut egui::Ui, tool: Tool) -> (Icon, egui::Response) {
        let (changes, boards) = (self.git.change_count(), self.boards.boards.len());
        let (icon, view, anchor, about) = match tool {
            Tool::Write => (Icon::Write, View::Write, Anchor::SidebarWrite, "Editor, outline and PDF preview".to_string()),
            Tool::Library => (Icon::Library, View::Library, Anchor::SidebarLibrary, format!("{} papers, notes and annotations", self.library.papers.len())),
            Tool::Grapher => (Icon::Grapher, View::Grapher, Anchor::SidebarGrapher, "Plot functions of x or y and export them as TikZ".to_string()),
            Tool::Git => {
                let about = if self.git.repo.is_none() {
                    "Turn on version history".to_string()
                } else if changes > 0 {
                    format!("{changes} uncommitted change(s) · commit, roll back, push")
                } else {
                    "Commit, roll back and sync with a remote".to_string()
                };
                (Icon::Git, View::Git, Anchor::SidebarGit, about)
            }
            Tool::Whiteboard => {
                let about = if boards == 0 { "Sketch ideas with notes, arrows and papers".to_string() } else { format!("{boards} board(s) for notes, arrows and papers") };
                (Icon::Whiteboard, View::Whiteboard, Anchor::SidebarWhiteboard, about)
            }
            Tool::Calendar => {
                let about = match self.worklog.streak(crate::calendar::today()) {
                    0 => "Your streak of days worked, and your events".to_string(),
                    1 => "1 day in a row".to_string(),
                    n => format!("{n} days in a row"),
                };
                (Icon::Calendar, View::Calendar, Anchor::SidebarCalendar, about)
            }
        };
        let more = if tool == Tool::Write { "\nClick again to show or hide the files panel" } else { "" };
        let about = crate::keymap::fill(ui.ctx(), &format!("{about} · {{key:{}}}{more}", tool.command().id()));
        let button = icons::sidebar_tool(ui, icon, self.view == view, tool.name(), &about);
        if tool == Tool::Git && !button.dragged() {
            icons::badge(ui, button.rect, changes);
        }
        self.anchor(anchor, button.rect);
        if button.clicked() {
            if tool == Tool::Write && self.view == View::Write {
                self.show_files = !self.show_files;
            }
            self.view = view;
            if tool == Tool::Git {
                self.git.refresh(ui.ctx());
            }
        }
        (icon, button)
    }

    /// The thesis menu: files, saving, import/export, closing.
    pub(super) fn app_menu(&mut self, ui: &mut egui::Ui, cfg: &mut AppConfig, action: &mut Option<AppAction>) {
        let ctx = ui.ctx().clone();
        file_menu_section(ui, cfg, Some(&self.ws.root), action);
        ui.separator();
        let dirty = self.editor.any_dirty();
        let save = egui::Button::new(if dirty { "Save all" } else { "Save all (nothing to save)" }).shortcut_text(shortcut_text(&ctx, crate::keymap::Command::Save));
        if ui.add_enabled(dirty || self.library_dirty.is_some(), save).clicked() {
            self.save_all();
            self.save_library_now();
            self.toasts.info("Saved");
        }
        if ui.button("New file…").clicked() {
            self.view = View::Write;
            self.show_files = true;
            self.left_tab = LeftTab::Files;
            self.new_file_name = Some("chapters/new-chapter.tex".into());
        }
        if ui.add(egui::Button::new("Add paper…").shortcut_text(shortcut_text(&ctx, crate::keymap::Command::AddPaper))).clicked() {
            self.view = View::Library;
            self.form = Some(BibForm::new_paper());
        }
        if ui.button("Import .bib…").clicked()
            && let Some(p) = rfd::FileDialog::new().add_filter("BibTeX", &["bib"]).pick_file()
        {
            self.view = View::Library;
            self.import_bib_file(&p);
        }
        let pdf = self.compiled_pdf();
        let export = ui.add_enabled(pdf.is_some(), egui::Button::new("Export PDF…")).on_disabled_hover_text("Compile the project first");
        if export.clicked()
            && let Some(pdf) = pdf
        {
            self.export_pdf(&pdf);
        }
        if ui.button(crate::file_ops::reveal_label()).clicked() {
            let _ = crate::fsutil::open_external(&self.ws.root);
        }
        ui.separator();
        if ui.button("Close project").clicked() {
            *action = Some(AppAction::CloseWorkspace);
        }
        if ui.add(egui::Button::new("Quit").shortcut_text(shortcut_text(&ctx, crate::keymap::Command::Quit))).clicked() {
            *action = Some(AppAction::Quit);
        }
    }
}
