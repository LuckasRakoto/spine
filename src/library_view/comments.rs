//! The overview's list of the comments saved in the paper's PDF by other
//! apps, read in the background.

use super::rgb;
use crate::app::WsState;
use crate::pdfview::{Comment, comments_in, show_remark};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant, SystemTime};

/// How often to check whether the PDF was saved again by another app.
const CHECK_EVERY: Duration = Duration::from_secs(2);

/// The comments of the PDF shown last.
#[derive(Default)]
pub struct PdfComments {
    path: PathBuf,
    modified: Option<SystemTime>,
    checked: Option<Instant>,
    reading: Option<Receiver<Vec<Comment>>>,
    list: Vec<Comment>,
}

impl PdfComments {
    /// Reads the comments of `path` if they aren't the ones read last.
    /// Returns whether the PDF changed on disk since then.
    fn poll(&mut self, ctx: &egui::Context, path: &Path) -> bool {
        let other = self.path != path;
        let mut changed = false;
        if other || self.checked.is_none_or(|t| t.elapsed() > CHECK_EVERY) {
            self.checked = Some(Instant::now());
            let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
            changed = !other && modified != self.modified;
            if other {
                self.list.clear();
                self.path = path.to_path_buf();
            }
            if other || changed {
                self.modified = modified;
                self.start(ctx);
            }
        }
        if let Some(rx) = &self.reading {
            match rx.try_recv() {
                Ok(list) => (self.list, self.reading) = (list, None),
                Err(TryRecvError::Disconnected) => self.reading = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        changed
    }

    fn start(&mut self, ctx: &egui::Context) {
        let (tx, rx) = channel();
        let (ctx, path) = (ctx.clone(), self.path.clone());
        std::thread::spawn(move || {
            let list = comments_in(&path).unwrap_or_else(|e| {
                log::warn!("could not read the comments of {}: {e}", path.display());
                Vec::new()
            });
            let _ = tx.send(list);
            ctx.request_repaint();
        });
        self.reading = Some(rx);
    }

    /// The list, if there are any. Returns the one to show in the reader.
    pub(super) fn show(&self, ui: &mut egui::Ui) -> Option<(usize, Comment)> {
        if self.list.is_empty() {
            return None;
        }
        let mut open = None;
        ui.add_space(6.0);
        ui.strong(format!("💬 Comments in the PDF ({})", self.list.len())).on_hover_text("Made in another app, such as Acrobat or Preview. Spine shows them but doesn't change them");
        for (i, c) in self.list.iter().enumerate() {
            ui.push_id(("pdf-comment", i), |ui| {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 18.0), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 2.0, rgb(c.color));
                    if ui.link(format!("p. {}", c.page + 1)).on_hover_text("Show in the reader").clicked() {
                        open = Some((i, c.clone()));
                    }
                    ui.weak(c.kind);
                });
                ui.indent("text", |ui| {
                    show_remark(ui, &c.remark);
                    for reply in &c.replies {
                        ui.indent("reply", |ui| show_remark(ui, reply));
                    }
                });
            });
        }
        open
    }
}

impl WsState {
    /// Keeps the comments in step with the paper's PDF.
    pub(super) fn poll_pdf_comments(&mut self, ctx: &egui::Context, id: u64) {
        let Some(pdf) = self.library.get(id).and_then(|p| p.pdf.as_deref()) else {
            self.lib_ui.comments = PdfComments::default();
            return;
        };
        if self.lib_ui.comments.poll(ctx, &self.ws.root.join(pdf)) {
            // The reader has the pages of the old file.
            self.lib_ui.reader_loaded = None;
        }
    }

    pub(super) fn open_pdf_comment(&mut self, id: u64, nth: usize, comment: &Comment) {
        self.lib_ui.tab = super::PaperTab::Reader;
        self.ensure_reader_loaded(id);
        self.reader.open_comment(nth, comment);
    }
}
