//! The side panel: the project's files and outline, and the app menu.

use super::*;

/// New / Open / Open recent: shared by the welcome screen and the thesis menu.
pub(super) fn file_menu_section(ui: &mut egui::Ui, recent: &[PathBuf], current: Option<&Path>, action: &mut Option<AppAction>) {
    let ctx = ui.ctx().clone();
    if ui.add(egui::Button::new("New project…").shortcut_text(shortcut_text(&ctx, crate::keymap::Command::NewThesis))).clicked() {
        *action = Some(AppAction::NewThesis);
    }
    if ui.add(egui::Button::new("Open project…").shortcut_text(shortcut_text(&ctx, crate::keymap::Command::OpenThesis))).clicked() {
        *action = Some(AppAction::OpenThesis);
    }
    let others: Vec<&PathBuf> = recent.iter().filter(|p| Some(p.as_path()) != current).collect();
    ui.add_enabled_ui(!others.is_empty(), |ui| {
        ui.menu_button("Open recent", |ui| {
            for p in others {
                let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.display().to_string());
                let r = ui.add_enabled(p.is_dir(), egui::Button::new(name)).on_hover_text(crate::new_thesis::pretty_path(p));
                if r.clicked() {
                    *action = Some(AppAction::OpenRecent(p.clone()));
                }
            }
        });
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
                let write = icons::sidebar_button(
                    ui,
                    Icon::Write,
                    self.view == View::Write,
                    "Write",
                    &crate::keymap::fill(ui.ctx(), "Editor, outline and PDF preview · {key:view-write}\nClick again to show or hide the files panel"),
                );
                self.anchor(Anchor::SidebarWrite, write.rect);
                if write.clicked() {
                    if self.view == View::Write {
                        self.show_files = !self.show_files;
                    }
                    self.view = View::Write;
                }
                if cfg.shows_tool("library") {
                    let library = icons::sidebar_button(
                        ui,
                        Icon::Library,
                        self.view == View::Library,
                        "Library",
                        &crate::keymap::fill(ui.ctx(), &format!("{} papers, notes and annotations · {{key:view-library}}", self.library.papers.len())),
                    );
                    self.anchor(Anchor::SidebarLibrary, library.rect);
                    if library.clicked() {
                        self.view = View::Library;
                    }
                }
                if cfg.shows_tool("grapher") {
                    let desc = crate::keymap::fill(ui.ctx(), "Plot functions of x or y and export them as TikZ · {key:view-grapher}");
                    let grapher = icons::sidebar_button(ui, Icon::Grapher, self.view == View::Grapher, "Function grapher", &desc);
                    self.anchor(Anchor::SidebarGrapher, grapher.rect);
                    if grapher.clicked() {
                        self.view = View::Grapher;
                    }
                }
                if cfg.shows_tool("git") {
                    let changes = self.git.change_count();
                    let desc = if self.git.repo.is_none() {
                        "Turn on version history · {key:view-git}".to_string()
                    } else if changes > 0 {
                        format!("{changes} uncommitted change(s) · commit, roll back, push · {{key:view-git}}")
                    } else {
                        "Commit, roll back and sync with a remote · {key:view-git}".to_string()
                    };
                    let desc = crate::keymap::fill(ui.ctx(), &desc);
                    let git = icons::sidebar_button(ui, Icon::Git, self.view == View::Git, "Source control", &desc);
                    icons::badge(ui, git.rect, changes);
                    self.anchor(Anchor::SidebarGit, git.rect);
                    if git.clicked() {
                        self.view = View::Git;
                        self.git.refresh(ui.ctx());
                    }
                }
                if cfg.shows_tool("whiteboard") {
                    let boards = self.boards.boards.len();
                    let board_desc = if boards == 0 {
                        "Sketch ideas with notes, arrows and papers · {key:view-whiteboard}".to_string()
                    } else {
                        format!("{boards} board(s) for notes, arrows and papers · {{key:view-whiteboard}}")
                    };
                    let board_desc = crate::keymap::fill(ui.ctx(), &board_desc);
                    let board = icons::sidebar_button(ui, Icon::Whiteboard, self.view == View::Whiteboard, "Whiteboard", &board_desc);
                    self.anchor(Anchor::SidebarWhiteboard, board.rect);
                    if board.clicked() {
                        self.view = View::Whiteboard;
                    }
                }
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

    /// The thesis menu: files, saving, import/export, closing.
    pub(super) fn app_menu(&mut self, ui: &mut egui::Ui, cfg: &AppConfig, action: &mut Option<AppAction>) {
        let ctx = ui.ctx().clone();
        file_menu_section(ui, &cfg.recent_workspaces, Some(&self.ws.root), action);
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
        if ui.button(reveal_label()).clicked() {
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
