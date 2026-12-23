//! Settings: personalization, editor, thesis files, compiler and shortcuts,
//! as sections chosen from a list on the left.

use crate::app::WsState;
use crate::compiler::{self, Engine, TexFlavor, Toolchain};
use crate::config::AppConfig;
use crate::theme::{self, ThemeChoice};

mod ai;
mod app_sections;
mod appearance;
mod shortcuts;
mod snippets;
mod spelling;

use appearance::{editor_settings, personalization};

/// Sections of the settings page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    Personalization,
    Editor,
    Thesis,
    Compiler,
    Shortcuts,
    Ai,
    Snippets,
    Help,
}

impl SettingsTab {
    pub const ALL: [SettingsTab; 8] = [
        SettingsTab::Personalization,
        SettingsTab::Editor,
        SettingsTab::Shortcuts,
        SettingsTab::Ai,
        SettingsTab::Thesis,
        SettingsTab::Compiler,
        SettingsTab::Snippets,
        SettingsTab::Help,
    ];

    /// The heading shown above this tab in the list: preferences apply to
    /// every thesis; the others are stored in the open thesis.
    fn heading(self) -> Option<&'static str> {
        match self {
            SettingsTab::Personalization => Some("All projects"),
            SettingsTab::Thesis => Some("This project"),
            SettingsTab::Help => Some(""),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SettingsTab::Personalization => "Personalization",
            SettingsTab::Editor => "Editor",
            SettingsTab::Thesis => "Project",
            SettingsTab::Compiler => "Compiler",
            SettingsTab::Shortcuts => "Shortcuts",
            SettingsTab::Snippets => "Snippets",
            SettingsTab::Ai => "AI",
            SettingsTab::Help => "Help",
        }
    }
}

fn section_title(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    ui.label(egui::RichText::new(title).size(20.0).strong());
    ui.label(egui::RichText::new(subtitle).color(theme::current(ui).muted));
    ui.add_space(12.0);
}

