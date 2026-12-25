//! Saving and compiling: the build in the background, its result, and the
//! jumps between the source and the PDF (SyncTeX).

use super::*;

impl WsState {
    pub fn save_all(&mut self) -> bool {
        // A new citation key typed in the library changes the open files too.
        self.settle_inline_edit();
        let errors = self.editor.save_all();
        let ok = errors.is_empty();
        for e in errors {
            self.toasts.error(e);
        }
        self.request_scan();
        ok
    }

    /// ⌘S / :w — save everything, then compile if that's enabled. A save
    /// during a compile queues another compile for when it finishes.
    pub fn save_and_compile(&mut self, ctx: &egui::Context) {
        let ok = self.save_all();
        self.save_library_now();
        if !ok || !self.compile_on_save {
            if ok && self.view == View::Library {
                self.toasts.info("Library saved");
            }
            return;
        }
        if self.job.is_some() {
            self.compile_queued = true;
        } else {
            self.compile(ctx);
        }
    }

    pub fn compile(&mut self, ctx: &egui::Context) {
        if self.job.is_some() {
            return;
        }
        self.compile_queued = false;
        self.save_all();
        if self.library_dirty.is_some() {
            self.save_library_now();
        }
        let settings = self.ws.settings.compile.clone();
        let pipeline = match compiler::resolve(&settings, &self.toolchain) {
            Ok(p) => p,
            Err(e) => {
                self.compile_log.push(e.clone());
                self.bottom_tab = BottomTab::Log;
                self.show_bottom = true;
                self.toasts.error(e);
                return;
            }
        };
        self.compile_log.clear();
        self.compile_log.push(format!("Using {}", pipeline.describe()));
        let req = compiler::CompileRequest {
            root: self.ws.root.clone(),
            main: self.root_file(),
            settings,
            pipeline,
            glossary_tools: ["makeglossaries", "makeglossaries-lite"].into_iter().filter_map(|t| self.toolchain.find(t)).collect(),
        };
        let ctx = ctx.clone();
        let mut job = CompileJob::start(req, move || ctx.request_repaint());
        job.sources = self.scan.files.iter().filter_map(|p| Some((p.clone(), self.source_text(p)?))).collect();
        self.job = Some(job);
    }

    /// Show the PDF of the last compile, when the project opens.
    pub(super) fn load_last_pdf(&mut self) {
        let Some(pdf) = self.compiled_pdf() else { return };
        self.preview.load(&pdf);
        self.synctex = Synctex::load(&pdf.with_extension("synctex.gz")).ok();
        self.remember_sources();
    }

    pub fn cancel_compile(&mut self) {
        if let Some(j) = &self.job {
            j.cancel();
        }
    }

    pub(super) fn poll_compile(&mut self) {
        let Some(job) = &self.job else { return };
        let mut finished = None;
        while let Ok(ev) = job.rx.try_recv() {
            match ev {
                CompileEvent::Output(l) => self.compile_log.push(l),
                CompileEvent::Finished(o) => finished = Some(o),
            }
        }
        if self.compile_log.len() > 20_000 {
            let cut = self.compile_log.len() - 20_000;
            self.compile_log.drain(..cut);
        }
        if let Some(o) = finished {
            let sources = self.job.take().map(|j| j.sources).unwrap_or_default();
            if let Some(pdf) = &o.pdf {
                self.preview.load(pdf);
            }
            self.synctex = o.synctex.as_deref().and_then(|p| {
                Synctex::load(p).inspect_err(|e| log::warn!("could not read SyncTeX data {}: {e}", p.display())).ok()
            });
            if let Some(s) = &mut self.synctex {
                s.sources = sources;
            }
            self.remember_sources();
            self.compile_log.push(format!("— finished in {:.1}s —", o.duration.as_secs_f32()));
            let errors = o.diagnostics.iter().filter(|d| d.severity == Severity::Error).count();
            if !o.cancelled && (errors > 0 || o.pdf.is_none()) {
                self.show_bottom = true;
                self.bottom_tab = if o.diagnostics.is_empty() { BottomTab::Log } else { BottomTab::Problems };
                self.toasts.error(o.summary.clone());
            }
            self.last_outcome = Some(o);
        }
    }

    /// Jump from the editor cursor to the matching place in the PDF.
    pub fn sync_to_pdf(&mut self) {
        if self.editor.active_doc().is_some() && !self.forward_sync() {
            self.toasts.info("No position found — compile first (SyncTeX is generated on compile).");
        }
    }

    /// Show the cursor's position in the PDF, without a message when there is
    /// none (not compiled yet, a file not in the thesis…). False if there is none.
    pub fn forward_sync(&mut self) -> bool {
        let Some(doc) = self.editor.active_doc() else { return false };
        let (path, line) = (doc.path.clone(), doc.cursor_line());
        match self.synctex.as_ref().and_then(|s| s.forward(&path, line)) {
            Some((page, _x, y)) => {
                self.show_preview = true;
                self.preview.scroll_to(page, y, true);
                true
            }
            None => false,
        }
    }

    pub fn sync_from_pdf(&mut self, page: usize, x: f32, y: f32) {
        match self.source_at(page, x, y) {
            Some((file, line)) => {
                self.open_file(&file, Some(line));
                if let Some(i) = self.editor.find_doc(&file) {
                    self.editor.docs[i].flash = Some((line, Instant::now()));
                }
            }
            None => self.toasts.info("No source position found for that spot."),
        }
    }

    /// The compiled PDF of the main file, if there is one.
    pub fn compiled_pdf(&self) -> Option<PathBuf> {
        let stem = Path::new(&self.root_file()).file_stem()?.to_string_lossy().into_owned();
        let pdf = self.ws.out_dir().join(format!("{stem}.pdf"));
        pdf.is_file().then_some(pdf)
    }

    /// The file compiles, the PDF and the outline start from: the main
    /// file, or with "Open file" the open .tex file when it is a whole
    /// document (a chapter on its own wouldn't compile).
    pub fn root_file(&self) -> String {
        if self.ws.settings.compile_open_file
            && let Some(d) = self.editor.active_doc()
            && d.rel.ends_with(".tex")
            && !Path::new(&d.rel).is_absolute()
            && is_whole_document(&d.text)
        {
            return d.rel.clone();
        }
        self.ws.settings.main_file.clone()
    }

    pub(super) fn export_pdf(&mut self, pdf: &Path) {
        let name = format!("{}.pdf", self.ws.name());
        let Some(dest) = rfd::FileDialog::new().set_title("Export PDF").set_file_name(&name).add_filter("PDF", &["pdf"]).save_file() else { return };
        log::info!("export {} to {}", pdf.display(), dest.display());
        match std::fs::copy(pdf, &dest) {
            Ok(_) => self.toasts.info(format!("Exported {}", crate::new_thesis::pretty_path(&dest))),
            Err(e) => self.toasts.error(format!("Export failed: {e}")),
        }
    }
}

/// A file LaTeX can compile on its own: \documentclass outside a comment
/// near the top.
fn is_whole_document(text: &str) -> bool {
    text.lines().take(300).any(|l| l.trim_start().starts_with("\\documentclass"))
}
