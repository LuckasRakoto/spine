//! Closing the window: asking about unsaved files, quitting, and restarting
//! into an update.

use super::*;

impl ThesisApp {
    pub(super) fn handle_close_request(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close {
            if self.ws.as_ref().is_some_and(|w| w.has_unsaved()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.close_dialog = true;
            } else {
                self.shutdown();
            }
        }
        if !self.close_dialog {
            return;
        }
        egui::Modal::new(egui::Id::unique("quit-dialog")).show(ctx, |ui| {
            ui.label("You have unsaved changes.");
            ui.horizontal(|ui| {
                if ui.button("Save all and quit").clicked() {
                    if let Some(ws) = &mut self.ws {
                        ws.save_all();
                    }
                    self.quit(ctx);
                }
                if ui.button("Quit without saving").clicked() {
                    self.quit(ctx);
                }
                if ui.button("Cancel").clicked() {
                    self.close_dialog = false;
                }
            });
        });
    }

    pub(super) fn quit(&mut self, ctx: &egui::Context) {
        self.shutdown();
        self.allow_close = true;
        self.close_dialog = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    #[cfg(test)]
    pub fn shutdown_for_test(&mut self) {
        self.shutdown();
    }

    pub(super) fn shutdown(&mut self) {
        log::info!("shutting down");
        if let Some(ws) = &mut self.ws {
            ws.cancel_compile();
            ws.save_library_now();
            if let Err(e) = ws.ws.save_settings() {
                log::error!("could not save the project settings: {e}");
            }
        }
        self.save_config();
    }
}

/// Start the updated app and close this one.
pub(super) fn restart_into(ctx: &egui::Context, prefs: &mut crate::settings_view::PrefsUi, target: &crate::update::Target) {
    match crate::update::relaunch(target) {
        Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        Err(e) => prefs.update.install_error = Some(format!("The update is installed: quit and reopen Spine to use it. ({e})")),
    }
}
