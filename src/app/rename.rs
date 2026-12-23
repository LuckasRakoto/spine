//! Renaming a label or a citation key everywhere it's used: the dialog (F2,
//! or the editor's right-click menu) and the change itself, in open tabs, in
//! the project's other files and in the library.

use super::*;
use crate::file_edits::{self, FileEdit};
use crate::texscan::names::{self, NameKind};
use std::collections::{BTreeSet, HashMap, HashSet};

/// The files that can hold labels and citations.
const LATEX_EXTENSIONS: [&str; 7] = ["tex", "ltx", "tikz", "sty", "cls", "def", "bib"];

/// The new name being typed, over the editor.
pub struct RenameDialog {
    kind: NameKind,
    old: String,
    pub new: String,
    focus: bool,
    /// Closed, to rename (true) or not.
    done: Option<bool>,
    /// Where it's used: the file and how many times.
    places: Vec<(String, usize)>,
    /// It's the key of a paper in the library.
    in_library: bool,
    /// The names of this kind that exist (a `\label`, a paper…).
    defined: HashSet<String>,
    /// How many times each name is written in the project.
    used: HashMap<String, usize>,
}

impl NameKind {
    fn label(self) -> &'static str {
        match self {
            NameKind::Label => "label",
            NameKind::Cite => "citation key",
        }
    }
}

fn is_bib(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("bib"))
}

/// "3 places in 2 files".
fn places_text(places: usize, files: usize) -> String {
    let s = |n: usize| if n == 1 { "" } else { "s" };
    format!("{places} place{} in {files} file{}", s(places), s(files))
}

impl RenameDialog {
    /// Why the new name can't be used, if it can't.
    fn problem(&self) -> Option<String> {
        let new = self.new.trim();
        if new.is_empty() {
            return Some(format!("Type a {}.", self.kind.label()));
        }
        if new == self.old {
            return None;
        }
        let valid = match self.kind {
            NameKind::Label => !new.contains(['\\', '{', '}', '%', '#', '~', ',', '[', ']', '"', '\n']),
            NameKind::Cite => crate::bibtex::is_valid_key(new),
        };
        if !valid {
            return Some(match self.kind {
                NameKind::Label => "A label can't contain any of \\{}[]%#~,\"".into(),
                NameKind::Cite => "A citation key can't contain spaces or any of {}(),\"#%'=\\~".into(),
            });
        }
        // Something undefined can take the name of something that exists: it
        // was a typo. Otherwise two things would have the same name.
        (self.defined.contains(new) && self.defined.contains(&self.old)).then(|| match self.kind {
            NameKind::Label => format!("There is already a label “{new}”."),
            NameKind::Cite => format!("Another reference already uses the key “{new}”."),
        })
    }

    /// What else to know before renaming.
    fn note(&self) -> Option<String> {
        let new = self.new.trim();
        if new == self.old {
            return None;
        }
        if self.defined.contains(new) {
            return Some(format!("“{}” isn't defined anywhere, so these will point to the existing “{new}”.", self.old));
        }
        let n = self.used.get(new)?;
        Some(format!("“{new}” is already used {n}× without being defined: those will point here too."))
    }

    /// Some(true) to rename, Some(false) to close.
    fn show(&mut self, ctx: &egui::Context) -> Option<bool> {
        let mut done = None;
        let modal = egui::Modal::new(egui::Id::unique("rename-name")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.heading(format!("Rename {}", self.kind.label()));
            ui.add_space(4.0);
            let id = egui::Id::unique("rename-name-field");
            let mut out = egui::TextEdit::singleline(&mut self.new).id(id).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY).show(ui);
            if std::mem::take(&mut self.focus) {
                use egui::text::{CCursor, CCursorRange};
                out.response.request_focus();
                out.state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(self.new.chars().count()))));
                out.state.store(ui.ctx(), id);
            }
            let problem = self.problem();
            if let Some(p) = &problem {
                ui.colored_label(ui.visuals().error_fg_color, p);
            } else if let Some(n) = self.note() {
                ui.colored_label(ui.visuals().warn_fg_color, n);
            }
            ui.add_space(4.0);
            let total = self.places.iter().map(|(_, n)| n).sum();
            ui.weak(match (self.places.len(), self.in_library) {
                (0, _) => "Changes the paper in the library.".into(),
                (n, true) => format!("Changes the paper in the library, and {}:", places_text(total, n)),
                (n, false) => format!("Changes {}:", places_text(total, n)),
            });
            egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                for (file, n) in &self.places {
                    ui.small(format!("{file}  ×{n}"));
                }
            });
            ui.add_space(8.0);
            let enter = out.response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let ready = problem.is_none() && self.new.trim() != self.old;
            ui.horizontal(|ui| {
                if ui.add_enabled(ready, egui::Button::new("Rename")).clicked() || (enter && ready) {
                    done = Some(true);
                } else if enter {
                    out.response.request_focus();
                }
                if ui.button("Cancel").clicked() {
                    done = Some(false);
                }
            });
        });
        if done.is_none() && modal.should_close() {
            done = Some(false);
        }
        done
    }
}

