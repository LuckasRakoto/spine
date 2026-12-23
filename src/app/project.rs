//! The open project's state kept up to date: the scan for labels and
//! citations, completions, the file tree, the library and its AI overviews,
//! and the work done each frame (autosave, background jobs).

use super::*;

impl WsState {
    /// Make the .bib match the library. A hand-written .bib found next to an
    /// empty library is imported first (and backed up) rather than replaced.
    pub(super) fn sync_bib_on_open(&mut self) {
        if self.library_locked.is_some() {
            return;
        }
        let bib = self.ws.bib_path();
        let existing = std::fs::read_to_string(&bib).unwrap_or_default();
        let foreign = !existing.trim().is_empty() && !crate::library::is_generated_bib(&existing);
        // Papers only kept for reading don't count: they aren't in the .bib.
        if foreign && !self.library.has_references() {
            let s = self.library.import_bibtex(&existing);
            if s.added > 0 {
                self.toasts.info(format!(
                    "Imported {} entries from {} into the library (original kept as {}.bak)",
                    s.added, self.ws.settings.bib_file, self.ws.settings.bib_file
                ));
                self.save_library_now();
            }
            return;
        }
        if (self.library.has_references() || crate::library::is_generated_bib(&existing))
            && let Err(e) = self.library.export_bib(&bib) {
                self.toasts.error(e);
            }
    }

    /// Ask the AI for an overview of a paper's PDF, unless it has one already.
    pub fn start_ai_overview(&mut self, ctx: &egui::Context, id: u64) {
        if self.ai_overview_job.is_some() {
            return;
        }
        let Some(access) = self.ai.access() else {
            self.toasts.error(format!("Add a {} API key in Settings > AI first.", self.ai.provider.name()));
            return;
        };
        let Some(p) = self.library.get(id) else { return };
        let Some(rel) = p.pdf.as_ref().filter(|_| p.ai_overview.is_none()) else { return };
        let pdf = self.ws.root.join(rel);
        let plain = |f: &str| crate::bibtex::latex_to_plain(p.entry.get(f));
        let meta = crate::ai::PaperMeta {
            title: crate::bibtex::latex_to_plain(&p.entry.display_title()),
            authors: plain("author").replace(" and ", "; "),
            year: plain("year"),
            abstract_: plain("abstract"),
        };
        let model = self.ai.model().to_string();
        log::info!("AI overview for paper {id} with {model} ({})", pdf.display());
        let job = crate::ai::Job::spawn(ctx, move || crate::ai::write_overview(&access, &model, &meta, &pdf));
        self.ai_overview_job = Some((id, job));
    }

    pub(super) fn poll_ai(&mut self) {
        self.prefs.poll();
        if self.assistant.poll() {
            // The usage shown in Settings is out of date now.
            self.prefs.ai.checked_key = None;
        }
        if std::mem::take(&mut self.assistant.chats_changed) {
            self.save_chats();
        }
        let Some((id, job)) = &self.ai_overview_job else { return };
        let id = *id;
        let Some(result) = job.poll() else { return };
        self.ai_overview_job = None;
        // The usage shown in Settings is out of date now.
        self.prefs.ai.checked_key = None;
        match result {
            Ok(overview) => {
                let Some(p) = self.library.get_mut(id) else { return };
                p.ai_overview = Some(overview);
                p.touch();
                self.mark_library_dirty();
                self.toasts.info("AI overview written");
            }
            Err(e) => self.toasts.error(format!("No AI overview: {e}")),
        }
    }

    /// Keep the project's papers, whiteboards, work log and dictionary in
    /// git, whatever its .gitignore says.
    pub fn keep_tracked(&self) {
        let words = crate::spell::ProjectWords::path(&self.ws.root);
        self.git.keep_tracked(self.ws.papers_dir(), [self.whiteboards_path(), self.worklog_path(), words]);
    }

    /// The user changed the library.
    pub fn mark_library_dirty(&mut self) {
        self.log_work();
        self.library_changed();
    }

    /// The library is different, by the user or not: save it.
    pub fn library_changed(&mut self) {
        self.library_dirty = Some(Instant::now());
        self.completions_stale = true;
    }

    /// Save the library JSON and regenerate the .bib file.
    pub fn save_library_now(&mut self) {
        self.settle_inline_edit();
        self.write_library();
    }

    /// The same, leaving a detail that is being edited open.
    fn write_library(&mut self) {
        self.save_boards_now();
        self.save_graph_now();
        self.save_worklog_now();
        self.library_dirty = None;
        if self.library_locked.is_some() {
            return;
        }
        if let Err(e) = self.library.save(&self.ws.library_path()) {
            self.toasts.error(format!("Saving library failed: {e}"));
        }
        // The papers folder may have just been made, or moved in Settings.
        self.keep_tracked();
        match self.library.export_bib(&self.ws.bib_path()) {
            Ok(_) => {}
            Err(e) => self.toasts.error(format!("Writing {} failed: {e}", self.ws.settings.bib_file)),
        }
    }

    pub fn request_scan(&mut self) {
        if self.scan_requested.is_none() {
            self.scan_requested = Some(Instant::now());
        }
    }

    pub(super) fn rescan(&mut self) {
        let editor = &self.editor;
        let read = |p: &Path| editor.text_of(p).map(String::from).or_else(|| std::fs::read_to_string(p).ok());
        let root = self.ws.root.join(self.root_file());
        let languages = read(&root).map(|t| crate::spell::Languages::of_document(&t)).unwrap_or_default();
        self.scan = texscan::scan_document(&self.ws.root, &root, &read);
        self.editor.spelling.document = languages;
        self.scanned_root = self.root_file();
        self.scan_requested = None;
        self.last_scan = Instant::now();
        self.completions_stale = true;
        // A paper kept only for reading that the thesis now cites goes in the
        // .bib, so the citation works.
        let citations = &self.scan.citations;
        let keys = self.library.bring_cited_into_bib(|k| citations.contains_key(k));
        if !keys.is_empty() {
            self.library_changed();
            let what = if keys.len() == 1 { keys[0].clone() } else { format!("{} papers", keys.len()) };
            self.toasts.info(format!("{what} is cited, so it's now in the .bib. Check its details in the Library."));
        }
    }

