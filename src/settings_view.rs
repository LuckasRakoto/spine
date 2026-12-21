//! Settings: personalization, editor, thesis files, compiler and shortcuts,
//! as sections chosen from a list on the left.

use crate::app::WsState;
use crate::compiler::{self, Engine, TexFlavor, Toolchain};
use crate::config::AppConfig;
use crate::theme::{self, ThemeChoice};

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

/// A clickable miniature of a theme; `System` shows both halves.
fn theme_card(ui: &mut egui::Ui, choice: ThemeChoice, selected: bool) -> egui::Response {
    let size = egui::vec2(132.0, 104.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let cur = theme::current(ui);
    let painter = ui.painter();
    let preview = egui::Rect::from_min_size(rect.min, egui::vec2(size.x, 76.0));
    let draw = |clip: egui::Rect, dark: bool| {
        let p = theme::palette(dark);
        let painter = painter.with_clip_rect(clip);
        painter.rect_filled(preview, 8.0, p.panel);
        let side = egui::Rect::from_min_size(preview.min, egui::vec2(18.0, preview.height()));
        painter.rect_filled(side, egui::CornerRadius { nw: 8, sw: 8, ne: 0, se: 0 }, p.sidebar);
        painter.rect_filled(egui::Rect::from_min_size(side.min + egui::vec2(4.0, 8.0), egui::vec2(10.0, 10.0)), 3.0, p.accent_soft);
        let x = side.right() + 8.0;
        for (i, w) in [70.0, 52.0, 62.0, 40.0].iter().enumerate() {
            let y = preview.top() + 12.0 + i as f32 * 12.0;
            painter.rect_filled(egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(*w, 5.0)), 2.5, if i == 0 { p.text } else { p.muted.gamma_multiply(0.7) });
        }
        painter.rect_filled(egui::Rect::from_min_size(egui::pos2(x, preview.bottom() - 16.0), egui::vec2(34.0, 9.0)), 4.0, p.accent);
    };
    match choice {
        ThemeChoice::Light => draw(preview, false),
        ThemeChoice::Dark => draw(preview, true),
        ThemeChoice::System => {
            let mid = preview.center().x;
            draw(egui::Rect::from_min_max(preview.min, egui::pos2(mid, preview.max.y)), false);
            draw(egui::Rect::from_min_max(egui::pos2(mid, preview.min.y), preview.max), true);
        }
    }
    let stroke = if selected {
        egui::Stroke::new(2.0, cur.accent)
    } else if resp.hovered() {
        egui::Stroke::new(1.0, cur.muted)
    } else {
        egui::Stroke::new(1.0, cur.border)
    };
    painter.rect_stroke(preview, 8.0, stroke, egui::StrokeKind::Outside);
    let label_color = if selected { cur.accent } else { cur.text };
    painter.text(
        egui::pos2(rect.center().x, preview.bottom() + 16.0),
        egui::Align2::CENTER_CENTER,
        choice.label(),
        egui::TextStyle::Body.resolve(ui.style()),
        label_color,
    );
    resp.accessible_name(format!("{} theme", choice.label()))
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

fn personalization(ui: &mut egui::Ui, cfg: &mut AppConfig) {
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

fn editor_settings(ui: &mut egui::Ui, cfg: &mut AppConfig) {
    section_title(ui, "Editor", "Writing comfort in the LaTeX editor.");
    egui::Grid::new("editor-settings").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
        ui.label("Font size");
        ui.add(egui::Slider::new(&mut cfg.editor_font_size, 9.0..=28.0).fixed_decimals(0));
        ui.end_row();
        ui.label("");
        ui.checkbox(&mut cfg.word_wrap, "Wrap long lines on screen");
        ui.end_row();
        ui.label("");
        ui.checkbox(&mut cfg.hard_wrap, "Start a new line when typing reaches the edge").on_hover_text(
            "In .tex files, adds a real line break at the last space, as if you pressed Enter. LaTeX reads a single line break as a space, so the PDF doesn't change. A comment continues with %.",
        );
        ui.end_row();
        ui.label("");
        ui.checkbox(&mut cfg.show_line_numbers, "Show line numbers");
        ui.end_row();
        ui.label("");
        ui.checkbox(&mut cfg.indent_guides, "Show indentation guides")
            .on_hover_text("A faint vertical line at each level of indentation, to see which lines go together.");
        ui.end_row();
        ui.label("Tab key");
        ui.horizontal(|ui| {
            ui.radio_value(&mut cfg.indent_with_spaces, false, "Inserts a tab");
            ui.radio_value(&mut cfg.indent_with_spaces, true, "Inserts spaces");
        });
        ui.end_row();
        if cfg.indent_with_spaces {
            ui.label("Spaces per Tab");
            let r = ui.add(egui::Slider::new(&mut cfg.indent_spaces, 1..=8));
            let _ = r.accessible_name("Spaces per Tab");
            ui.end_row();
        }
        ui.label("");
        ui.label(
            egui::RichText::new("Tab indents the selected lines, and Shift+Tab takes one level of indentation away.")
                .small()
                .color(theme::current(ui).muted),
        );
        ui.end_row();
        ui.label("Autosave");
        ui.add(egui::Slider::new(&mut cfg.autosave_secs, 0..=300).suffix(" s").text("0 = off"));
        ui.end_row();
        ui.label("Saving");
        ui.checkbox(&mut cfg.compile_on_save, crate::keymap::fill(ui.ctx(), "Compile when saving ({key:save}, or :w in vim mode)"));
        ui.end_row();
        ui.label("");
        ui.label(egui::RichText::new("Autosave never compiles; only an explicit save does.").small().color(theme::current(ui).muted));
        ui.end_row();
    });
    ui.add_space(14.0);
    ui.label(egui::RichText::new("Keybindings").strong());
    ui.add_space(4.0);
    ui.checkbox(&mut cfg.vim_mode, "Vim mode").on_hover_text("Modal editing: Normal, Insert and Visual modes");
    let p = theme::current(ui);
    if cfg.vim_mode {
        ui.label(egui::RichText::new(
            "Vim's keys are fixed: they can't be changed in Settings > Shortcuts, which only sets the app's shortcuts. While Vim mode is on, the editor's Save, Undo, Redo, Find, Find next/previous and Close tab shortcuts are off: use :w, u, Ctrl+R, / ? n N and :q. Other shortcuts (Compile, Show in PDF, Go to…, Insert citation, copy and paste) keep working.\n\nEsc or Ctrl+[ for Normal mode. Motions h j k l w b e 0 ^ $ gg G { } % f t F T ; ,  ·  operators d c y > < gu gU with motions and text objects (iw aw i{ a{ i( i[ i\" …)  ·  x X r s S D C J ~ p P o O i a I A v V  ·  u and Ctrl+R to undo/redo  ·  / ? n N * #  ·  :w :q :wq :x :<line>. Yanks also go to the system clipboard.",
        ).small().color(p.muted));
    } else {
        ui.label(egui::RichText::new(crate::keymap::fill(ui.ctx(), "{key:undo} undoes, {key:redo} redoes. Turn on Vim mode for modal editing.")).small().color(p.muted));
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

    /// Settings > Help. `thesis` is the open thesis's settings folder;
    /// without one there is no tour. True when "Take the tour" is clicked.
    fn help_section(&mut self, ui: &mut egui::Ui, thesis: Option<&std::path::Path>) -> bool {
        let p = theme::current(ui);
        let mut tour = false;
        section_title(ui, "Help", "Find your way around the app.");
        if thesis.is_some() {
            ui.label(egui::RichText::new("Guided tour").strong());
            ui.label(egui::RichText::new("A short walk through the editor, the library, source control and settings, pointing at each part of the window.").color(p.muted));
            ui.add_space(6.0);
            tour = crate::icons::accent_button(ui, crate::icons::Icon::Help, "Take the tour").clicked();
            ui.add_space(16.0);
        }
        self.updates_section(ui);
        ui.add_space(16.0);
        Self::logs_section(ui);
        ui.add_space(16.0);
        self.command_section(ui);
        ui.add_space(16.0);
        ui.label(egui::RichText::new("Good to know").strong());
        for tip in [
            "Everything works offline. Only Push, Pull and Fetch in source control, and the AI buttons, use the network.",
            "Drop a PDF onto the window to add a paper, or a .bib file to import its entries.",
            "Hover any icon in the sidebar to see what it does.",
            "Your notes, highlights and the library live in the project folder (.spine/), so they travel with it.",
        ] {
            ui.label(format!("•  {tip}"));
        }
        ui.add_space(16.0);
        ui.label(egui::RichText::new("Where settings and logs are stored").strong());
        let global = crate::config::active_path(ui.ctx());
        let mut rows = vec![("All projects (appearance, editor, shortcuts, vim, autosave, AI key)", global.clone(), global.parent().map(std::path::Path::to_path_buf))];
        if let Some(local) = thesis {
            rows.push(("This project (files, compiler, snippets, library, whiteboards)", local.to_path_buf(), Some(local.to_path_buf())));
        }
        let log_dir = global.parent().map(|d| d.join("logs")).unwrap_or_else(crate::logging::log_dir);
        rows.push(("Diagnostic log (attach it when you report a bug)", log_dir.join(crate::logging::FILE_NAME), Some(log_dir)));
        egui::Grid::new("settings-paths").num_columns(3).spacing([12.0, 6.0]).show(ui, |ui| {
            for (what, path, open) in rows {
                ui.label(what);
                ui.label(egui::RichText::new(crate::new_thesis::pretty_path(&path)).monospace().small());
                if ui.add_enabled(open.as_ref().is_some_and(|d| d.exists()), egui::Button::new(crate::app::reveal_label()).small()).clicked()
                    && let Some(d) = open
                {
                    let _ = crate::fsutil::open_external(&d);
                }
                ui.end_row();
            }
        });
        tour
    }

    /// Settings > Help > Logs: a button to the folder with the diagnostic
    /// log, to send along with a bug report.
    fn logs_section(ui: &mut egui::Ui) {
        let p = theme::current(ui);
        ui.label(egui::RichText::new("Logs").strong());
        ui.label(egui::RichText::new("Spine keeps a log of what it does. If something goes wrong, send spine.log from this folder along with your report.").color(p.muted));
        ui.add_space(6.0);
        let global = crate::config::active_path(ui.ctx());
        let dir = global.parent().map(|d| d.join("logs")).unwrap_or_else(crate::logging::log_dir);
        if ui.button("Open log folder").clicked() {
            // The folder exists once the app has logged anything; make sure.
            let _ = std::fs::create_dir_all(&dir);
            if let Err(e) = crate::fsutil::open_external(&dir) {
                log::warn!("could not open the log folder: {e}");
            }
        }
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

/// The vim key that takes over a command in the editor while Vim mode is on.
fn vim_replacement(c: crate::keymap::Command) -> Option<&'static str> {
    use crate::keymap::Command::*;
    Some(match c {
        Save => ":w",
        Undo => "u",
        Redo => "Ctrl+R",
        Find => "/",
        FindNext => "n",
        FindPrevious => "N",
        CloseTab => ":q",
        _ => return None,
    })
}

const GROUPS: [&str; 6] = ["Editing", "Navigation", "Project", "Source control", "Whiteboard", "Formatting"];

impl PrefsUi {
    /// The rebinding table.
    fn shortcuts_section(&mut self, ui: &mut egui::Ui, cfg: &mut AppConfig, toasts: &mut crate::app::Toasts) {
        use crate::keymap::{Binding, Command, Keymap, edit};
        let p = theme::current(ui);
        let ctx = ui.ctx().clone();
        let mac = ctx.os().is_mac();
        section_title(
            ui,
            "Keyboard shortcuts",
            "Click + next to a command, then press the keys. Esc cancels.",
        );

        // A key press while capturing becomes the new binding.
        if let Some(c) = self.shortcuts.capture {
            let pressed = ui.input_mut(|i| {
                let found = i.events.iter().find_map(|e| match e {
                    egui::Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
                    _ => None,
                });
                if found.is_some() {
                    // nothing else may react to these keys
                    i.events.retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_)));
                }
                found
            });
            if let Some((key, m)) = pressed {
                let plain = !m.any();
                if key == egui::Key::Escape && plain {
                    self.shortcuts.capture = None;
                    self.shortcuts.capture_hint = None;
                } else {
                    let b = Binding::from_press(key, m, mac);
                    if !b.usable() {
                        self.shortcuts.capture_hint = Some(format!(
                            "{} is for typing. Add {} or Alt, or use a function key.",
                            b.text(&ctx),
                            if mac { "⌘, Ctrl" } else { "Ctrl" }
                        ));
                    } else {
                        let stolen = edit::add(&mut cfg.keybindings, c, b);
                        if !stolen.is_empty() {
                            let names: Vec<&str> = stolen.iter().map(|o| o.label()).collect();
                            toasts.info(format!("{} now runs {}; removed it from {}.", b.text(&ctx), c.label(), names.join(", ")));
                        }
                        self.shortcuts.capture = None;
                        self.shortcuts.capture_hint = None;
                    }
                }
            }
        }

        let km = Keymap::from_overrides(&cfg.keybindings);
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.shortcuts.filter).hint_text("Search commands or keys").desired_width(260.0))
                .accessible_name("Search shortcuts");
            let any_changed = !cfg.keybindings.is_empty();
            if ui.add_enabled(any_changed, egui::Button::new("Reset all")).on_hover_text("Go back to the default shortcuts").clicked() {
                cfg.keybindings.clear();
                self.shortcuts.capture = None;
            }
        });
        // Vim's keys are not part of this table: say so plainly.
        ui.add_space(8.0);
        egui::Frame::new().fill(p.accent_soft).corner_radius(6.0).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new("Vim keys are not changed here").strong());
            let text = if cfg.vim_mode {
                "This page sets the app's shortcuts only. Vim mode's keys (h j k l, w b e, d c y, :w, u, Ctrl+R, / n N and the rest) are fixed and can't be rebound. \
                 Vim mode is on, so in the editor the commands marked \"vim\" below use vim's key instead of the shortcut shown."
            } else {
                "This page sets the app's shortcuts only. Vim mode's keys (h j k l, w b e, d c y, :w, u, Ctrl+R, / n N and the rest) are fixed and can't be rebound. \
                 Vim mode is off; turn it on in Settings > Editor."
            };
            ui.label(egui::RichText::new(text).small());
        });
        ui.add_space(10.0);

        let filter = self.shortcuts.filter.to_lowercase();
        let mut action: Option<(Command, Option<Binding>, bool)> = None; // (command, binding to remove, reset)
        for group in GROUPS {
            let rows: Vec<Command> = Command::ALL
                .iter()
                .copied()
                .filter(|c| c.group() == group)
                .filter(|&c| {
                    filter.is_empty()
                        || c.label().to_lowercase().contains(&filter)
                        || km.get(c).iter().any(|b| b.text(&ctx).to_lowercase().contains(&filter) || b.to_config().to_lowercase().contains(&filter))
                })
                .collect();
            if rows.is_empty() {
                continue;
            }
            ui.label(egui::RichText::new(group).strong());
            ui.add_space(2.0);
            egui::Grid::new(("shortcut-grid", group)).num_columns(3).spacing([16.0, 6.0]).min_col_width(60.0).show(ui, |ui| {
                for c in rows {
                    ui.allocate_ui_with_layout(egui::vec2(250.0, 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_min_width(250.0);
                        ui.add(egui::Label::new(c.label()).truncate());
                        if cfg.vim_mode
                            && let Some(k) = vim_replacement(c)
                        {
                            ui.label(egui::RichText::new(format!("vim: {k}")).small().monospace().color(p.accent))
                                .on_hover_text(format!("In the editor with Vim mode on, use {k}. The shortcut still works elsewhere, where it applies."));
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for &b in km.get(c) {
                            let conflict = !km.conflicts(c, b).is_empty();
                            let text = egui::RichText::new(b.text(&ctx)).monospace().color(if conflict { p.error } else { p.text });
                            egui::Frame::new().fill(p.accent_soft).corner_radius(4.0).inner_margin(egui::Margin::symmetric(6, 2)).show(ui, |ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                let r = ui.label(text);
                                if conflict {
                                    let others: Vec<&str> = km.conflicts(c, b).iter().map(|o| o.label()).collect();
                                    r.on_hover_text(format!("Also used by {}", others.join(", ")));
                                }
                                let x = ui.add(egui::Button::new(egui::RichText::new("×").small()).frame(false)).on_hover_text("Remove this shortcut");
                                let x = x.accessible_name(format!("Remove {} from {}", b.text(&ctx), c.label()));
                                if x.clicked() {
                                    action = Some((c, Some(b), false));
                                }
                            });
                        }
                        if self.shortcuts.capture == Some(c) {
                            egui::Frame::new().stroke(egui::Stroke::new(1.0, p.accent)).corner_radius(4.0).inner_margin(egui::Margin::symmetric(6, 2)).show(ui, |ui| {
                                ui.label(egui::RichText::new("Press keys…").color(p.accent));
                            });
                            if ui.small_button("Cancel").clicked() {
                                self.shortcuts.capture = None;
                                self.shortcuts.capture_hint = None;
                            }
                        } else {
                            if km.get(c).is_empty() {
                                ui.label(egui::RichText::new("none").color(p.muted));
                            }
                            let add = ui.small_button("+").on_hover_text("Add a shortcut");
                            let add = add.accessible_name(format!("Add shortcut for {}", c.label()));
                            if add.clicked() {
                                self.shortcuts.capture = Some(c);
                                self.shortcuts.capture_hint = None;
                            }
                        }
                    });
                    if km.is_default(c) {
                        ui.label("");
                    } else {
                        let defaults: Vec<String> = c.defaults().iter().filter_map(|d| Binding::parse(d)).map(|b| b.text(&ctx)).collect();
                        let r = ui.small_button("Reset").on_hover_text(format!("Back to {}", defaults.join(", ")));
                        if r.accessible_name(format!("Reset {}", c.label())).clicked() {
                            action = Some((c, None, true));
                        }
                    }
                    ui.end_row();
                    if self.shortcuts.capture == Some(c)
                        && let Some(h) = &self.shortcuts.capture_hint
                    {
                        ui.label("");
                        ui.label(egui::RichText::new(h).small().color(p.error));
                        ui.end_row();
                    }
                }
            });
            ui.add_space(10.0);
        }
        match action {
            Some((c, Some(b), _)) => edit::remove(&mut cfg.keybindings, c, b),
            Some((c, None, true)) => edit::reset(&mut cfg.keybindings, c),
            _ => {}
        }

        ui.label(egui::RichText::new("Fixed").strong());
        ui.add_space(2.0);
        egui::Grid::new("fixed-shortcuts").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
            let cmd = if mac { "⌘" } else { "Ctrl" };
            for (k, v) in [
                (format!("{cmd}-click in the PDF"), "Jump to the source line"),
                (format!("{cmd} + scroll, or pinch"), "Zoom the PDF"),
                ("Up, Down, Tab, Enter, Esc".to_string(), "Choose, insert or dismiss a completion"),
                ("Delete, Esc".to_string(), "Delete or deselect on the whiteboard"),
            ] {
                ui.allocate_ui_with_layout(egui::vec2(250.0, 18.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_min_width(250.0);
                    ui.label(egui::RichText::new(k).monospace());
                });
                ui.label(v);
                ui.end_row();
            }
        });
    }
}

