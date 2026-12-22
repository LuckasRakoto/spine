//! Deleting a paper from the library: its PDF goes to the Trash / Recycle
//! Bin with it, after a confirmation the user can turn off. Undo brings both
//! back while the project is open.

use crate::app::WsState;
use crate::config::AppConfig;
use crate::library::{Library, Paper};
use std::path::{Path, PathBuf};

/// The PDF file to move to the Trash with paper `id`: the one it has
/// attached, if that file exists and no other paper uses it too.
pub fn pdf_to_trash(library: &Library, root: &Path, id: u64) -> Option<PathBuf> {
    let rel = library.get(id)?.pdf.as_deref()?;
    let shared = library.papers.iter().any(|p| p.id != id && p.pdf.as_deref() == Some(rel));
    let abs = root.join(rel);
    (!shared && abs.is_file()).then_some(abs)
}

/// A deleted paper, to bring it back.
pub(super) struct Deleted {
    pub paper: Paper,
    /// Its place in the library.
    index: usize,
    /// Its PDF, if that went to the Trash.
    pdf: Option<KeptPdf>,
}

/// A copy of a deleted PDF in the temporary folder, removed with this value:
/// macOS has no way to take a file back out of the Trash.
struct KeptPdf {
    dir: PathBuf,
    copy: PathBuf,
}

impl KeptPdf {
    fn keep(pdf: &Path) -> std::io::Result<Self> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!("spine-deleted-{}-{now}-{n}", std::process::id()));
        #[allow(unused_mut)]
        let mut new = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut new, 0o700);
        new.create(&dir)?;
        let kept = KeptPdf { copy: dir.join("paper.pdf"), dir };
        std::fs::copy(pdf, &kept.copy)?;
        Ok(kept)
    }

    /// Put the PDF back at `to`, or next to it if that name was taken since.
    fn put_back(&self, to: &Path) -> std::io::Result<PathBuf> {
        let (Some(dir), Some(name)) = (to.parent(), to.file_name()) else { return Err(std::io::ErrorKind::InvalidInput.into()) };
        std::fs::create_dir_all(dir)?;
        let to = crate::file_ops::free_name(dir, &name.to_string_lossy());
        std::fs::copy(&self.copy, &to)?;
        Ok(to)
    }
}

impl Drop for KeptPdf {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl WsState {
    /// Ask before deleting `lib_ui.confirm_delete`, unless the user said
    /// never to ask again; then delete it at once.
    pub(crate) fn delete_dialog(&mut self, ctx: &egui::Context, cfg: &mut AppConfig) {
        let Some(id) = self.lib_ui.confirm_delete else { return };
        let Some(p) = self.library.get(id) else {
            self.lib_ui.confirm_delete = None;
            return;
        };
        if !cfg.confirm_paper_delete {
            self.delete_paper(id);
            return;
        }
        let title = p.entry.display_title();
        let notes = !p.notes.trim().is_empty() || !p.annotations.is_empty();
        // The PDF's path in the project, if it goes to the Trash.
        let pdf = pdf_to_trash(&self.library, &self.ws.root, id).and(p.pdf.clone());
        let mut delete = false;
        let mut close = false;
        egui::Modal::new(egui::Id::unique("delete-paper")).show(ctx, |ui| {
            ui.label(format!("Delete “{title}” from the library?"));
            if notes {
                ui.colored_label(ui.visuals().warn_fg_color, "Its notes and annotations are deleted too.");
            }
            match &pdf {
                Some(rel) => ui.weak(format!("Its PDF, {rel}, is moved to the {}.", crate::file_ops::trash_name())),
                None => ui.weak("It has no PDF file to delete."),
            };
            let undo = crate::keymap::label(ctx, crate::keymap::Command::Undo);
            if !undo.is_empty() {
                ui.weak(format!("{undo} in the library brings it back, until you close the project."));
            }
            ui.checkbox(&mut self.lib_ui.never_confirm_delete, "Never show this again")
                .on_hover_text("Delete papers without asking. Turn asking back on in Settings > Personalization.");
            ui.horizontal(|ui| {
                delete = ui.button("Delete").clicked();
                close = ui.button("Cancel").clicked();
            });
        });
        if delete {
            if self.lib_ui.never_confirm_delete {
                cfg.confirm_paper_delete = false;
            }
            self.delete_paper(id);
        } else if close {
            self.lib_ui.confirm_delete = None;
        }
        if delete || close {
            self.lib_ui.never_confirm_delete = false;
        }
    }

