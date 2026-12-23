//! Windows over the project: the tour, the citation picker, closing an
//! unsaved tab, dropped files and imports, and the new-entry form.

use super::*;

impl WsState {
    /// Remember where a part of the interface is drawn, for the tour.
    pub fn anchor(&mut self, anchor: Anchor, rect: egui::Rect) {
        self.anchors.insert(anchor, rect);
    }

    pub fn start_tour(&mut self) {
        self.tour = Some(crate::tour::Tour::default());
        self.apply_tour_step();
    }

    /// Show what the current tour step talks about.
    pub(super) fn apply_tour_step(&mut self) {
        let Some(t) = &self.tour else { return };
        let step = t.current();
        if let Some(v) = step.view {
            self.view = v;
        }
        match step.anchor {
            Some(Anchor::Files) => self.show_files = true,
            Some(Anchor::Preview) => self.show_preview = true,
            Some(Anchor::PaperDetails) if self.lib_ui.selected.is_none() => {
                self.lib_ui.selected = self.library.papers.first().map(|p| p.id);
                self.lib_ui.tab = Default::default();
            }
            _ => {}
        }
    }

    pub(super) fn run_tour(&mut self, ctx: &egui::Context, cfg: &mut AppConfig) {
        if self.tour.is_none() && !cfg.tour_seen && self.form.is_none() {
            self.start_tour();
        }
        let Some(tour) = &mut self.tour else { return };
        match crate::tour::show(ctx, tour, &self.anchors) {
            Some(crate::tour::TourEvent::Moved) => self.apply_tour_step(),
            Some(crate::tour::TourEvent::Finished | crate::tour::TourEvent::Skipped) => {
                self.tour = None;
                cfg.tour_seen = true;
            }
            None => {}
        }
    }