impl WsState {
    /// Settings > Snippets: the thesis's snippets, saved as they're edited.
    fn snippets_section(&mut self, ui: &mut egui::Ui) {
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

impl PrefsUi {
    /// The provider, its key and model, and what the key may still use.
    fn ai_section(&mut self, ui: &mut egui::Ui, cfg: &mut AppConfig) {
        use crate::ai::{self, Provider};
        let p = theme::current(ui);
        section_title(ui, "AI", "Optional help from AI models, through OpenRouter or Groq. Nothing is sent until you press an AI button.");
        let mut key_focused = false;
        let provider = cfg.ai.provider;
        egui::Grid::new("ai-settings").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
            ui.label("Provider");
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    for choice in Provider::ALL {
                        ui.radio_value(&mut cfg.ai.provider, choice, choice.name());
                    }
                });
                let about = match provider {
                    Provider::OpenRouter => "One key for many models, some of them free (with a daily limit).",
                    Provider::Groq => "Fast open models: a free plan with low limits, and a cheap pay-as-you-go plan.",
                };
                ui.label(egui::RichText::new(about).small().color(p.muted));
            });
            ui.end_row();

            ui.label(format!("{} API key", provider.name()));
            ui.vertical(|ui| {
                let saved = match provider {
                    Provider::OpenRouter => &mut cfg.ai.api_key,
                    Provider::Groq => &mut cfg.ai.groq_key,
                };
                ui.horizontal(|ui| {
                    let r = ui.add(egui::TextEdit::singleline(saved).password(!self.ai.show_key).hint_text(provider.key_hint()).desired_width(340.0));
                    key_focused = r.has_focus();
                    let eye = if self.ai.show_key { "Hide" } else { "Show" };
                    if ui.small_button(eye).clicked() {
                        self.ai.show_key = !self.ai.show_key;
                    }
                });
                let from_env = saved.trim().is_empty();
                // A key that can't work, said before anything is sent.
                if let Some(problem) = cfg.ai.key_for(provider).and_then(|k| ai::key_problem(provider, &k)) {
                    ui.add(egui::Label::new(egui::RichText::new(format!("⚠ {problem}")).small().color(p.warning)).wrap());
                }
                ui.horizontal(|ui| {
                    let site = provider.keys_url().trim_start_matches("https://").split('/').next().unwrap_or("");
                    ui.hyperlink_to(format!("Create a free key at {site}"), provider.keys_url());
                });
                let from_env = from_env && cfg.ai.key_for(provider).is_some();
                let env = provider.key_env();
                let note = if from_env {
                    format!("Using {env} from the environment.")
                } else {
                    format!("Saved as plain text in the preferences file (Help shows where). Or leave it empty and set {env}.")
                };
                ui.label(egui::RichText::new(note).small().color(p.muted));
            });
            ui.end_row();

            ui.label("");
            ui.vertical(|ui| {
                let access = cfg.ai.access();
                ui.horizontal(|ui| {
                    let busy = self.ai.test_job.is_some();
                    let test = ui
                        .add_enabled(access.is_some() && !busy, egui::Button::new("Test key"))
                        .on_hover_text("Send a one-word question with this key and model, to see that they work")
                        .on_disabled_hover_text("Add a key first");
                    if test.clicked()
                        && let Some(a) = access
                    {
                        self.ai.test(ui.ctx(), a, cfg.ai.model().to_string());
                    }
                    if busy {
                        ui.spinner();
                    }
                });
                match &self.ai.test_result {
                    Some(Ok(m)) => {
                        ui.label(egui::RichText::new(m).color(p.success));
                    }
                    Some(Err(e)) => error_text(ui, e),
                    None => {}
                }
            });
            ui.end_row();

            ui.label("Model");
            ui.vertical(|ui| {
                let (model, list, list_label) = match provider {
                    Provider::OpenRouter => (&mut cfg.ai.model, &self.ai.free_models, "Free models"),
                    Provider::Groq => (&mut cfg.ai.groq_model, &self.ai.groq_models, "Models"),
                };
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(model).hint_text(provider.default_model()).desired_width(340.0));
                    if !list.is_empty() {
                        egui::ComboBox::from_id_salt(("ai-models", provider.name())).selected_text(list_label).width(130.0).show_ui(ui, |ui| {
                            for m in list {
                                ui.selectable_value(model, m.clone(), m);
                            }
                        });
                    }
                });
                let note = match provider {
                    Provider::OpenRouter => format!(
                        "{} picks any free model that is available. Models ending in :free cost nothing but share the daily limit below.",
                        ai::DEFAULT_MODEL
                    ),
                    Provider::Groq => format!("{} is a good model for writing. The list shows the models your key can use.", ai::GROQ_DEFAULT_MODEL),
                };
                ui.label(egui::RichText::new(note).small().color(p.muted));
            });
            ui.end_row();
        });

        ui.add_space(18.0);
        if provider == Provider::Groq {
            self.groq_limits(ui, cfg, key_focused);
            return;
        }
        let key = cfg.ai.key();
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Usage and limits").strong());
            let busy = self.ai.account_job.is_some();
            if busy {
                ui.spinner();
            } else if ui.add_enabled(key.is_some(), egui::Button::new("↻ Check").small()).on_disabled_hover_text("Add a key first").clicked()
                && let Some(k) = key.clone()
            {
                self.ai.refresh(ui.ctx(), k);
            }
        });
        // Fetch once per key, when the key isn't being typed.
        if let Some(k) = &key
            && !key_focused
            && self.ai.checked_key.as_ref() != Some(k)
        {
            self.ai.refresh(ui.ctx(), k.clone());
        }
        if key.is_none() {
            self.ai.account = None;
            self.ai.checked_key = None;
        }
        match &self.ai.account {
            None if key.is_none() => {
                ui.weak("Add a key to see how many requests it has left.");
            }
            None => {}
            Some(Err(e)) => error_text(ui, e),
            Some(Ok(info)) => {
                let money = |v: Option<f64>| format!("${:.2}", v.unwrap_or(0.0));
                egui::Grid::new("ai-usage").num_columns(2).spacing([16.0, 6.0]).striped(true).show(ui, |ui| {
                    ui.weak("Free models today");
                    match &info.free_model_daily_requests {
                        Some(f) => {
                            let limit = f.limit.map_or(info.free_daily_limit(), |l| l as u32);
                            let used = f.used.unwrap_or(0.0) as u32;
                            let left = f.remaining.map_or(limit.saturating_sub(used), |r| r as u32);
                            ui.vertical(|ui| {
                                ui.label(format!("{used} of {limit} requests used, {left} left"));
                                ui.add(egui::ProgressBar::new(if limit == 0 { 1.0 } else { used as f32 / limit as f32 }).desired_width(260.0).desired_height(6.0));
                            });
                        }
                        None => {
                            ui.label(format!("Up to {} requests a day", info.free_daily_limit()));
                        }
                    }
                    ui.end_row();
                    ui.weak("Free models per minute");
                    ui.label(format!("Up to {} requests", ai::FREE_PER_MINUTE));
                    ui.end_row();
                    ui.weak("Account");
                    ui.label(match info.is_free_tier {
                        Some(true) => "Free tier (no credits bought)",
                        Some(false) => "Credits bought",
                        None => "Unknown",
                    });
                    ui.end_row();
                    ui.weak("Spent with this key");
                    ui.label(format!("{} today, {} this month, {} in total", money(info.usage_daily), money(info.usage_monthly), money(info.usage)));
                    ui.end_row();
                    ui.weak("Spending limit of the key");
                    ui.label(match info.limit {
                        None => "None".to_string(),
                        Some(l) => {
                            let reset = info.limit_reset.as_deref().map(|r| format!(", resets {r}")).unwrap_or_default();
                            format!("{} ({} left{reset})", money(Some(l)), money(info.limit_remaining))
                        }
                    });
                    ui.end_row();
                });
            }
        }
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(format!(
                "OpenRouter's limits on free models: {} requests a minute, and {} a day ({} a day once you've bought at least 10 credits). Each AI overview uses one request and is saved with the paper.",
                ai::FREE_PER_MINUTE,
                ai::FREE_PER_DAY,
                ai::FREE_PER_DAY_WITH_CREDITS
            ))
            .small()
            .color(p.muted),
        );
    }
}