    /// Move the paper's PDF to the Trash and take the paper out of the
    /// library. If the PDF can't be moved, the paper stays.
    fn delete_paper(&mut self, id: u64) {
        self.lib_ui.confirm_delete = None;
        if let Some(deleted) = self.remove_paper(id) {
            self.lib_ui.history.record_deleted(deleted);
        }
    }

    /// Delete the paper and return it, unless its PDF can't be moved.
    pub(super) fn remove_paper(&mut self, id: u64) -> Option<Deleted> {
        let index = self.library.papers.iter().position(|p| p.id == id)?;
        let pdf = pdf_to_trash(&self.library, &self.ws.root, id);
        if self.lib_ui.reader_loaded.as_ref().is_some_and(|(r, _)| *r == id) {
            // Let go of the file first (Windows won't move an open file).
            self.reader.close();
            self.lib_ui.reader_loaded = None;
        }
        let kept = pdf.as_ref().and_then(|abs| {
            KeptPdf::keep(abs).inspect_err(|e| log::warn!("no copy of {} to undo with: {e}", abs.display())).ok()
        });
        if let Some(abs) = &pdf
            && let Err(e) = crate::file_ops::trash(abs)
        {
            self.toasts.error(format!("{e}. The paper was kept in the library."));
            return None;
        }
        let paper = self.library.remove(id)?;
        if self.lib_ui.selected == Some(id) {
            self.lib_ui.selected = None;
        }
        self.mark_library_dirty();
        Some(Deleted { paper, index, pdf: kept })
    }

    /// Bring a deleted paper back, with its PDF, and show it.
    pub(super) fn restore_paper(&mut self, d: &Deleted) {
        let mut paper = d.paper.clone();
        // Its key may have been given to another paper since.
        paper.entry.key = crate::bibtex::unique_key(&paper.entry.key, |k| self.library.key_exists(k));
        let title = paper.entry.display_title();
        let mut missing = false;
        if let Some(rel) = paper.pdf.clone() {
            let abs = self.ws.root.join(&rel);
            match d.pdf.as_ref().map(|kept| kept.put_back(&abs)) {
                Some(Ok(at)) => paper.pdf = crate::fsutil::relative_to(&at, &self.ws.root).or(Some(rel)),
                Some(Err(e)) => {
                    log::warn!("putting back {} failed: {e}", abs.display());
                    missing = true;
                }
                None => missing = !abs.is_file(),
            }
        }
        let id = paper.id;
        self.library.papers.insert(d.index.min(self.library.papers.len()), paper);
        self.lib_ui.selected = Some(id);
        self.mark_library_dirty();
        if missing {
            self.toasts.error(format!("“{title}” is back in the library, but not its PDF. Look for it in the {}.", crate::file_ops::trash_name()));
        } else {
            self.toasts.info(format!("“{title}” is back in the library"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trashes_only_an_existing_pdf_no_other_paper_uses() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("papers")).unwrap();
        std::fs::write(root.join("papers/a.pdf"), b"%PDF").unwrap();
        std::fs::write(root.join("papers/shared.pdf"), b"%PDF").unwrap();
        let mut lib = Library::default();
        let mut add = |name: &str, pdf: Option<&str>| {
            let id = lib.add_floating(Path::new(name));
            lib.get_mut(id).unwrap().pdf = pdf.map(String::from);
            id
        };
        let a = add("a.pdf", Some("papers/a.pdf"));
        let gone = add("gone.pdf", Some("papers/gone.pdf"));
        let none = add("none.pdf", None);
        let s1 = add("s1.pdf", Some("papers/shared.pdf"));
        let s2 = add("s2.pdf", Some("papers/shared.pdf"));
        assert_eq!(pdf_to_trash(&lib, root, a), Some(root.join("papers/a.pdf")));
        assert_eq!(pdf_to_trash(&lib, root, gone), None, "the file is already gone");
        assert_eq!(pdf_to_trash(&lib, root, none), None);
        assert_eq!(pdf_to_trash(&lib, root, s1), None, "another paper still reads it");
        lib.remove(s2);
        assert_eq!(pdf_to_trash(&lib, root, s1), Some(root.join("papers/shared.pdf")));
    }
}
