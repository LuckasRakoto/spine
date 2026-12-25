//! The "Write" view: project files / outline / TODOs, the editor, the PDF
//! preview and the problems & log panel.

use crate::app::{BottomTab, LeftTab, WsState};
use crate::config::AppConfig;
use crate::logparse::Severity;
use crate::theme;
use crate::workspace::FileNode;
use crate::icons::{self, Icon};
use egui::RichText;

mod files;

use files::tools_strip;

enum TreeAction {
    Open(String),
    SetMain(String),
    OpenExternal(String),
    Reveal(String),
    NewFile(String),
    NewFolder(String),
    Cut(String),
    Copy(String),
    /// Into this folder ("" is the thesis folder).
    Paste(String),
    Duplicate(String),
    CopyPath(String),
    CopyRelPath(String),
    Rename(String),
    Delete(String),
    AddToAssistant(String),
}

/// A file or folder cut or copied in the Files tree.
pub struct FileClip {
    pub path: std::path::PathBuf,
    pub cut: bool,
}

/// A dialog over the Files tree.
pub enum FileDialog {
    Rename { path: std::path::PathBuf, name: String, focus: bool },
    NewFolder { dir: std::path::PathBuf, name: String, focus: bool },
    Delete { path: std::path::PathBuf, unsaved: Vec<String> },
}

