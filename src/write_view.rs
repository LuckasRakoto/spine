//! The "Write" view: project files / outline / TODOs, the editor, the PDF
//! preview and the problems & log panel.

use crate::app::{BottomTab, LeftTab, WsState};
use crate::config::AppConfig;
use crate::logparse::Severity;
use crate::workspace::FileNode;
use crate::icons::{self, Icon};
use egui::RichText;

enum TreeAction {
    Open(String),
    SetMain(String),
    Reveal(String),
}

fn tree_ui(ui: &mut egui::Ui, nodes: &[FileNode], main: &str, active: Option<&str>, action: &mut Option<TreeAction>) {
    for n in nodes {
        if n.is_dir {
            egui::CollapsingHeader::new(&n.name).id_salt(&n.rel).default_open(true).show(ui, |ui| {
                tree_ui(ui, &n.children, main, active, action);
            });
        } else {
            let mut text = RichText::new(&n.name);
            if n.rel == main {
                text = text.strong();
            }
            let r = icons::list_row(ui, Icon::File, text, active == Some(n.rel.as_str()));
            let r = if n.rel == main { r.on_hover_text("Main file (this is what gets compiled)") } else { r };
            if r.clicked() {
                *action = Some(TreeAction::Open(n.rel.clone()));
            }
            r.context_menu(|ui| {
                if n.rel.ends_with(".tex") && ui.button("Set as main file").clicked() {
                    *action = Some(TreeAction::SetMain(n.rel.clone()));
                    ui.close();
                }
                if ui.button("Open with system app").clicked() {
                    *action = Some(TreeAction::Reveal(n.rel.clone()));
                    ui.close();
                }
            });
        }
    }
}

