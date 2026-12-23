//! Settings that belong to the app: updates, the spine command, help and logs.

use super::*;

impl PrefsUi {
    /// Settings > Help. `thesis` is the open thesis's settings folder;
    /// without one there is no tour. True when "Take the tour" is clicked.
    pub(super) fn help_section(&mut self, ui: &mut egui::Ui, thesis: Option<&std::path::Path>) -> bool {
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
                if ui.add_enabled(open.as_ref().is_some_and(|d| d.exists()), egui::Button::new(crate::file_ops::reveal_label()).small()).clicked()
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
    pub(super) fn logs_section(ui: &mut egui::Ui) {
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

    /// Version, "Check for updates" and "Update and restart".
    pub(super) fn updates_section(&mut self, ui: &mut egui::Ui) {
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

    /// Install or remove the `spine` shell command.
    pub(super) fn command_section(&mut self, ui: &mut egui::Ui) {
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
