//! Deleting a paper from the library: its PDF goes to the Trash / Recycle
//! Bin with it, after a confirmation the user can turn off.

use crate::app::WsState;
use crate::config::AppConfig;
use crate::library::Library;
use std::path::{Path, PathBuf};

/// The PDF file to move to the Trash with paper `id`: the one it has
/// attached, if that file exists and no other paper uses it too.
pub fn pdf_to_trash(library: &Library, root: &Path, id: u64) -> Option<PathBuf> {
    let rel = library.get(id)?.pdf.as_deref()?;
    let shared = library.papers.iter().any(|p| p.id != id && p.pdf.as_deref() == Some(rel));
    let abs = root.join(rel);
    (!shared && abs.is_file()).then_some(abs)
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
                ui.colored_label(ui.visuals().warn_fg_color, "Its notes and annotations will be lost.");
            }
            match &pdf {
                Some(rel) => ui.weak(format!("Its PDF, {rel}, is moved to the {}.", crate::file_ops::trash_name())),
                None => ui.weak("It has no PDF file to delete."),
            };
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
    pub(crate) fn delete_paper(&mut self, id: u64) {
        self.lib_ui.confirm_delete = None;
        let pdf = pdf_to_trash(&self.library, &self.ws.root, id);
        if self.lib_ui.reader_loaded.as_ref().is_some_and(|(r, _)| *r == id) {
            // Let go of the file first (Windows won't move an open file).
            self.reader.close();
            self.lib_ui.reader_loaded = None;
        }
        if let Some(abs) = &pdf
            && let Err(e) = crate::file_ops::trash(abs)
        {
            self.toasts.error(format!("{e}. The paper was kept in the library."));
            return;
        }
        self.library.remove(id);
        if self.lib_ui.selected == Some(id) {
            self.lib_ui.selected = None;
        }
        self.mark_library_dirty();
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