impl WsState {
    pub fn write_view(&mut self, ui: &mut egui::Ui, cfg: &mut AppConfig) {
        if self.show_files {
            self.left_panel(ui);
        }
        if self.show_bottom {
            self.bottom_panel(ui);
        }
        if self.show_preview {
            let default_w = ui.available_width() * 0.45;
            let preview = egui::Panel::right("pdf-preview").resizable(true).default_size(default_w).min_size(200.0).show(ui, |ui| {
                let r = self.preview.show(ui, None);
                if let Some((page, x, y)) = r.sync_click {
                    self.sync_from_pdf(page, x, y);
                }
                if self.preview.path().is_none() {
                    ui.weak(crate::keymap::fill(ui.ctx(), "Compile ({key:compile}) to see the PDF here. ⌘-click in the PDF jumps to the source."));
                }
            });
            self.anchor(crate::tour::Anchor::Preview, preview.response.rect);
        }
        let central = egui::CentralPanel::default().show(ui, |ui| {
            let toolbar = ui.horizontal(|ui| {
                if self.job.is_some() {
                    if icons::accent_button(ui, Icon::Stop, "Stop").on_hover_text("Cancel the running compile").clicked() {
                        self.cancel_compile();
                    }
                } else if icons::accent_button(ui, Icon::Play, "Compile").on_hover_text(crate::keymap::fill(ui.ctx(), "Save all and compile ({key:compile})")).clicked() {
                    self.compile(ui.ctx());
                }
                ui.add_space(4.0);
                let flat = |ui: &mut egui::Ui, text: &str, hint: &str| ui.add(egui::Button::new(text).frame_when_inactive(false)).on_hover_text(hint);
                if flat(ui, "Cite", &crate::keymap::fill(ui.ctx(), "Insert a citation from the library ({key:insert-citation})")).clicked() {
                    self.cite_picker = Some(String::new());
                }
                if flat(ui, "Show in PDF", &crate::keymap::fill(ui.ctx(), "Jump to the cursor position in the PDF ({key:show-in-pdf})")).clicked() {
                    self.sync_to_pdf();
                }
                if flat(ui, "Find", &crate::keymap::fill(ui.ctx(), "Find and replace ({key:find})")).clicked() {
                    self.editor.open_find();
                }
                let snip = flat(ui, "Snippets", "Insert a snippet of this thesis. Or type its trigger and press Tab.");
                egui::Popup::menu(&snip).show(|ui| {
                    ui.set_min_width(260.0);
                    if self.editor.snippets.is_empty() {
                        ui.weak("No snippets in this thesis yet.");
                    }
                    let list = self.editor.snippets.clone();
                    for sn in list.iter().filter(|s| !s.trigger.is_empty()) {
                        let label = if sn.description.is_empty() { sn.trigger.clone() } else { sn.description.clone() };
                        if ui.add(egui::Button::new(label).shortcut_text(sn.trigger.as_str())).clicked() {
                            self.editor.insert_snippet(sn);
                            self.request_scan();
                        }
                    }
                    ui.separator();
                    if ui.button("Manage snippets…").clicked() {
                        self.view = crate::app::View::Settings;
                        self.settings_tab = crate::settings_view::SettingsTab::Snippets;
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.toggle_value(&mut self.show_preview, "PDF").on_hover_text("Show or hide the PDF preview");
                    let n = self.last_outcome.as_ref().map(|o| o.diagnostics.len()).unwrap_or(0);
                    let label = if n > 0 { format!("Problems {n}") } else { "Problems".to_string() };
                    ui.toggle_value(&mut self.show_bottom, label).on_hover_text("Errors, warnings and the compile log");
                    ui.toggle_value(&mut cfg.word_wrap, "Wrap").on_hover_text("Wrap long lines");
                });
            });
            self.anchor(crate::tour::Anchor::Toolbar, toolbar.response.rect);
            ui.add_space(2.0);
            let dark = ui.visuals().dark_mode;
            let r = self.editor.show(ui, dark, &self.completions);
            if r.changed {
                self.request_scan();
            }
            if r.save_requested {
                self.save_and_compile(ui.ctx());
            }
            if let Some(m) = r.message {
                self.toasts.info(m);
            }
        });
        self.anchor(crate::tour::Anchor::Editor, central.response.rect);
    }

    fn left_panel(&mut self, ui: &mut egui::Ui) {
        let panel = egui::Panel::left("project-panel").resizable(true).default_size(230.0).min_size(150.0).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.left_tab, LeftTab::Files, "Files");
                ui.selectable_value(&mut self.left_tab, LeftTab::Outline, "Outline");
                ui.selectable_value(&mut self.left_tab, LeftTab::Todos, format!("TODO ({})", self.scan.todos.len()));
            });
            ui.separator();
            match self.left_tab {
                LeftTab::Files => self.files_tab(ui),
                LeftTab::Outline => self.outline_tab(ui),
                LeftTab::Todos => self.todos_tab(ui),
            }
        });
        self.anchor(crate::tour::Anchor::Files, panel.response.rect);
    }

    fn files_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if icons::icon_button(ui, Icon::Plus, "New file").clicked() {
                self.new_file_name = Some("chapters/new-chapter.tex".into());
            }
            if icons::icon_button(ui, Icon::Refresh, "Refresh").clicked() {
                self.refresh_tree();
            }
            if icons::icon_button(ui, Icon::Folder, "Show the thesis folder in Finder").clicked() {
                let _ = crate::fsutil::open_external(&self.ws.root);
            }
        });
        if let Some(name) = &mut self.new_file_name {
            let mut create = false;
            let mut cancel = false;
            ui.horizontal(|ui| {
                let r = ui.add(egui::TextEdit::singleline(name).desired_width(150.0));
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    create = true;
                }
                if ui.small_button("✔").clicked() {
                    create = true;
                }
                if ui.small_button("✖").clicked() {
                    cancel = true;
                }
            });
            if create {
                let mut rel = name.trim().trim_start_matches('/').to_string();
                if !rel.contains('.') {
                    rel.push_str(".tex");
                }
                let path = crate::fsutil::normalize(&self.ws.root.join(&rel));
                if !path.starts_with(&self.ws.root) || rel.contains("..") {
                    self.toasts.error("New files must be inside the thesis folder");
                } else if path.exists() {
                    self.open_file(&path, None);
                } else {
                    let initial = if rel.ends_with(".tex") { "\\chapter{New chapter}\n\n".to_string() } else { String::new() };
                    let result = path.parent().map(std::fs::create_dir_all).transpose().and_then(|_| std::fs::write(&path, initial));
                    match result {
                        Ok(()) => {
                            self.refresh_tree();
                            self.open_file(&path, None);
                            if rel.ends_with(".tex") {
                                let stem = rel.trim_end_matches(".tex");
                                self.toasts.info(format!("Created {rel}. Add \\include{{{stem}}} to {}.", self.ws.settings.main_file));
                            }
                        }
                        Err(e) => self.toasts.error(format!("{rel}: {e}")),
                    }
                }
                self.new_file_name = None;
            } else if cancel {
                self.new_file_name = None;
            }
        }
        ui.add_space(4.0);
        let active = self.editor.active_doc().map(|d| d.rel.clone());
        let mut action = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            tree_ui(ui, &self.file_tree, &self.ws.settings.main_file, active.as_deref(), &mut action);
        });
        match action {
            Some(TreeAction::Open(rel)) => {
                let p = self.ws.root.join(&rel);
                self.open_file(&p, None);
            }
            Some(TreeAction::SetMain(rel)) => {
                self.ws.settings.main_file = rel;
                let _ = self.ws.save_settings();
                self.request_scan();
            }
            Some(TreeAction::Reveal(rel)) => {
                let _ = crate::fsutil::open_external(&self.ws.root.join(rel));
            }
            None => {}
        }
    }

    fn outline_tab(&mut self, ui: &mut egui::Ui) {
        if self.scan.outline.is_empty() {
            ui.weak("No \\chapter or \\section found yet.");
            return;
        }
        let mut goto = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for item in &self.scan.outline {
                ui.horizontal(|ui| {
                    ui.add_space(item.level as f32 * 12.0);
                    let mut t = RichText::new(&item.title);
                    if item.level <= 1 {
                        t = t.strong();
                    }
                    if ui.selectable_label(false, t).on_hover_text(format!("{}:{}", self.ws.rel(&item.file), item.line)).clicked() {
                        goto = Some((item.file.clone(), item.line));
                    }
                });
            }
        });
        if let Some((f, l)) = goto {
            self.open_file(&f, Some(l));
        }
    }

    fn todos_tab(&mut self, ui: &mut egui::Ui) {
        if self.scan.todos.is_empty() {
            ui.weak("No TODOs. Write `% TODO: …` or \\todo{…} to add one.");
            return;
        }
        let mut goto = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for t in &self.scan.todos {
                let loc = format!("{}:{}", self.ws.rel(&t.file), t.line);
                if ui.selectable_label(false, format!("☐ {}", t.text)).on_hover_text(&loc).clicked() {
                    goto = Some((t.file.clone(), t.line));
                }
            }
        });
        if let Some((f, l)) = goto {
            self.open_file(&f, Some(l));
        }
    }

    fn bottom_panel(&mut self, ui: &mut egui::Ui) {
        egui::Panel::bottom("problems-panel").resizable(true).default_size(150.0).min_size(60.0).show(ui, |ui| {
            let diags = self.last_outcome.as_ref().map(|o| o.diagnostics.as_slice()).unwrap_or(&[]);
            let errors = diags.iter().filter(|d| d.severity == Severity::Error).count();
            let warnings = diags.iter().filter(|d| d.severity == Severity::Warning).count();
            let boxes = diags.len() - errors - warnings;
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.bottom_tab, BottomTab::Problems, format!("Problems  ⛔{errors}  ⚠{warnings}  ▪{boxes}"));
                ui.selectable_value(&mut self.bottom_tab, BottomTab::Log, "Log");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("✖").clicked() {
                        self.show_bottom = false;
                    }
                    if self.bottom_tab == BottomTab::Log && ui.small_button("Copy").clicked() {
                        ui.ctx().copy_text(self.compile_log.join("\n"));
                    }
                });
            });
            ui.separator();
            match self.bottom_tab {
                BottomTab::Problems => {
                    let mut goto = None;
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                        if diags.is_empty() {
                            ui.weak(if self.last_outcome.is_some() { "No problems 🎉" } else { "Compile to see errors and warnings." });
                        }
                        for d in diags {
                            let (icon, color) = match d.severity {
                                Severity::Error => ("⛔", ui.visuals().error_fg_color),
                                Severity::Warning => ("⚠", ui.visuals().warn_fg_color),
                                Severity::BadBox => ("▪", ui.visuals().weak_text_color()),
                            };
                            let loc = match (&d.file, d.line) {
                                (Some(f), Some(l)) => format!("{f}:{l}"),
                                (Some(f), None) => f.clone(),
                                _ => String::new(),
                            };
                            let r = ui.horizontal(|ui| {
                                ui.colored_label(color, icon);
                                let r = ui.selectable_label(false, &d.message);
                                ui.weak(loc);
                                r
                            });
                            if r.inner.clicked()
                                && let Some(f) = &d.file {
                                    goto = Some((self.resolve_source(f), d.line));
                                }
                        }
                    });
                    if let Some((f, l)) = goto
                        && f.is_file() {
                            self.open_file(&f, l);
                        }
                }
                BottomTab::Log => {
                    let row_h = ui.text_style_height(&egui::TextStyle::Monospace);
                    egui::ScrollArea::both().auto_shrink([false, false]).stick_to_bottom(true).show_rows(ui, row_h, self.compile_log.len(), |ui, range| {
                        for line in &self.compile_log[range] {
                            ui.label(RichText::new(line).monospace().size(11.5));
                        }
                    });
                }
            }
        });
    }
}