/// An AI error: what happened, what to check, and the provider's own words.
fn error_text(ui: &mut egui::Ui, e: &str) {
    let p = theme::current(ui);
    let (main, details) = e.split_once("\n\nDetails: ").map_or((e, None), |(m, d)| (m, Some(d)));
    let mut lines = main.lines();
    ui.add(egui::Label::new(egui::RichText::new(lines.next().unwrap_or("")).color(p.error)).wrap());
    for l in lines.filter(|l| !l.trim().is_empty()) {
        ui.add(egui::Label::new(egui::RichText::new(l).small()).wrap());
    }
    if let Some(d) = details {
        ui.add(egui::Label::new(egui::RichText::new(format!("Details: {d}")).small().color(p.muted)).wrap());
    }
}

impl PrefsUi {
    /// Groq doesn't report a key's usage to apps: fetch the models the key
    /// can use, and point to Groq's own page for the limits.
    fn groq_limits(&mut self, ui: &mut egui::Ui, cfg: &AppConfig, key_focused: bool) {
        use crate::ai;
        let p = theme::current(ui);
        let key = cfg.ai.key();
        // Fetch once per key, when the key isn't being typed.
        if let Some(k) = &key
            && !key_focused
            && self.ai.groq_checked_key.as_ref() != Some(k)
        {
            self.ai.refresh_groq(ui.ctx(), k.clone());
        }
        if key.is_none() {
            self.ai.groq_models.clear();
            self.ai.groq_checked_key = None;
        }
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Usage and limits").strong());
            if self.ai.groq_models_job.is_some() {
                ui.spinner();
            }
        });
        if let Some(e) = &self.ai.groq_error
            && key.is_some()
        {
            error_text(ui, e);
            ui.add_space(4.0);
        } else if !self.ai.groq_models.is_empty() {
            ui.label(egui::RichText::new(format!("The key works: it can use {} models.", self.ai.groq_models.len())).color(p.success));
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Groq doesn't tell apps what a key has used. See your limits and usage at");
            ui.hyperlink_to("console.groq.com", ai::GROQ_LIMITS_URL);
        });
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(format!(
                "Each model has its own limits on requests and tokens a minute and a day, lower on the free plan. An AI overview sends at most {} characters of a paper to Groq, to stay within them.",
                ai::GROQ_MAX_PAPER_CHARS
            ))
            .small()
            .color(p.muted),
        );
    }
}

