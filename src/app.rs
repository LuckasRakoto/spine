//! Application shell: workspace lifecycle, background tasks (compiling,
//! autosave, scanning), global shortcuts and the welcome screen.

use crate::bibform::BibForm;
use crate::compiler::{self, CompileEvent, CompileJob, CompileOutcome, Toolchain};
use crate::config::{self, AppConfig};
use crate::editor::{Completions, Editor};
use crate::library::Library;
use crate::library_view::LibraryUi;
use crate::logparse::Severity;
use crate::pdfview::PdfViewer;
use crate::synctex::Synctex;
use crate::texscan::{self, ScanResult};
use crate::workspace::{FileNode, Workspace};
use egui::{Key, KeyboardShortcut, Modifiers};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------
// Toasts
// ---------------------------------------------------------------------------

pub struct Toast {
    pub text: String,
    pub error: bool,
    pub at: Instant,
}

#[derive(Default)]
pub struct Toasts(pub Vec<Toast>);

impl Toasts {
    pub fn info(&mut self, s: impl Into<String>) {
        self.0.push(Toast { text: s.into(), error: false, at: Instant::now() });
    }
    pub fn error(&mut self, s: impl Into<String>) {
        self.0.push(Toast { text: s.into(), error: true, at: Instant::now() });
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

// ---------------------------------------------------------------------------
// Workspace state
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Write,
    Library,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftTab {
    Files,
    Outline,
    Todos,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BottomTab {
    Problems,
    Log,
}

pub enum AppAction {
    CloseWorkspace,
}

pub struct WsState {
    pub ws: Workspace,
    pub view: View,
    pub editor: Editor,
    pub library: Library,
    /// When the library was last modified (saved after a short delay).
    pub library_dirty: Option<Instant>,
    /// The library file could not be read: don't overwrite it.
    pub library_locked: Option<String>,
    pub toolchain: Toolchain,
    pub job: Option<CompileJob>,
    pub compile_log: Vec<String>,
    pub last_outcome: Option<CompileOutcome>,
    pub bottom_tab: BottomTab,
    pub show_bottom: bool,
    pub show_preview: bool,
    pub preview: PdfViewer,
    pub synctex: Option<Synctex>,
    pub scan: ScanResult,
    scan_requested: Option<Instant>,
    last_scan: Instant,
    pub file_tree: Vec<FileNode>,
    last_tree_refresh: Instant,
    last_disk_check: Instant,
    pub left_tab: LeftTab,
    pub lib_ui: LibraryUi,
    pub form: Option<BibForm>,
    pub reader: PdfViewer,
    pub completions: Completions,
    completions_stale: bool,
    pub toasts: Toasts,
    pub new_file_name: Option<String>,
    pub cite_picker: Option<String>,
}

impl WsState {
    pub fn new(ctx: &egui::Context, ws: Workspace, cfg: &AppConfig) -> Self {
        let mut toasts = Toasts::default();
        let (library, library_locked) = match Library::load(&ws.library_path()) {
            Ok(l) => (l, None),
            Err(e) => {
                toasts.error(format!("Could not read the library — it will not be modified until fixed: {e}"));
                (Library::default(), Some(e))
            }
        };
        let toolchain = Toolchain::discover(ws.settings.compile.custom_bin_dir.as_deref());
        let mut s = Self {
            view: View::Write,
            editor: Editor::new(cfg.editor_font_size, cfg.word_wrap, cfg.show_line_numbers),
            library,
            library_dirty: None,
            library_locked,
            toolchain,
            job: None,
            compile_log: Vec::new(),
            last_outcome: None,
            bottom_tab: BottomTab::Problems,
            show_bottom: true,
            show_preview: true,
            preview: PdfViewer::new(ctx, "thesis-preview"),
            synctex: None,
            scan: ScanResult::default(),
            scan_requested: Some(Instant::now()),
            last_scan: Instant::now(),
            file_tree: ws.file_tree(),
            last_tree_refresh: Instant::now(),
            last_disk_check: Instant::now(),
            left_tab: LeftTab::Files,
            lib_ui: LibraryUi::default(),
            form: None,
            reader: PdfViewer::new(ctx, "paper-reader"),
            completions: Completions::default(),
            completions_stale: true,
            toasts,
            new_file_name: None,
            cite_picker: None,
            ws,
        };
        s.sync_bib_on_open();
        let main = s.ws.main_path();
        if main.is_file() {
            let rel = s.ws.rel(&main);
            if let Err(e) = s.editor.open(&main, rel) {
                s.toasts.error(e);
            }
        }
        let stem = Path::new(&s.ws.settings.main_file).file_stem().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
        let pdf = s.ws.out_dir().join(format!("{stem}.pdf"));
        if pdf.is_file() {
            s.preview.load(&pdf);
            s.synctex = Synctex::load(&s.ws.out_dir().join(format!("{stem}.synctex.gz"))).ok();
        }
        s
    }

    /// Make the .bib match the library. A hand-written .bib found next to an
    /// empty library is imported first (and backed up) rather than replaced.
    fn sync_bib_on_open(&mut self) {
        if self.library_locked.is_some() {
            return;
        }
        let bib = self.ws.bib_path();
        let existing = std::fs::read_to_string(&bib).unwrap_or_default();
        let foreign = !existing.trim().is_empty() && !existing.starts_with(crate::library::BIB_HEADER);
        if foreign && self.library.papers.is_empty() {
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
        if !self.library.papers.is_empty() || existing.starts_with(crate::library::BIB_HEADER) {
            if let Err(e) = self.library.export_bib(&bib) {
                self.toasts.error(e);
            }
        }
    }

    pub fn mark_library_dirty(&mut self) {
        self.library_dirty = Some(Instant::now());
        self.completions_stale = true;
    }

    /// Save the library JSON and regenerate the .bib file.
    pub fn save_library_now(&mut self) {
        self.library_dirty = None;
        if self.library_locked.is_some() {
            return;
        }
        if let Err(e) = self.library.save(&self.ws.library_path()) {
            self.toasts.error(format!("Saving library failed: {e}"));
        }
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

    fn rescan(&mut self) {
        let editor = &self.editor;
        let read = |p: &Path| editor.text_of(p).map(String::from).or_else(|| std::fs::read_to_string(p).ok());
        self.scan = texscan::scan_document(&self.ws.root, &self.ws.main_path(), &read);
        self.scan_requested = None;
        self.last_scan = Instant::now();
        self.completions_stale = true;
    }

    fn rebuild_completions(&mut self) {
        let mut cite: Vec<(String, String)> = self
            .library
            .papers
            .iter()
            .map(|p| {
                let e = &p.entry;
                (e.key.clone(), format!("{} {} — {}", e.display_authors(), e.get("year"), e.display_title()))
            })
            .collect();
        cite.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
        let labels = self
            .scan
            .labels
            .iter()
            .map(|(l, f, n)| (l.clone(), format!("{}:{n}", self.ws.rel(f))))
            .collect();
        self.completions = Completions { cite, labels };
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

    pub fn save_all(&mut self) -> bool {
        let errors = self.editor.save_all();
        let ok = errors.is_empty();
        for e in errors {
            self.toasts.error(e);
        }
        self.request_scan();
        ok
    }

    pub fn compile(&mut self, ctx: &egui::Context) {
        if self.job.is_some() {
            return;
        }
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
            main: self.ws.settings.main_file.clone(),
            settings,
            pipeline,
        };
        let ctx = ctx.clone();
        self.job = Some(CompileJob::start(req, move || ctx.request_repaint()));
    }

    pub fn cancel_compile(&mut self) {
        if let Some(j) = &self.job {
            j.cancel();
        }
    }

    fn poll_compile(&mut self) {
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
            self.job = None;
            if let Some(pdf) = &o.pdf {
                self.preview.load(pdf);
            }
            self.synctex = o.synctex.as_deref().and_then(|p| Synctex::load(p).ok());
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
        let Some(doc) = self.editor.active_doc() else { return };
        let (path, line) = (doc.path.clone(), doc.cursor_line());
        match self.synctex.as_ref().and_then(|s| s.forward(&path, line)) {
            Some((page, _x, y)) => {
                self.show_preview = true;
                self.preview.scroll_to(page, y, true);
            }
            None => self.toasts.info("No position found — compile first (SyncTeX is generated on compile)."),
        }
    }

    pub fn sync_from_pdf(&mut self, page: usize, x: f32, y: f32) {
        match self.synctex.as_ref().and_then(|s| s.inverse(page, x, y)) {
            Some((file, line)) => self.open_file(&file, Some(line)),
            None => self.toasts.info("No source position found for that spot."),
        }
    }

    /// Background housekeeping, called once per frame.
    fn tick(&mut self, ctx: &egui::Context) {
        self.poll_compile();
        let now = Instant::now();
        // Autosave editor buffers.
        let secs = self.ws.settings.autosave_secs;
        if secs > 0 {
            let due = self.editor.docs.iter().any(|d| d.dirty && d.last_edit.is_some_and(|t| now - t > Duration::from_secs(secs as u64)));
            if due {
                for e in self.editor.save_all() {
                    self.toasts.error(e);
                }
            }
        }
        if let Some(t) = self.library_dirty {
            if now - t > Duration::from_millis(800) {
                self.save_library_now();
            }
        }
        let edited_recently = self.editor.docs.iter().any(|d| d.last_edit.is_some_and(|t| now - t < Duration::from_millis(700)));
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
        let busy = self.job.is_some() || self.library_dirty.is_some() || self.scan_requested.is_some() || self.editor.any_dirty();
        ctx.request_repaint_after(if busy { Duration::from_millis(250) } else { Duration::from_secs(2) });
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let sc = |m: Modifiers, k: Key| KeyboardShortcut::new(m, k);
        let shift_cmd = Modifiers::COMMAND | Modifiers::SHIFT;
        let (save, compile, find, find_next, find_prev, close_tab, cite, sync, lib, write, new_paper) = ctx.input_mut(|i| {
            (
                i.consume_shortcut(&sc(Modifiers::COMMAND, Key::S)),
                i.consume_shortcut(&sc(Modifiers::COMMAND, Key::B)) || i.consume_shortcut(&sc(Modifiers::COMMAND, Key::Enter)),
                i.consume_shortcut(&sc(Modifiers::COMMAND, Key::F)),
                i.consume_shortcut(&sc(Modifiers::COMMAND, Key::G)),
                i.consume_shortcut(&sc(shift_cmd, Key::G)),
                i.consume_shortcut(&sc(Modifiers::COMMAND, Key::W)),
                i.consume_shortcut(&sc(shift_cmd, Key::C)),
                i.consume_shortcut(&sc(Modifiers::COMMAND, Key::J)),
                i.consume_shortcut(&sc(Modifiers::COMMAND, Key::Num2)),
                i.consume_shortcut(&sc(Modifiers::COMMAND, Key::Num1)),
                i.consume_shortcut(&sc(shift_cmd, Key::N)),
            )
        });
        if write {
            self.view = View::Write;
        }
        if lib {
            self.view = View::Library;
        }
        if new_paper && self.form.is_none() {
            self.form = Some(BibForm::new_paper());
        }
        if self.form.is_some() {
            return; // the modal form owns the keyboard
        }
        if save {
            if self.view == View::Library {
                self.save_library_now();
                self.toasts.info("Library saved");
            } else if self.save_all() && self.ws.settings.compile_on_save {
                self.compile(ctx);
            }
        }
        if compile {
            self.compile(ctx);
        }
        if self.view == View::Write {
            if find {
                self.editor.open_find();
            }
            if find_next {
                self.editor.find_next(false);
            }
            if find_prev {
                self.editor.find_next(true);
            }
            if close_tab {
                if let Some(i) = self.editor.active {
                    self.editor.request_close(i);
                }
            }
            if cite {
                self.cite_picker = Some(String::new());
            }
            if sync {
                self.sync_to_pdf();
            }
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui, action: &mut Option<AppAction>) {
        egui::Panel::top("top-bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.strong(format!("📖 {}", self.ws.name()));
                ui.separator();
                ui.selectable_value(&mut self.view, View::Write, "✏ Write").on_hover_text("⌘1");
                ui.selectable_value(&mut self.view, View::Library, format!("📚 Library ({})", self.library.papers.len())).on_hover_text("⌘2");
                ui.selectable_value(&mut self.view, View::Settings, "⚙ Settings");
                ui.separator();
                if self.job.is_some() {
                    if ui.button("⏹ Stop").clicked() {
                        self.cancel_compile();
                    }
                    ui.spinner();
                    let secs = self.job.as_ref().map(|j| j.started.elapsed().as_secs()).unwrap_or(0);
                    ui.weak(format!("Compiling… {secs}s"));
                } else if ui.button("▶ Compile").on_hover_text("Save all and compile (⌘B)").clicked() {
                    self.compile(ui.ctx());
                }
                if let Some(o) = &self.last_outcome {
                    let color = if o.success { egui::Color32::from_rgb(90, 190, 110) } else { ui.visuals().warn_fg_color };
                    ui.colored_label(color, &o.summary);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("✖").on_hover_text("Close workspace").clicked() {
                        *action = Some(AppAction::CloseWorkspace);
                    }
                    ui.weak(format!("{} words", self.scan.words));
                    let cited = self.scan.citations.len();
                    ui.weak(format!("{cited} cited ·"));
                });
            });
        });
    }

    fn cite_picker(&mut self, ctx: &egui::Context) {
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
                    ui.weak("No papers match. Add papers in the Library (⌘2).");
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

    fn close_tab_dialog(&mut self, ctx: &egui::Context) {
        let Some(idx) = self.editor.confirm_close else { return };
        let name = self.editor.docs.get(idx).map(|d| d.rel.clone()).unwrap_or_default();
        egui::Modal::new(egui::Id::unique("confirm-close-tab")).show(ctx, |ui| {
            ui.label(format!("“{name}” has unsaved changes."));
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    if let Some(d) = self.editor.docs.get_mut(idx) {
                        if let Err(e) = d.save() {
                            self.toasts.error(e);
                        }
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

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        for path in dropped {
            let ext = path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase());
            match ext.as_deref() {
                Some("pdf") => {
                    self.view = View::Library;
                    if self.form.is_none() {
                        self.form = Some(BibForm::with_pdf(path));
                    }
                }
                Some("bib") => self.import_bib_file(&path),
                Some(_) if crate::workspace::is_text_file(&path) => self.open_file(&path, None),
                _ => self.toasts.info(format!("Don't know what to do with {}", path.display())),
            }
        }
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

    pub fn ui(&mut self, ui: &mut egui::Ui, cfg: &mut AppConfig) -> Option<AppAction> {
        let ctx = ui.ctx().clone();
        self.tick(&ctx);
        self.shortcuts(&ctx);
        self.handle_dropped_files(&ctx);
        let mut action = None;
        self.top_bar(ui, &mut action);
        match self.view {
            View::Write => self.write_view(ui, cfg),
            View::Library => self.library_view(ui),
            View::Settings => self.settings_view(ui, cfg),
        }
        if let Some(mut form) = self.form.take() {
            match form.show(&ctx, &self.library) {
                crate::bibform::FormResult::Open => self.form = Some(form),
                crate::bibform::FormResult::Cancel => {}
                crate::bibform::FormResult::Save => self.save_form(form),
            }
        }
        self.cite_picker(&ctx);
        self.close_tab_dialog(&ctx);
        self.toasts.show(&ctx);
        action
    }

    fn save_form(&mut self, form: BibForm) {
        let tags = form.tags();
        let id = match form.mode {
            crate::bibform::FormMode::New => {
                let id = self.library.add(form.entry.clone());
                self.toasts.info(format!("Added {}", form.entry.key));
                id
            }
            crate::bibform::FormMode::Edit(id) => {
                if let Some(p) = self.library.get_mut(id) {
                    p.entry = form.entry.clone();
                    p.touch();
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

    pub fn has_unsaved(&self) -> bool {
        self.editor.any_dirty()
    }
}

// ---------------------------------------------------------------------------
// App
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Welcome {
    title: String,
    author: String,
}

pub struct ThesisApp {
    pub(crate) config: AppConfig,
    config_path: PathBuf,
    pub(crate) ws: Option<WsState>,
    welcome: Welcome,
    toasts: Toasts,
    close_dialog: bool,
    allow_close: bool,
    applied_style: Option<(bool, u32)>,
}

impl ThesisApp {
    pub fn new(cc: &eframe::CreationContext<'_>, open: Option<PathBuf>) -> Self {
        let config_path = config::config_path();
        Self::with_config(cc, config_path, open)
    }

    /// Construct with an explicit preferences file (used by tests).
    pub fn with_config(cc: &eframe::CreationContext<'_>, config_path: PathBuf, open: Option<PathBuf>) -> Self {
        let config = AppConfig::load(&config_path);
        let mut app = Self {
            config,
            config_path,
            ws: None,
            welcome: Welcome::default(),
            toasts: Toasts::default(),
            close_dialog: false,
            allow_close: false,
            applied_style: None,
        };
        let target = open.or_else(|| app.config.last_workspace.clone().filter(|p| p.is_dir()));
        if let Some(p) = target {
            app.open_workspace(&cc.egui_ctx, &p);
        }
        app
    }

    fn open_workspace(&mut self, ctx: &egui::Context, path: &Path) {
        match Workspace::open(path) {
            Ok(ws) => {
                self.config.push_recent(&ws.root);
                self.save_config();
                ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("{} — Thesis Studio", ws.name())));
                self.ws = Some(WsState::new(ctx, ws, &self.config));
            }
            Err(e) => self.toasts.error(e),
        }
    }

    fn create_workspace(&mut self, ctx: &egui::Context) {
        let Some(dir) = rfd::FileDialog::new().set_title("Choose an empty folder for the new thesis").pick_folder() else { return };
        match Workspace::create(&dir, &self.welcome.title, &self.welcome.author) {
            Ok(ws) => {
                let root = ws.root.clone();
                self.open_workspace(ctx, &root);
            }
            Err(e) => self.toasts.error(e),
        }
    }

    fn save_config(&mut self) {
        if let Err(e) = self.config.save(&self.config_path) {
            self.toasts.error(format!("Could not save preferences: {e}"));
        }
    }

    fn apply_style(&mut self, ctx: &egui::Context) {
        let key = (self.config.dark_mode, self.config.ui_zoom.to_bits());
        if self.applied_style == Some(key) {
            return;
        }
        ctx.set_visuals(if self.config.dark_mode { egui::Visuals::dark() } else { egui::Visuals::light() });
        ctx.set_zoom_factor(self.config.ui_zoom.clamp(0.6, 2.5));
        self.applied_style = Some(key);
    }

    fn welcome_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        egui::CentralPanel::default().show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(40.0);
                ui.heading(egui::RichText::new("📖 Thesis Studio").size(32.0));
                ui.label("Write, compile and organise your thesis — fully offline.");
                ui.add_space(24.0);
            });
            ui.columns(2, |cols| {
                cols[0].group(|ui| {
                    ui.heading("New thesis");
                    ui.add(egui::TextEdit::singleline(&mut self.welcome.title).hint_text("Thesis title"));
                    ui.add(egui::TextEdit::singleline(&mut self.welcome.author).hint_text("Your name"));
                    if ui.button("📁 Create in folder…").clicked() {
                        self.create_workspace(&ctx);
                    }
                    ui.weak("Creates main.tex, chapters/, references.bib and a papers/ folder.");
                });
                cols[1].group(|ui| {
                    ui.heading("Open");
                    if ui.button("📂 Open existing thesis folder…").clicked() {
                        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                            self.open_workspace(&ctx, &dir);
                        }
                    }
                    ui.add_space(8.0);
                    ui.label("Recent");
                    let mut open = None;
                    for p in &self.config.recent_workspaces {
                        let exists = p.is_dir();
                        let label = p.display().to_string();
                        if ui.add_enabled(exists, egui::Button::new(label).frame(false)).clicked() {
                            open = Some(p.clone());
                        }
                    }
                    if self.config.recent_workspaces.is_empty() {
                        ui.weak("Nothing yet");
                    }
                    if let Some(p) = open {
                        self.open_workspace(&ctx, &p);
                    }
                });
            });
            ui.add_space(16.0);
            ui.weak(format!("Preferences: {}", self.config_path.display()));
        });
    }

    fn handle_close_request(&mut self, ctx: &egui::Context) {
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

    fn quit(&mut self, ctx: &egui::Context) {
        self.shutdown();
        self.allow_close = true;
        self.close_dialog = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn shutdown(&mut self) {
        if let Some(ws) = &mut self.ws {
            ws.cancel_compile();
            ws.save_library_now();
            let _ = ws.ws.save_settings();
        }
        self.save_config();
    }
}

impl eframe::App for ThesisApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.apply_style(&ctx);
        self.handle_close_request(&ctx);
        let before = self.config.clone();
        let action = match &mut self.ws {
            None => {
                self.welcome_ui(ui);
                None
            }
            Some(ws) => ws.ui(ui, &mut self.config),
        };
        if self.config != before {
            if let Some(ws) = &mut self.ws {
                ws.editor.font_size = self.config.editor_font_size;
                ws.editor.wrap = self.config.word_wrap;
                ws.editor.line_numbers = self.config.show_line_numbers;
            }
            self.save_config();
        }
        if let Some(AppAction::CloseWorkspace) = action {
            if let Some(ws) = &mut self.ws {
                ws.save_all();
                ws.cancel_compile();
                ws.save_library_now();
            }
            self.ws = None;
            self.config.last_workspace = None;
            self.save_config();
            ctx.send_viewport_cmd(egui::ViewportCommand::Title("Thesis Studio".into()));
        }
        self.toasts.show(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.shutdown();
    }
}
