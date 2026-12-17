//! Settings: workspace files, compiler, editor and appearance.

use crate::app::WsState;
use crate::compiler::{self, Engine, TexFlavor, Toolchain};
use crate::config::AppConfig;

impl WsState {
    pub fn settings_view(&mut self, ui: &mut egui::Ui, cfg: &mut AppConfig) {
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.set_max_width(720.0);
                let before = self.ws.settings.clone();

                ui.heading("Thesis");
                egui::Grid::new("ws-settings").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                    ui.label("Folder");
                    ui.horizontal(|ui| {
                        ui.monospace(self.ws.root.display().to_string());
                        if ui.small_button("📂").clicked() {
                            let _ = crate::fsutil::open_external(&self.ws.root);
                        }
                    });
                    ui.end_row();
                    ui.label("Main file");
                    let tex_files: Vec<String> = collect_tex(&self.file_tree);
                    egui::ComboBox::from_id_salt("main-file").selected_text(&self.ws.settings.main_file).show_ui(ui, |ui| {
                        for f in tex_files {
                            ui.selectable_value(&mut self.ws.settings.main_file, f.clone(), f);
                        }
                    });
                    ui.end_row();
                    ui.label("Bibliography file");
                    ui.text_edit_singleline(&mut self.ws.settings.bib_file).on_hover_text("Generated from the library. Use \\bibliography{name-without-.bib} or \\addbibresource{name.bib}.");
                    ui.end_row();
                    ui.label("Papers folder");
                    ui.text_edit_singleline(&mut self.ws.settings.papers_dir);
                    ui.end_row();
                });

                ui.add_space(12.0);
                ui.heading("Compiler");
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
                        if ui.small_button("Choose…").clicked() {
                            if let Some(d) = rfd::FileDialog::new().pick_folder() {
                                c.custom_bin_dir = Some(d);
                            }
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
                    ui.label("");
                    ui.checkbox(&mut self.ws.settings.compile_on_save, "Compile when saving (⌘S)");
                    ui.end_row();
                    ui.label("Autosave");
                    ui.add(egui::Slider::new(&mut self.ws.settings.autosave_secs, 0..=300).suffix(" s").text("0 = off"));
                    ui.end_row();
                });
                match compiler::resolve(&self.ws.settings.compile, &self.toolchain) {
                    Ok(p) => ui.colored_label(egui::Color32::from_rgb(90, 190, 110), format!("✔ Will use {}", p.describe())),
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

                ui.add_space(12.0);
                ui.heading("Editor & appearance");
                egui::Grid::new("app-settings").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                    ui.label("Theme");
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut cfg.dark_mode, true, "🌙 Dark");
                        ui.selectable_value(&mut cfg.dark_mode, false, "☀ Light");
                    });
                    ui.end_row();
                    ui.label("Editor font size");
                    ui.add(egui::Slider::new(&mut cfg.editor_font_size, 9.0..=28.0));
                    ui.end_row();
                    ui.label("Interface zoom");
                    ui.add(egui::Slider::new(&mut cfg.ui_zoom, 0.7..=2.0));
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut cfg.word_wrap, "Wrap long lines");
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut cfg.show_line_numbers, "Show line numbers");
                    ui.end_row();
                });

                ui.add_space(12.0);
                ui.heading("Keyboard shortcuts");
                egui::Grid::new("shortcuts").num_columns(2).spacing([24.0, 4.0]).show(ui, |ui| {
                    for (k, v) in [
                        ("⌘S", "Save all"),
                        ("⌘B / ⌘Enter", "Compile"),
                        ("⌘J", "Show cursor position in PDF"),
                        ("⌘-click in PDF", "Jump to source"),
                        ("⌘F, ⌘G, Shift+⌘G", "Find, next, previous"),
                        ("⌘/", "Toggle comment"),
                        ("Shift+⌘C", "Insert citation"),
                        ("Shift+⌘N", "Add paper"),
                        ("⌘1 / ⌘2", "Write / Library"),
                        ("⌘W", "Close tab"),
                        ("⌘ + scroll / pinch", "Zoom PDF"),
                    ] {
                        ui.monospace(k);
                        ui.label(v);
                        ui.end_row();
                    }
                });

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