impl WsState {
    pub fn settings_view(&mut self, ui: &mut egui::Ui, cfg: &mut AppConfig) {
        let p = theme::current(ui);
        egui::Panel::left("settings-nav")
            .resizable(false)
            .exact_size(190.0)
            .frame(egui::Frame::new().fill(p.panel).inner_margin(egui::Margin { left: 12, right: 12, top: 18, bottom: 12 }))
            .show(ui, |ui| self.prefs.nav(ui, true));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.panel).inner_margin(egui::Margin { left: 32, right: 24, top: 22, bottom: 16 }))
            .show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.set_max_width(720.0);
                let before = self.ws.settings.clone();
                match self.prefs.tab {
                    SettingsTab::Help => {
                        if self.prefs.help_section(ui, Some(&self.ws.meta_dir())) {
                            self.start_tour();
                        }
                    }
                    SettingsTab::Thesis => {
        section_title(ui, "Project", "Files of the project that is open.");
        egui::Grid::new("ws-settings").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
            ui.label("Folder");
            ui.horizontal(|ui| {
                ui.monospace(self.ws.root.display().to_string());
                if ui.small_button("Show in Finder").clicked() {
                    let _ = crate::fsutil::open_external(&self.ws.root);
                }
            });
            ui.end_row();
            ui.label("Main file");
            let tex_files: Vec<String> = collect_tex(&self.file_tree);
            let settings = &mut self.ws.settings;
            let shown = if settings.compile_open_file { format!("Open file (else {})", settings.main_file) } else { settings.main_file.clone() };
            egui::ComboBox::from_id_salt("main-file").selected_text(shown).height(480.0).show_ui(ui, |ui| {
                if ui
                    .selectable_label(settings.compile_open_file, "Open file")
                    .on_hover_text(format!("Compile the file open in the editor when it is a whole document (has \\documentclass), {} otherwise.", settings.main_file))
                    .clicked()
                {
                    settings.compile_open_file = true;
                }
                ui.separator();
                for f in tex_files {
                    if ui.selectable_label(!settings.compile_open_file && settings.main_file == f, &f).clicked() {
                        settings.main_file = f;
                        settings.compile_open_file = false;
                    }
                }
            });
            ui.end_row();
            ui.label("Bibliography file");
            ui.text_edit_singleline(&mut self.ws.settings.bib_file).on_hover_text("Generated from the library. Use \\bibliography{name-without-.bib} or \\addbibresource{name.bib}.");
            ui.end_row();
            ui.label("Papers folder");
            ui.vertical(|ui| {
                ui.text_edit_singleline(&mut self.ws.settings.papers_dir)
                    .on_hover_text("Attached PDFs are copied here, separate from the .tex files.");
                if let Some(why) = self.ws.papers_dir_problem() {
                    ui.colored_label(ui.visuals().warn_fg_color, format!("This folder {why}. Using papers/ instead."));
                }
            });
            ui.end_row();
        });
                        self.spelling_section(ui);
                    }
                    SettingsTab::Compiler => {
        section_title(ui, "Compiler", "How the PDF is built. Everything runs locally.");
        egui::Grid::new("compile-settings").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
            let c = &mut self.ws.settings.compile;
            ui.label("Pipeline");
            egui::ComboBox::from_id_salt("engine").selected_text(c.engine.label()).show_ui(ui, |ui| {
                for e in Engine::ALL {
                    ui.selectable_value(&mut c.engine, e, e.label());
                }
            });
            ui.end_row();
            ui.label("TeX engine");
            egui::ComboBox::from_id_salt("flavor").selected_text(c.flavor.program()).show_ui(ui, |ui| {
                for f in TexFlavor::ALL {
                    ui.selectable_value(&mut c.flavor, f, f.program());
                }
            });
            ui.end_row();
            ui.label("Output folder");
            ui.text_edit_singleline(&mut c.out_dir);
            ui.end_row();
            ui.label("TeX binaries folder");
            ui.horizontal(|ui| {
                let shown = c.custom_bin_dir.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "auto-detect".into());
                ui.monospace(shown);
                if ui.small_button("Choose…").clicked()
                    && let Some(d) = rfd::FileDialog::new().pick_folder() {
                        c.custom_bin_dir = Some(d);
                    }
                if c.custom_bin_dir.is_some() && ui.small_button("Reset").clicked() {
                    c.custom_bin_dir = None;
                }
            });
            ui.end_row();
            ui.label("");
            ui.checkbox(&mut c.shell_escape, "Allow shell escape (needed by minted, some tikz externalisation)");
            ui.end_row();
            ui.label("");
            ui.checkbox(&mut c.tectonic_offline, "Tectonic: only use cached packages (never go online)");
            ui.end_row();
        });
        match compiler::resolve(&self.ws.settings.compile, &self.toolchain) {
            Ok(p) => ui.colored_label(crate::theme::current(ui).success, format!("✔ Will use {}", p.describe())),
            Err(e) => ui.colored_label(ui.visuals().error_fg_color, e),
        };
        ui.horizontal(|ui| {
            if ui.button("⟳ Re-detect TeX").clicked() {
                self.toolchain = Toolchain::discover(self.ws.settings.compile.custom_bin_dir.as_deref());
            }
            if ui.button("♻ Clean build files").clicked() {
                match compiler::clean(&self.ws.root, &self.ws.settings.compile) {
                    Ok(()) => self.toasts.info("Build folder removed"),
                    Err(e) => self.toasts.error(e.to_string()),
                }
            }
        });
        ui.collapsing("Where TeX is searched", |ui| {
            ui.weak("Put a portable TeX distribution (e.g. TinyTeX) in a folder named `tex` next to the app to carry everything on a USB stick.");
            for d in self.toolchain.dirs.iter().filter(|d| d.is_dir()).take(30) {
                ui.monospace(d.display().to_string());
            }
        });

                    }
                    SettingsTab::Snippets => self.snippets_section(ui),
                    _ => {
                        self.prefs.app_tab(ui, cfg, &mut self.toasts);
                    }
                }

                if self.ws.settings != before {
                    if let Err(e) = self.ws.save_settings() {
                        self.toasts.error(e);
                    }
                    if self.ws.settings.compile.custom_bin_dir != before.compile.custom_bin_dir {
                        self.toolchain = Toolchain::discover(self.ws.settings.compile.custom_bin_dir.as_deref());
                    }
                    if self.ws.settings.bib_file != before.bib_file {
                        self.mark_library_dirty();
                    }
                    self.request_scan();
                }
            });
        });
    }
}

fn collect_tex(nodes: &[crate::workspace::FileNode]) -> Vec<String> {
    let mut v = Vec::new();
    for n in nodes {
        if n.is_dir {
            v.extend(collect_tex(&n.children));
        } else if n.rel.ends_with(".tex") {
            v.push(n.rel.clone());
        }
    }
    v
}