impl WsState {
    pub fn write_view(&mut self, ui: &mut egui::Ui, cfg: &mut AppConfig) {
        // Each panel slides in and out (Settings > Personalization >
        // Animations; with them off, it's there at once).
        self.left_panel(ui);
        // At the far right, full height; the PDF stays next to the editor.
        self.assistant_panel(ui);
        self.bottom_panel(ui);
        let share = theme::Share::right("pdf-preview", 0.38);
        let preview = share.slide(share.panel().min_size(200.0), ui, self.show_preview, |ui| {
            let r = self.preview.show(ui, None);
            if let Some((page, x, y)) = r.sync_click {
                self.sync_from_pdf(page, x, y);
            }
            if let Some((page, x, y)) = r.todo_click {
                self.start_todo(page, x, y);
            }
            if let Some(draft) = r.todo {
                self.add_todo(&draft);
            }
            if self.preview.path().is_none() {
                ui.weak(crate::keymap::fill(ui.ctx(), "Compile ({key:compile}) to see the PDF here. Double-click in the PDF to jump to the source, or a line of the source to find it in the PDF."));
            }
        });
        if let Some(preview) = preview {
            self.anchor(crate::tour::Anchor::Preview, preview.response.rect);
        }
        let central = egui::CentralPanel::default().show(ui, |ui| {
            let toolbar = ui.horizontal(|ui| {
                if self.job.is_some() {
                    if icons::toolbar_accent_button(ui, Icon::Stop, "Stop", "Cancel the running compile").clicked() {
                        self.cancel_compile();
                    }
                } else if icons::toolbar_accent_button(ui, Icon::Play, "Compile", &crate::keymap::fill(ui.ctx(), "Save all and compile ({key:compile})")).clicked() {
                    self.compile(ui.ctx());
                }
                ui.add_space(4.0);
                // Compile on the left and the toggles on the right; the tools get
                // what is left, and scroll sideways when they don't fit (they used
                // to be drawn under the toggles). When even the toggles don't fit,
                // they scroll along after the tools.
                let toggles_id = egui::Id::unique("editor-toggles-width");
                let toggles_w: f32 = ui.data(|d| d.get_temp(toggles_id)).unwrap_or(200.0);
                if ui.available_width() >= toggles_w + 60.0 {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let w = ui.scope(|ui| self.toolbar_toggles(ui, cfg)).response.rect.width();
                        ui.data_mut(|d| d.insert_temp(toggles_id, w));
                        ui.add_space(4.0);
                        tools_strip(ui, |ui| self.editor_tools(ui));
                    });
                } else {
                    tools_strip(ui, |ui| {
                        self.editor_tools(ui);
                        ui.add_space(8.0);
                        let w = ui.scope(|ui| self.toolbar_toggles(ui, cfg)).response.rect.width();
                        ui.data_mut(|d| d.insert_temp(toggles_id, w));
                    });
                }
            });
            self.anchor(crate::tour::Anchor::Toolbar, toolbar.response.rect);
            ui.add_space(2.0);
            let dark = ui.visuals().dark_mode;
            self.editor.spelling.choice = self.ws.settings.spelling;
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
            // Double-clicking a word selects it too, so only follow it in the
            // PDF when the PDF is shown, and quietly.
            if r.sync_to_pdf && self.show_preview {
                self.forward_sync();
            }
            if let Some(images) = r.pasted_images {
                self.paste_images(&images);
            }
            if r.add_to_assistant {
                self.add_selection_to_assistant();
            }
            if let Some(rel) = r.add_file_to_assistant {
                self.add_file_to_assistant(&rel);
            }
            if r.rename {
                self.open_rename();
            }
            if let Some(a) = r.quick_action {
                self.quick_action(ui.ctx(), a);
            }
            if let Some(edit) = r.dictionary {
                self.edit_dictionary(&edit);
            }
        });
        self.anchor(crate::tour::Anchor::Editor, central.response.rect);
    }

    /// Wrap, Problems, PDF and Chatbot, in this order whichever way the layout runs.
    fn toolbar_toggles(&mut self, ui: &mut egui::Ui, cfg: &mut AppConfig) {
        let n = self.last_outcome.as_ref().map(|o| o.diagnostics.len()).unwrap_or(0);
        let chat_hint = crate::keymap::fill(ui.ctx(), "Ask the chatbot about LaTeX, wording or grammar ({key:toggle-assistant})");
        let mut chat_shown = self.show_assistant;
        let mut toggles: [&mut dyn FnMut(&mut egui::Ui); 4] = [
            &mut |ui| {
                icons::toolbar_toggle(ui, &mut cfg.word_wrap, Icon::Wrap, "Wrap", "Wrap long lines", 0);
            },
            &mut |ui| {
                icons::toolbar_toggle(ui, &mut self.show_bottom, Icon::Warning, "Problems", "Errors, warnings and the compile log", n);
            },
            &mut |ui| {
                icons::toolbar_toggle(ui, &mut self.show_preview, Icon::Preview, "PDF", "Show or hide the PDF preview", 0);
            },
            &mut |ui| {
                icons::toolbar_toggle(ui, &mut chat_shown, Icon::Chat, "Chatbot", chat_hint.as_str(), 0);
            },
        ];
        if ui.layout().prefer_right_to_left() {
            toggles.reverse();
        }
        for t in toggles {
            t(ui);
        }
        if chat_shown != self.show_assistant {
            self.set_assistant_shown(chat_shown);
        }
    }

    /// Cite, Show in PDF, Find, Snippets and Format, in the editor's toolbar.
    fn editor_tools(&mut self, ui: &mut egui::Ui) {
        if icons::toolbar_button(ui, Icon::Quote, "Cite", &crate::keymap::fill(ui.ctx(), "Insert a citation from the library ({key:insert-citation})")).clicked() {
            self.cite_picker = Some(String::new());
        }
        if icons::toolbar_button(ui, Icon::Target, "Show in PDF", &crate::keymap::fill(ui.ctx(), "Jump to the cursor position in the PDF ({key:show-in-pdf})")).clicked() {
            self.sync_to_pdf();
        }
        if icons::toolbar_button(ui, Icon::Search, "Find", &crate::keymap::fill(ui.ctx(), "Find and replace ({key:find})")).clicked() {
            self.editor.open_find();
        }
        let snip = icons::toolbar_button(ui, Icon::Braces, "Snippets", "Insert a snippet of this project. Or type its trigger and press Tab.");
        egui::Popup::menu(&snip).show(|ui| {
            ui.set_min_width(260.0);
            if self.editor.snippets.is_empty() {
                ui.weak("No snippets in this project yet.");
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
                self.prefs.tab = crate::settings_view::SettingsTab::Snippets;
            }
        });
        let hint = crate::keymap::fill(ui.ctx(), "Tidy the indentation, trailing spaces and blank lines of this .tex file ({key:format-document})");
        let format = ui.add_enabled_ui(self.editor.can_format(), |ui| icons::toolbar_button(ui, Icon::Format, "Format", &hint));
        if format.inner.clicked() {
            self.format_document();
        }
    }

    /// Format the open file. Code environments defined anywhere in the
    /// project are left as they are, like `verbatim`.
    pub(crate) fn format_document(&mut self) {
        if !self.editor.can_format() {
            return;
        }
        // The project's own packages too (`mystyle.sty` next to the main file).
        let packages = self.scan.packages.iter().map(|p| self.ws.root.join(format!("{p}.sty")));
        let open = self.editor.active_doc().map(|d| d.path.clone());
        let verbatim: Vec<String> = open
            .into_iter()
            .chain(self.scan.files.iter().cloned())
            .chain(packages)
            .filter_map(|p| self.editor.text_of(&p).map(String::from).or_else(|| std::fs::read_to_string(&p).ok()))
            .flat_map(|t| crate::editor::verbatim_environments(&t))
            .collect();
        if self.editor.format_active(&verbatim) {
            self.request_scan();
        } else {
            self.toasts.info("This file is already formatted.");
        }
    }

    fn left_panel(&mut self, ui: &mut egui::Ui) {
        let share = theme::Share::left("project-panel", 0.16);
        let panel = share.slide(share.panel().min_size(150.0), ui, self.show_files, |ui| {
            egui::ScrollArea::horizontal().id_salt("left-tabs").show(ui, |ui| ui.horizontal(|ui| {
                // Close together, so all four fit in the panel's usual width.
                ui.spacing_mut().button_padding.x = 6.0;
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.selectable_value(&mut self.left_tab, LeftTab::Files, "Files");
                let hint = crate::keymap::fill(ui.ctx(), "Search and replace in all files ({key:search-project})");
                if icons::toolbar_toggle(ui, &mut (self.left_tab == LeftTab::Search), Icon::Search, "Search project", &hint, 0).clicked() {
                    self.open_search(ui.ctx());
                }
                ui.selectable_value(&mut self.left_tab, LeftTab::Outline, "Outline");
                ui.selectable_value(&mut self.left_tab, LeftTab::Todos, format!("TODO ({})", self.scan.todos.len()));
            }));
            ui.separator();
            match self.left_tab {
                LeftTab::Files => self.files_tab(ui),
                LeftTab::Outline => self.outline_tab(ui),
                LeftTab::Todos => self.todos_tab(ui),
                LeftTab::Search => self.search_tab(ui),
            }
        });
        if let Some(panel) = panel {
            self.anchor(crate::tour::Anchor::Files, panel.response.rect);
        }
    }

    fn tree_path(&self, rel: &str) -> std::path::PathBuf {
        if rel.is_empty() { self.ws.root.clone() } else { self.ws.root.join(rel) }
    }

    fn outline_tab(&mut self, ui: &mut egui::Ui) {
        if self.scan.outline.is_empty() {
            ui.weak("No \\chapter or \\section found yet.");
            return;
        }
        let mut goto = None;
        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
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
            ui.weak("No TODOs. Write `% TODO: …` or \\todo{…} to add one, or click + TODO above the PDF.");
            return;
        }
        let mut goto = None;
        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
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
        let share = theme::Share::bottom("problems-panel", 0.17);
        share.slide(share.panel().min_size(60.0), ui, self.show_bottom, |ui| {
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
                    let mut explain = None;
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
                                if d.severity == Severity::Error
                                    && ui.small_button("Ask Chatbot").on_hover_text("Explain this error and how to fix it, with the lines around it").clicked()
                                {
                                    explain = Some(d.clone());
                                }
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
                    if let Some(d) = explain {
                        self.explain_diagnostic(ui.ctx(), &d);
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