    pub(super) fn cite_picker(&mut self, ctx: &egui::Context) {
        let Some(query) = &mut self.cite_picker else { return };
        let mut insert = None;
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("cite-picker")).show(ctx, |ui| {
            ui.set_width(560.0);
            ui.heading("Insert citation");
            let r = ui.add(egui::TextEdit::singleline(query).hint_text("Search title, author, key, tag…").desired_width(f32::INFINITY));
            r.request_focus();
            let matches: Vec<&crate::library::Paper> = self.library.papers.iter().filter(|p| p.matches(query)).take(30).collect();
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                for p in &matches {
                    let text = format!("{}  —  {} {}  ·  {}", p.entry.key, p.entry.display_authors(), p.entry.get("year"), p.entry.display_title());
                    if ui.selectable_label(false, text).clicked() {
                        insert = Some(p.entry.key.clone());
                    }
                }
                if matches.is_empty() {
                    ui.weak(crate::keymap::fill(ui.ctx(), "No papers match. Add papers in the Library ({key:view-library})."));
                }
            });
            if ui.input(|i| i.key_pressed(Key::Enter)) {
                insert = matches.first().map(|p| p.entry.key.clone());
            }
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    close = true;
                }
                ui.weak("Enter inserts the first match");
            });
        });
        if modal.should_close() {
            close = true;
        }
        if let Some(key) = insert {
            self.editor.insert_at_cursor(&format!("\\cite{{{key}}}"));
            close = true;
        }
        if close {
            self.cite_picker = None;
        }
    }

    pub(super) fn close_tab_dialog(&mut self, ctx: &egui::Context) {
        let Some(idx) = self.editor.confirm_close else { return };
        let name = self.editor.docs.get(idx).map(|d| d.rel.clone()).unwrap_or_default();
        egui::Modal::new(egui::Id::unique("confirm-close-tab")).show(ctx, |ui| {
            ui.label(format!("“{name}” has unsaved changes."));
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    if let Some(d) = self.editor.docs.get_mut(idx)
                        && let Err(e) = d.save() {
                            self.toasts.error(e);
                        }
                    self.editor.close(idx);
                    self.editor.confirm_close = None;
                }
                if ui.button("Discard").clicked() {
                    self.editor.close(idx);
                    self.editor.confirm_close = None;
                }
                if ui.button("Cancel").clicked() {
                    self.editor.confirm_close = None;
                }
            });
        });
    }

    pub(super) fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        let mut pdfs = Vec::new();
        let mut images = Vec::new();
        for path in dropped {
            let ext = path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase());
            match ext.as_deref() {
                Some("pdf") => pdfs.push(path),
                Some(_) if crate::figures::is_image(&path) => images.push(path),
                Some("bib") => self.import_bib_file(&path),
                Some(_) if crate::workspace::is_text_file(&path) => self.open_file(&path, None),
                _ => self.toasts.info(format!("Don't know what to do with {}", path.display())),
            }
        }
        if !pdfs.is_empty() {
            self.add_pdfs(&pdfs);
        }
        if !images.is_empty() {
            self.add_image_files(&images);
        }
    }

    /// Add PDFs to the library for reading, without making them references:
    /// they stay out of the .bib until added there or cited.
    pub fn add_pdfs(&mut self, pdfs: &[PathBuf]) {
        let mut added = 0;
        for path in pdfs {
            let id = self.library.add_floating(path);
            let key = self.library.get(id).map(|p| p.entry.key.clone()).unwrap_or_default();
            match crate::library::import_pdf(&self.ws.root, &self.ws.papers_dir(), &key, path) {
                Ok(rel) => {
                    if let Some(p) = self.library.get_mut(id) {
                        p.pdf = Some(rel);
                    }
                    self.lib_ui.selected = Some(id);
                    added += 1;
                }
                Err(e) => {
                    self.library.remove(id);
                    self.toasts.error(e);
                }
            }
        }
        if added == 0 {
            return;
        }
        self.view = View::Library;
        self.mark_library_dirty();
        let what = if added == 1 { "1 PDF".to_string() } else { format!("{added} PDFs") };
        self.toasts.info(format!("Added {what} to the library for reading, not to the .bib. Citing one adds it there, or use Add to .bib."));
    }

    pub fn import_bib_file(&mut self, path: &Path) {
        match std::fs::read_to_string(path) {
            Ok(src) => {
                let s = self.library.import_bibtex(&src);
                let mut msg = format!("Imported {} entr{}", s.added, if s.added == 1 { "y" } else { "ies" });
                if !s.skipped_duplicates.is_empty() {
                    msg.push_str(&format!(", skipped {} already in the library", s.skipped_duplicates.len()));
                }
                if !s.errors.is_empty() {
                    msg.push_str(&format!(", {} could not be parsed", s.errors.len()));
                }
                self.toasts.info(msg);
                self.mark_library_dirty();
            }
            Err(e) => self.toasts.error(format!("{}: {e}", path.display())),
        }
    }

    /// An update was installed: save everything, start the new version and
    /// quit. If saving fails, stay open so nothing is lost.
    pub(super) fn finish_update(&mut self, ctx: &egui::Context) {
        let Some(target) = self.prefs.update.ready.take() else { return };
        if !self.save_all() {
            self.prefs.update.install_error = Some("The update is installed, but some files couldn't be saved. Save them, then quit and reopen Spine.".into());
            return;
        }
        self.save_library_now();
        restart_into(ctx, &mut self.prefs, &target);
    }

    pub(super) fn save_form(&mut self, form: BibForm) {
        let tags = form.tags();
        let id = match form.mode {
            crate::bibform::FormMode::New => {
                let id = self.library.add(form.entry.clone());
                self.toasts.info(format!("Added {}", form.entry.key));
                id
            }
            crate::bibform::FormMode::Edit(id) => {
                let mut old_key = None;
                if let Some(p) = self.library.get_mut(id) {
                    if p.entry.key != form.entry.key {
                        old_key = Some(p.entry.key.clone());
                    }
                    p.entry = form.entry.clone();
                    if form.to_bib {
                        p.floating = false;
                        self.toasts.info(format!("{} is in the .bib now: cite it with \\cite{{{}}}", form.entry.key, form.entry.key));
                    }
                    p.touch();
                }
                if let Some(old) = old_key {
                    self.rename_everywhere(crate::texscan::names::NameKind::Cite, &old, &form.entry.key);
                }
                id
            }
        };
        if let Some(p) = self.library.get_mut(id) {
            p.tags = tags;
        }
        if let Some(src) = &form.pdf_source {
            match crate::library::import_pdf(&self.ws.root, &self.ws.papers_dir(), &form.entry.key, src) {
                Ok(rel) => {
                    if let Some(p) = self.library.get_mut(id) {
                        p.pdf = Some(rel);
                        p.page_count = None;
                    }
                }
                Err(e) => self.toasts.error(e),
            }
        }
        self.lib_ui.selected = Some(id);
        self.mark_library_dirty();
    }
}