impl PrefsUi {
    /// Version, "Check for updates" and "Update and restart".
    fn updates_section(&mut self, ui: &mut egui::Ui) {
        use crate::update;
        let p = theme::current(ui);
        ui.label(egui::RichText::new("Updates").strong());
        ui.label(egui::RichText::new(format!("You have Spine {}.", update::CURRENT)).color(p.muted));
        if !update::available() {
            ui.label(
                egui::RichText::new(format!("This build can't update itself. Install Spine from {} to get updates.", update::SERVER))
                    .small()
                    .color(p.muted),
            );
            return;
        }
        ui.add_space(6.0);
        let busy = self.update.checking.is_some() || self.update.installing.is_some();
        ui.horizontal(|ui| {
            if ui.add_enabled(!busy, egui::Button::new("Check for updates")).clicked() {
                self.update.check(ui.ctx());
            }
            if self.update.checking.is_some() {
                ui.spinner();
            }
        });
        let found = self.update.found.clone();
        match found {
            None => {}
            Some(Err(e)) => {
                ui.colored_label(p.error, e);
            }
            Some(Ok(None)) => {
                ui.label("Spine is up to date.");
            }
            Some(Ok(Some(u))) => {
                let date = u.date.get(..10).unwrap_or_default();
                ui.label(format!("Spine {} is available{}.", u.version, if date.is_empty() { String::new() } else { format!(" (released {date})") }));
                if self.update.installing.is_some() {
                    let done = self.update.progress.load(std::sync::atomic::Ordering::Relaxed) as f32;
                    let total = u.asset.size.max(1) as f32;
                    ui.add(
                        egui::ProgressBar::new((done / total).min(1.0))
                            .desired_width(300.0)
                            .text(format!("Downloading… {:.0} of {:.0} MB", done / 1e6, total / 1e6)),
                    );
                } else if ui
                    .add(egui::Button::new("Update and restart"))
                    .on_hover_text("Saves your work, installs the new version in place and starts it.")
                    .clicked()
                {
                    self.update.install(ui.ctx(), u);
                }
            }
        }
        if let Some(e) = &self.update.install_error {
            ui.colored_label(p.error, e);
        }
    }
}