/// Settings > Shortcuts state: which command waits for a key, the filter.
#[derive(Default)]
pub struct ShortcutsUi {
    pub capture: Option<crate::keymap::Command>,
    pub capture_hint: Option<String>,
    pub filter: String,
}

/// Settings state that belongs to the app, not to a thesis: the tab shown,
/// the shortcut being recorded, AI usage, the update check and the spine
/// command. The app keeps it while no thesis is open and hands it to the
/// thesis it opens, so an update check or the tab survive either way.
#[derive(Default)]
pub struct PrefsUi {
    pub tab: SettingsTab,
    /// The word being typed for the project's dictionary.
    pub new_word: String,
    pub shortcuts: ShortcutsUi,
    pub ai: crate::ai::AiUi,
    pub update: crate::update::UpdateUi,
    pub cli: crate::cli::CliUi,
}

impl SettingsTab {
    /// Stored in the thesis: only there when one is open.
    pub fn needs_thesis(self) -> bool {
        matches!(self, SettingsTab::Thesis | SettingsTab::Compiler | SettingsTab::Snippets)
    }
}

impl PrefsUi {
    /// Background work: AI usage and the update check.
    pub fn poll(&mut self) {
        self.ai.poll();
        self.update.poll();
    }

    /// Is the Shortcuts page waiting for a key? Clears a capture left
    /// behind when the user went somewhere else.
    pub fn capturing_shortcut(&mut self, on_settings: bool) -> bool {
        if !(on_settings && self.tab == SettingsTab::Shortcuts) {
            self.shortcuts.capture = None;
        }
        self.shortcuts.capture.is_some()
    }

    /// The list of tabs on the left. Without a thesis, its own tabs are
    /// left out with a note.
    fn nav(&mut self, ui: &mut egui::Ui, has_thesis: bool) {
        let p = theme::current(ui);
        if !has_thesis && self.tab.needs_thesis() {
            self.tab = SettingsTab::Personalization;
        }
        for tab in SettingsTab::ALL {
            if let Some(h) = tab.heading() {
                ui.add_space(if tab == SettingsTab::Personalization { 0.0 } else { 10.0 });
                if !h.is_empty() {
                    ui.label(egui::RichText::new(h).size(12.0).strong().color(p.muted));
                    ui.add_space(2.0);
                }
                if tab == SettingsTab::Thesis && !has_thesis {
                    ui.label(egui::RichText::new("Open a project to change its files, compiler and snippets.").small().color(p.muted));
                }
            }
            if tab.needs_thesis() && !has_thesis {
                continue;
            }
            let selected = self.tab == tab;
            let text = egui::RichText::new(tab.label()).color(if selected { p.accent } else { p.text });
            let b = egui::Button::new(text)
                .fill(if selected { p.accent_soft } else { egui::Color32::TRANSPARENT })
                .frame_when_inactive(selected)
                .min_size(egui::vec2(ui.available_width(), 30.0));
            if ui.add(b).clicked() {
                self.tab = tab;
            }
        }
    }

    /// The tabs that apply to every thesis. False for a thesis's own tab
    /// or Help, which the caller shows.
    fn app_tab(&mut self, ui: &mut egui::Ui, cfg: &mut AppConfig, toasts: &mut crate::app::Toasts) -> bool {
        match self.tab {
            SettingsTab::Personalization => personalization(ui, cfg),
            SettingsTab::Editor => editor_settings(ui, cfg),
            SettingsTab::Shortcuts => self.shortcuts_section(ui, cfg, toasts),
            SettingsTab::Ai => self.ai_section(ui, cfg),
            _ => return false,
        }
        true
    }

    /// Settings with no thesis open (from the welcome screen): the tabs
    /// that apply to every thesis, and Help.
    pub fn app_settings_view(&mut self, ui: &mut egui::Ui, cfg: &mut AppConfig, toasts: &mut crate::app::Toasts) {
        let p = theme::current(ui);
        egui::Panel::left("settings-nav")
            .resizable(false)
            .exact_size(190.0)
            .frame(egui::Frame::new().fill(p.panel).inner_margin(egui::Margin { left: 12, right: 12, top: 18, bottom: 12 }))
            .show(ui, |ui| self.nav(ui, false));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.panel).inner_margin(egui::Margin { left: 32, right: 24, top: 22, bottom: 16 }))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.set_max_width(720.0);
                    if !self.app_tab(ui, cfg, toasts) {
                        self.help_section(ui, None);
                    }
                });
            });
    }
}