    pub(super) fn rebuild_completions(&mut self) {
        let mut cite: Vec<(String, String)> = self
            .library
            .papers
            .iter()
            .map(|p| {
                let e = &p.entry;
                (e.key.clone(), format!("{} {} — {}", e.display_authors(), e.get("year"), e.display_title()))
            })
            .collect();
        cite.sort_by_key(|a| a.0.to_lowercase());
        let labels = self
            .scan
            .labels
            .iter()
            .map(|(l, f, n)| (l.clone(), format!("{}:{n}", self.ws.rel(f))))
            .collect();
        // Commands and environments: LaTeX's, the imported packages' and the
        // project's own definitions.
        let imported = self.scan.packages.iter().map(String::as_str);
        let mut commands = crate::packages::commands_for(imported.clone());
        for (name, args) in &self.scan.macros {
            let body: String = std::iter::once(name.clone()).chain((1..=*args).map(|i| format!("{{${i}}}"))).collect();
            let signature = crate::packages::signature(&body);
            if !commands.iter().any(|c| c.signature == signature) {
                commands.push(crate::packages::Command { name: name.clone(), body, signature, detail: "defined in the project".into() });
            }
        }
        commands.sort_by_key(|c| c.name.to_lowercase());
        let mut environments: Vec<(String, String)> = crate::editor::COMMON_ENVIRONMENTS.iter().map(|e| (e.to_string(), String::new())).collect();
        let extra = crate::packages::environments_for(imported)
            .into_iter()
            .chain(self.scan.environments.iter().map(|e| (e.clone(), "defined in the project".to_string())));
        for (env, from) in extra {
            match environments.iter_mut().find(|(e, _)| *e == env) {
                Some(known) if known.1.is_empty() => known.1 = from,
                Some(_) => {}
                None => environments.push((env, from)),
            }
        }
        let packages = crate::packages::all_packages();
        self.completions = Completions { cite, labels, commands, environments, packages };
        self.completions_stale = false;
    }

    pub fn refresh_tree(&mut self) {
        self.file_tree = self.ws.file_tree();
        self.last_tree_refresh = Instant::now();
    }

    pub fn open_file(&mut self, path: &Path, line: Option<usize>) {
        let rel = self.ws.rel(path);
        let r = match line {
            Some(l) => self.editor.open_at(path, rel, l),
            None => self.editor.open(path, rel).map(|_| ()),
        };
        if let Err(e) = r {
            self.toasts.error(e);
        }
        self.view = View::Write;
    }

    /// Resolve a path printed by TeX (e.g. `./chapters/x.tex`) against the root.
    pub fn resolve_source(&self, file: &str) -> PathBuf {
        let p = Path::new(file);
        if p.is_absolute() { p.to_path_buf() } else { crate::fsutil::normalize(&self.ws.root.join(p)) }
    }

    /// Background housekeeping, called once per frame.
    pub(super) fn tick(&mut self, ctx: &egui::Context) {
        self.poll_compile();
        if self.compile_queued && self.job.is_none() {
            self.compile(ctx);
        }
        self.poll_git(ctx);
        self.poll_ai();
        // With "Open file", switching tabs can change what the outline is of.
        if self.ws.settings.compile_open_file && self.scan_requested.is_none() && self.root_file() != self.scanned_root {
            self.request_scan();
        }
        self.tick_boards(ctx);
        self.tick_graph(ctx);
        self.tick_calendar(ctx);
        self.settle_hidden_inline_edit();
        let now = Instant::now();
        // Autosave editor buffers.
        let secs = self.autosave_secs;
        if secs > 0 {
            let due = self.editor.docs.iter().any(|d| d.dirty && d.last_edit.is_some_and(|t| now - t > Duration::from_secs(secs as u64)));
            if due {
                log::debug!("autosave");
                for e in self.editor.save_all() {
                    self.toasts.error(e);
                }
            }
        }
        if let Some(t) = self.library_dirty
            && now - t > Duration::from_millis(800) {
                self.write_library();
            }
        let edited_recently = self.editor.docs.iter().any(|d| d.last_edit.is_some_and(|t| now - t < Duration::from_millis(700)));
        if edited_recently {
            self.log_work();
        }
        if let Some(t) = self.scan_requested {
            if now - t > Duration::from_millis(600) && !edited_recently {
                self.rescan();
            }
        } else if now - self.last_scan > Duration::from_secs(15) {
            self.rescan();
        }
        if now - self.last_tree_refresh > Duration::from_secs(5) {
            self.refresh_tree();
        }
        if now - self.last_disk_check > Duration::from_secs(2) {
            self.last_disk_check = now;
            let reloaded = self.editor.reload_changed_files();
            if !reloaded.is_empty() {
                self.toasts.info(format!("Reloaded from disk: {}", reloaded.join(", ")));
                self.request_scan();
            }
        }
        if self.completions_stale {
            self.rebuild_completions();
        }
        let busy = self.job.is_some() || !self.git.busy.is_empty() || self.library_dirty.is_some() || self.scan_requested.is_some() || self.editor.any_dirty();
        ctx.request_repaint_after(if busy { Duration::from_millis(250) } else { Duration::from_secs(2) });
    }
}