impl PrefsUi {
    /// Install or remove the `spine` shell command.
    fn command_section(&mut self, ui: &mut egui::Ui) {
        use crate::cli::Status;
        let p = theme::current(ui);
        self.cli.poll();
        ui.label(egui::RichText::new("Command line").strong());
        ui.label(egui::RichText::new("Open a project from a terminal: spine . opens the current folder, spine chapters/intro.tex opens that file in its project.").color(p.muted));
        ui.add_space(6.0);
        let busy = self.cli.job.is_some();
        let mut run = None;
        match self.cli.status.clone() {
            None => {}
            Some(Err(e)) => {
                ui.label(egui::RichText::new(e).small().color(p.muted));
            }
            Some(Ok(status)) => {
                match &status {
                    Status::NotInstalled => {}
                    Status::Installed(at) => {
                        ui.label(format!("Installed: {}", at.display()));
                    }
                    Status::Outdated(at) => {
                        ui.label(format!("Installed at {}, for an older copy of Spine.", at.display()));
                    }
                    Status::Foreign(at) => {
                        ui.colored_label(p.warning, format!("A different spine command is already at {}. Spine won't replace it.", at.display()));
                    }
                }
                ui.horizontal(|ui| {
                    let label = match status {
                        Status::Installed(_) => None,
                        Status::Outdated(_) => Some("Update the spine command"),
                        _ => Some("Install the spine command"),
                    };
                    if let Some(label) = label
                        && ui
                            .add_enabled(!busy && !matches!(status, Status::Foreign(_)), egui::Button::new(label))
                            .on_hover_text(if cfg!(target_os = "macos") { "If it has to go in /usr/local/bin, macOS asks for an administrator password." } else { "" })
                            .clicked()
                    {
                        run = Some(true);
                    }
                    if matches!(status, Status::Installed(_) | Status::Outdated(_)) && ui.add_enabled(!busy, egui::Button::new("Remove")).clicked() {
                        run = Some(false);
                    }
                    if busy {
                        ui.spinner();
                    }
                });
            }
        }
        if let Some(install) = run {
            self.cli.run(ui.ctx(), install);
        }
        match &self.cli.message {
            Some(Ok(m)) => {
                ui.label(m);
            }
            Some(Err(e)) => {
                ui.colored_label(p.error, e);
            }
            None => {}
        }
    }
}