impl WsState {
    /// Ask for the new name of the label or citation key at the cursor.
    pub fn open_rename(&mut self) {
        if self.rename.is_some() || self.cite_picker.is_some() {
            return;
        }
        let at = self.editor.active_doc().filter(|d| d.is_latex()).and_then(|d| {
            let u = names::name_at(&d.text, is_bib(&d.path), d.cursor)?;
            Some((u.kind, d.text[u.at].to_string()))
        });
        let Some((kind, old)) = at else {
            self.toasts.info("Put the cursor on a label or a citation key to rename it.");
            return;
        };
        let mut dialog = RenameDialog { kind, new: old.clone(), old, focus: true, done: None, places: Vec::new(), in_library: false, defined: HashSet::new(), used: HashMap::new() };
        for (path, text) in self.latex_files().0 {
            let mut n = 0;
            for u in names::names(&text, is_bib(&path)).into_iter().filter(|u| u.kind == kind) {
                let name = &text[u.at];
                n += usize::from(name == dialog.old);
                if u.defines {
                    dialog.defined.insert(name.to_string());
                }
                *dialog.used.entry(name.to_string()).or_default() += 1;
            }
            if n > 0 {
                dialog.places.push((self.ws.rel(&path), n));
            }
        }
        if kind == NameKind::Cite {
            dialog.defined.extend(self.library.papers.iter().map(|p| p.entry.key.clone()));
            dialog.in_library = self.library.key_exists(&dialog.old);
        }
        self.rename = Some(dialog);
    }

    pub(super) fn rename_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.rename else { return };
        let Some(rename) = dialog.done else {
            // Finished a frame later: until then egui keeps the keyboard
            // from everything under the dialog, the editor included.
            dialog.done = dialog.show(ctx);
            if dialog.done.is_some() {
                ctx.request_repaint();
            }
            return;
        };
        let Some(d) = self.rename.take() else { return };
        // The same names are there after, in the same order, but further on.
        let nth = self.editor.active_doc().and_then(|doc| {
            let bib = is_bib(&doc.path);
            let at = names::name_at(&doc.text, bib, doc.cursor)?;
            names::names(&doc.text, bib).into_iter().position(|u| u == at)
        });
        if rename {
            self.rename_everywhere(d.kind, &d.old, d.new.trim());
        }
        // Back to typing, at the end of the name.
        if let Some(doc) = self.editor.active_doc_mut() {
            let word = nth.and_then(|n| names::names(&doc.text, is_bib(&doc.path)).into_iter().nth(n)).map_or(doc.cursor..doc.cursor, |u| u.at);
            doc.caret_after(word);
        }
    }

    /// The project's LaTeX and BibTeX files with their text, unsaved edits
    /// included, and those that can't be read as text. The .bib made from
    /// the library isn't one of them: it follows the library.
    fn latex_files(&self) -> (Vec<(PathBuf, String)>, Vec<PathBuf>) {
        fn walk(nodes: &[FileNode], root: &Path, out: &mut BTreeSet<PathBuf>) {
            for n in nodes {
                if n.is_dir {
                    walk(&n.children, root, out);
                } else {
                    out.insert(root.join(&n.rel));
                }
            }
        }
        let mut paths = BTreeSet::new();
        walk(&self.ws.file_tree(), &self.ws.root, &mut paths);
        paths.extend(self.scan.files.iter().cloned());
        let generated = (self.library_locked.is_none() && self.library.has_references()).then(|| crate::fsutil::normalize(&self.ws.bib_path()));
        let (mut texts, mut unreadable) = (Vec::new(), Vec::new());
        for p in paths {
            let latex = p.extension().and_then(|e| e.to_str()).is_some_and(|e| LATEX_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()));
            if !latex || generated.as_ref() == Some(&crate::fsutil::normalize(&p)) {
                continue;
            }
            match self.editor.text_of(&p).map(String::from).map_or_else(|| std::fs::read_to_string(&p), Ok) {
                Ok(t) => texts.push((p, t)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => unreadable.push(p),
            }
        }
        (texts, unreadable)
    }

    /// Rename a label or citation key wherever it's used. The paper itself
    /// may already have its new key, when it was changed in the library.
    pub fn rename_everywhere(&mut self, kind: NameKind, old: &str, new: &str) {
        let (texts, unreadable) = self.latex_files();
        let mut places = 0;
        let mut edits = Vec::new();
        for (path, before) in texts {
            if let Some((after, n)) = names::rename(&before, is_bib(&path), kind, old, new) {
                places += n;
                edits.push(FileEdit { path, before, after });
            }
        }
        log::info!("rename {} {old} to {new}: {places} places in {} files", kind.label(), edits.len());
        // Tabs without unsaved edits are saved at once, like the files that
        // aren't open: the .bib gets its new key by itself too.
        let clean: Vec<PathBuf> = self.editor.docs.iter().filter(|d| !d.dirty).map(|d| d.path.clone()).collect();
        let outcome = file_edits::apply(&mut self.editor, edits);
        let files = outcome.done.len();
        for e in outcome.failed {
            self.toasts.error(e);
        }
        for d in self.editor.docs.iter_mut().filter(|d| d.dirty && clean.contains(&d.path)) {
            if let Err(e) = d.save() {
                self.toasts.error(e);
            }
        }
        for p in unreadable {
            // Not UTF-8: it can't be opened in the editor either.
            if std::fs::read(&p).is_ok_and(|b| b.windows(old.len()).any(|w| w == old.as_bytes())) {
                self.toasts.error(format!("{} isn't UTF-8 text, so “{old}” wasn't renamed in it.", self.ws.rel(&p)));
            }
        }
        if kind == NameKind::Cite {
            let mut changed = false;
            let taken = self.library.key_exists(new);
            for p in &mut self.library.papers {
                if p.entry.key == old && !taken {
                    p.entry.key = new.into();
                    p.touch();
                    changed = true;
                }
                changed |= names::rename_links(&mut p.entry, old, new);
            }
            if changed {
                self.mark_library_dirty();
            }
        }
        if places > 0 {
            self.toasts.info(format!("Renamed “{old}” to “{new}” in {}. To undo, rename it back.", places_text(places, files)));
        }
        self.rescan();
    }
}
