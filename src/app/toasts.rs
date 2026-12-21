//! Short messages in the corner of the window, also written to the log.

use std::time::{Duration, Instant};

pub struct Toast {
    pub text: String,
    pub error: bool,
    pub at: Instant,
}

#[derive(Default)]
pub struct Toasts(pub Vec<Toast>);

impl Toasts {
    // Every toast is also logged, so the messages the user saw are in the
    // log next to what led to them.
    #[track_caller]
    pub fn info(&mut self, s: impl Into<String>) {
        let text = s.into();
        log::info!("toast: {text} ({})", std::panic::Location::caller());
        self.0.push(Toast { text, error: false, at: Instant::now() });
    }
    #[track_caller]
    pub fn error(&mut self, s: impl Into<String>) {
        let text = s.into();
        log::error!("error toast: {text} ({})", std::panic::Location::caller());
        self.0.push(Toast { text, error: true, at: Instant::now() });
    }
    pub fn show(&mut self, ctx: &egui::Context) {
        self.0.retain(|t| t.at.elapsed() < Duration::from_secs(if t.error { 8 } else { 4 }));
        if self.0.is_empty() {
            return;
        }
        egui::Area::new(egui::Id::unique("toasts"))
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-16.0, -36.0))
            .order(egui::Order::Tooltip)
            .show(ctx, |ui| {
                let mut dismiss = None;
                for (i, t) in self.0.iter().enumerate() {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_max_width(420.0);
                        let color = if t.error { ui.visuals().error_fg_color } else { ui.visuals().text_color() };
                        if ui.add(egui::Label::new(egui::RichText::new(&t.text).color(color)).sense(egui::Sense::click())).clicked() {
                            dismiss = Some(i);
                        }
                    });
                }
                if let Some(i) = dismiss {
                    self.0.remove(i);
                }
            });
        ctx.request_repaint_after(Duration::from_millis(500));
    }
}
