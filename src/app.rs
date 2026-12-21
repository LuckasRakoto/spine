//! Application shell: workspace lifecycle, background tasks (compiling,
//! autosave, scanning), global shortcuts and the welcome screen.

use crate::bibform::BibForm;
use crate::compiler::{self, CompileEvent, CompileJob, CompileOutcome, Toolchain};
use crate::config::{self, AppConfig};
use crate::editor::{Completions, Editor};
use crate::icons::{self, Icon};
use crate::tour::Anchor;
use crate::library::Library;
use crate::library_view::LibraryUi;
use crate::logparse::Severity;
use crate::pdfview::PdfViewer;
use crate::synctex::Synctex;
use crate::texscan::{self, ScanResult};
use crate::workspace::{FileNode, Workspace};
use egui::Key;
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

// ---------------------------------------------------------------------------
// Workspace state
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Write,
    Library,
    Grapher,
    Whiteboard,
    Git,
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
    NewThesis,
    OpenThesis,
    OpenRecent(PathBuf),
    Quit,
}

/// Menu shortcut text for a command, e.g. "⌘N" or "Ctrl+N".
fn shortcut_text(ctx: &egui::Context, c: crate::keymap::Command) -> String {
    crate::keymap::label(ctx, c)
}

/// New / Open / Open recent: shared by the welcome screen and the thesis menu.
fn file_menu_section(ui: &mut egui::Ui, recent: &[PathBuf], current: Option<&Path>, action: &mut Option<AppAction>) {
    let ctx = ui.ctx().clone();
    if ui.add(egui::Button::new("New project…").shortcut_text(shortcut_text(&ctx, crate::keymap::Command::NewThesis))).clicked() {
        *action = Some(AppAction::NewThesis);
    }
    if ui.add(egui::Button::new("Open project…").shortcut_text(shortcut_text(&ctx, crate::keymap::Command::OpenThesis))).clicked() {
        *action = Some(AppAction::OpenThesis);
    }
    let others: Vec<&PathBuf> = recent.iter().filter(|p| Some(p.as_path()) != current).collect();
    ui.add_enabled_ui(!others.is_empty(), |ui| {
        ui.menu_button("Open recent", |ui| {
            for p in others {
                let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.display().to_string());
                let r = ui.add_enabled(p.is_dir(), egui::Button::new(name)).on_hover_text(crate::new_thesis::pretty_path(p));
                if r.clicked() {
                    *action = Some(AppAction::OpenRecent(p.clone()));
                }
            }
        });
    });
}

/// "Show in Finder" in the local dialect.
pub fn reveal_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "Show in Finder"
    } else if cfg!(windows) {
        "Show in Explorer"
    } else {
        "Show in file manager"
    }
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
    pub show_files: bool,
    /// Settings' tab, shortcut recording, AI usage, updates, spine command:
    /// the app's, lent to the open thesis.
    pub prefs: crate::settings_view::PrefsUi,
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
    /// Cut or copied in the Files tree, waiting for Paste.
    pub file_clip: Option<crate::write_view::FileClip>,
    /// Rename / New folder / Delete, open over the Files tree.
    pub file_dialog: Option<crate::write_view::FileDialog>,
    pub cite_picker: Option<String>,
    pub git: crate::git::GitState,
    pub git_ui: crate::git_view::GitUi,
    pub boards: crate::whiteboard::Whiteboards,
    pub board_ui: crate::whiteboard_view::BoardUi,
    pub graph: crate::grapher::Graph,
    pub graph_ui: crate::grapher_view::GraphUi,
    pub anchors: crate::tour::Anchors,
    pub tour: Option<crate::tour::Tour>,
    /// Mirrors the preference; ⌘S compiles too.
    pub compile_on_save: bool,
    /// A save arrived during a compile: compile again afterwards.
    pub compile_queued: bool,
    /// Mirrors the preference (seconds, 0 = off).
    pub autosave_secs: u32,
    /// Set when snippets.json couldn't be read: editing is off so it isn't
    /// overwritten.
    pub snippets_locked: Option<String>,
    /// Mirrors the AI preferences.
    pub ai: crate::ai::AiSettings,
    /// The AI overview being written, and for which paper (one at a time).
    pub ai_overview_job: Option<(u64, crate::ai::Job<crate::library::AiOverview>)>,
    /// The chatbot beside the editor.
    pub assistant: crate::assistant::Assistant,
    pub show_assistant: bool,
    /// The file the last scan started from: rescan when it changes.
    pub scanned_root: String,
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
        match compiler::resolve(&ws.settings.compile, &toolchain) {
            Ok(p) => log::info!("TeX: {}", p.describe()),
            Err(_) => log::warn!("TeX: no toolchain found (searched {} folders)", toolchain.dirs.len()),
        }
        log::debug!("TeX search folders: {:?}", toolchain.dirs);
        let (boards, boards_error) = WsState::load_boards(&ws);
        let (graph, graph_error) = WsState::load_graph(&ws);
        if let Some(e) = &graph_error {
            toasts.error(format!("Could not read the grapher — it will not be modified until fixed: {e}"));
        }
        let (snippets, snippets_locked) = match crate::snippets::load(&ws.root) {
            Ok(s) => (s, None),
            Err(e) => {
                toasts.error(format!("Could not read the snippets: {e}"));
                (Vec::new(), Some(e))
            }
        };
        if let Some(e) = &boards_error {
            toasts.error(format!("Could not read the whiteboards — they will not be modified until fixed: {e}"));
        }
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
            show_bottom: false,
            show_preview: true,
            show_files: true,
            prefs: Default::default(),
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
            file_clip: None,
            file_dialog: None,
            cite_picker: None,
            git: crate::git::GitState::new(&ws.root),
            git_ui: Default::default(),
            boards,
            board_ui: crate::whiteboard_view::BoardUi::with_lock(boards_error),
            graph,
            graph_ui: crate::grapher_view::GraphUi::with_lock(graph_error),
            anchors: Default::default(),
            tour: None,
            compile_on_save: cfg.compile_on_save,
            compile_queued: false,
            autosave_secs: cfg.autosave_secs,
            snippets_locked,
            ai: cfg.ai.clone(),
            ai_overview_job: None,
            assistant: Default::default(),
            show_assistant: false,
            scanned_root: String::new(),
            ws,
        };
        s.editor.snippets = snippets;
        s.load_chats();
        s.editor.hard_wrap = cfg.hard_wrap;
        s.editor.set_indent(cfg);
        s.sync_bib_on_open();
        let main = s.ws.main_path();
        if main.is_file() {
            let rel = s.ws.rel(&main);
            if let Err(e) = s.editor.open(&main, rel) {
                s.toasts.error(e);
            }
        }
        let stem = Path::new(&s.root_file()).file_stem().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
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

    fn poll_ai(&mut self) {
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

    pub fn mark_library_dirty(&mut self) {
        self.library_dirty = Some(Instant::now());
        self.completions_stale = true;
    }

    /// Save the library JSON and regenerate the .bib file.
    pub fn save_library_now(&mut self) {
        self.save_boards_now();
        self.save_graph_now();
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
        let root = self.ws.root.join(self.root_file());
        self.scan = texscan::scan_document(&self.ws.root, &root, &read);
        self.scanned_root = self.root_file();
        self.scan_requested = None;
        self.last_scan = Instant::now();
        self.completions_stale = true;
        // A paper kept only for reading that the thesis now cites goes in the
        // .bib, so the citation works.
        let citations = &self.scan.citations;
        let keys = self.library.bring_cited_into_bib(|k| citations.contains_key(k));
        if !keys.is_empty() {
            self.mark_library_dirty();
            let what = if keys.len() == 1 { keys[0].clone() } else { format!("{} papers", keys.len()) };
            self.toasts.info(format!("{what} is cited, so it's now in the .bib. Check its details with Edit BibTeX."));
        }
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

    pub fn save_all(&mut self) -> bool {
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
            self.synctex = o.synctex.as_deref().and_then(|p| {
                Synctex::load(p).inspect_err(|e| log::warn!("could not read SyncTeX data {}: {e}", p.display())).ok()
            });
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
        match self.synctex.as_ref().and_then(|s| s.inverse(page, x, y)) {
            Some((file, line)) => {
                self.open_file(&file, Some(line));
                if let Some(i) = self.editor.find_doc(&file) {
                    self.editor.docs[i].flash = Some((line, Instant::now()));
                }
            }
            None => self.toasts.info("No source position found for that spot."),
        }
    }

    /// Background housekeeping, called once per frame.
    fn tick(&mut self, ctx: &egui::Context) {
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
                self.save_library_now();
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
        let busy = self.job.is_some() || !self.git.busy.is_empty() || self.library_dirty.is_some() || self.scan_requested.is_some() || self.editor.any_dirty();
        ctx.request_repaint_after(if busy { Duration::from_millis(250) } else { Duration::from_secs(2) });
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        use crate::keymap::{Command as C, consume};
        if crate::keymap::capturing(ctx) {
            return;
        }
        let km = crate::keymap::active(ctx);
        let mac = ctx.os().is_mac();
        // In source control the commit box owns Commit's keys (⌘Enter).
        let commit_keys: Vec<_> = if self.view == View::Git { km.get(C::Commit).to_vec() } else { Vec::new() };
        let (save, compile, find, find_next, find_prev, close_tab, cite, sync, lib, write, new_paper, git, assistant, add_to_assistant) = ctx.input_mut(|i| {
            let compile = km.get(C::Compile).iter().filter(|b| !commit_keys.contains(b)).any(|&b| {
                let one = crate::keymap::Keymap::single(b);
                consume(i, &one, C::Compile, mac)
            });
            (
                consume(i, &km, C::Save, mac),
                compile,
                consume(i, &km, C::Find, mac),
                consume(i, &km, C::FindNext, mac),
                consume(i, &km, C::FindPrevious, mac),
                consume(i, &km, C::CloseTab, mac),
                consume(i, &km, C::InsertCitation, mac),
                consume(i, &km, C::ShowInPdf, mac),
                consume(i, &km, C::ViewLibrary, mac),
                consume(i, &km, C::ViewWrite, mac),
                consume(i, &km, C::AddPaper, mac),
                consume(i, &km, C::ViewGit, mac),
                consume(i, &km, C::ToggleAssistant, mac),
                consume(i, &km, C::AddToAssistant, mac),
            )
        });
        if add_to_assistant && self.view == View::Write {
            self.add_selection_to_assistant();
        }
        if git {
            self.view = View::Git;
        }
        if assistant {
            let show = !(self.show_assistant && self.view == View::Write);
            self.view = View::Write;
            self.set_assistant_shown(show);
        }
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
        // In vim mode the editor's own shortcuts give way to vim's
        // (:w, / ? n N, :q); the keys are swallowed so nothing else fires.
        let vim_editor = self.editor.vim.is_some() && self.view == View::Write;
        let (save, find, find_next, find_prev, close_tab) = if vim_editor {
            (false, false, false, false, false)
        } else {
            (save, find, find_next, find_prev, close_tab)
        };
        if save {
            self.save_and_compile(ctx);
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
            if close_tab
                && let Some(i) = self.editor.active {
                    self.editor.request_close(i);
                }
            if cite {
                self.cite_picker = Some(String::new());
            }
            if sync {
                self.sync_to_pdf();
            }
        }
    }

    /// The single navigation bar on the left: views at the top, theme,
    /// settings and "switch thesis" at the bottom. Every icon has a tooltip.
    fn sidebar(&mut self, ui: &mut egui::Ui, cfg: &mut AppConfig, action: &mut Option<AppAction>) {
        let p = crate::theme::current(ui);
        let frame = egui::Frame::new().fill(p.sidebar).inner_margin(egui::Margin::symmetric(8, 10));
        egui::Panel::left("sidebar").resizable(false).exact_size(56.0).frame(frame).show_separator_line(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.vertical_centered(|ui| {
                let menu = icons::sidebar_button(ui, Icon::Menu, false, "Menu", "New, open, save, import and export");
                self.anchor(Anchor::SidebarMenu, menu.rect);
                egui::Popup::menu(&menu).align(egui::RectAlign::RIGHT_START).show(|ui| {
                    ui.set_min_width(240.0);
                    self.app_menu(ui, cfg, action);
                });
                // separate the menu from the views
                let (line, _) = ui.allocate_exact_size(egui::vec2(28.0, 7.0), egui::Sense::hover());
                ui.painter().hline(line.x_range(), line.center().y, egui::Stroke::new(1.0, p.border));
                let write = icons::sidebar_button(
                    ui,
                    Icon::Write,
                    self.view == View::Write,
                    "Write",
                    &crate::keymap::fill(ui.ctx(), "Editor, outline and PDF preview · {key:view-write}\nClick again to show or hide the files panel"),
                );
                self.anchor(Anchor::SidebarWrite, write.rect);
                if write.clicked() {
                    if self.view == View::Write {
                        self.show_files = !self.show_files;
                    }
                    self.view = View::Write;
                }
                if cfg.shows_tool("library") {
                    let library = icons::sidebar_button(
                        ui,
                        Icon::Library,
                        self.view == View::Library,
                        "Library",
                        &crate::keymap::fill(ui.ctx(), &format!("{} papers, notes and annotations · {{key:view-library}}", self.library.papers.len())),
                    );
                    self.anchor(Anchor::SidebarLibrary, library.rect);
                    if library.clicked() {
                        self.view = View::Library;
                    }
                }
                if cfg.shows_tool("grapher") {
                    let desc = crate::keymap::fill(ui.ctx(), "Plot functions of x or y and export them as TikZ · {key:view-grapher}");
                    let grapher = icons::sidebar_button(ui, Icon::Grapher, self.view == View::Grapher, "Function grapher", &desc);
                    self.anchor(Anchor::SidebarGrapher, grapher.rect);
                    if grapher.clicked() {
                        self.view = View::Grapher;
                    }
                }
                if cfg.shows_tool("git") {
                    let changes = self.git.change_count();
                    let desc = if self.git.repo.is_none() {
                        "Turn on version history · {key:view-git}".to_string()
                    } else if changes > 0 {
                        format!("{changes} uncommitted change(s) · commit, roll back, push · {{key:view-git}}")
                    } else {
                        "Commit, roll back and sync with a remote · {key:view-git}".to_string()
                    };
                    let desc = crate::keymap::fill(ui.ctx(), &desc);
                    let git = icons::sidebar_button(ui, Icon::Git, self.view == View::Git, "Source control", &desc);
                    icons::badge(ui, git.rect, changes);
                    self.anchor(Anchor::SidebarGit, git.rect);
                    if git.clicked() {
                        self.view = View::Git;
                        self.git.refresh(ui.ctx());
                    }
                }
                if cfg.shows_tool("whiteboard") {
                    let boards = self.boards.boards.len();
                    let board_desc = if boards == 0 {
                        "Sketch ideas with notes, arrows and papers · {key:view-whiteboard}".to_string()
                    } else {
                        format!("{boards} board(s) for notes, arrows and papers · {{key:view-whiteboard}}")
                    };
                    let board_desc = crate::keymap::fill(ui.ctx(), &board_desc);
                    let board = icons::sidebar_button(ui, Icon::Whiteboard, self.view == View::Whiteboard, "Whiteboard", &board_desc);
                    self.anchor(Anchor::SidebarWhiteboard, board.rect);
                    if board.clicked() {
                        self.view = View::Whiteboard;
                    }
                }
            });
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                if icons::sidebar_button(ui, Icon::Folder, false, "Switch project", &format!("Close “{}” and open another", self.ws.name())).clicked() {
                    *action = Some(AppAction::CloseWorkspace);
                }
                let settings = icons::sidebar_button(ui, Icon::Settings, self.view == View::Settings, "Settings", "Personalization, project, compiler and help");
                self.anchor(Anchor::SidebarSettings, settings.rect);
                if settings.clicked() {
                    self.view = View::Settings;
                }
                let dark = ui.visuals().dark_mode;
                let (icon, title) = if dark { (Icon::Sun, "Light mode") } else { (Icon::Moon, "Dark mode") };
                let toggle = icons::sidebar_button(ui, icon, false, title, "Switch the colour theme");
                self.anchor(Anchor::SidebarTheme, toggle.rect);
                if toggle.clicked() {
                    cfg.theme = crate::theme::ThemeChoice::toggled(ui.ctx().theme());
                }
            });
        });
    }

    /// The thesis menu: files, saving, import/export, closing.
    fn app_menu(&mut self, ui: &mut egui::Ui, cfg: &AppConfig, action: &mut Option<AppAction>) {
        let ctx = ui.ctx().clone();
        file_menu_section(ui, &cfg.recent_workspaces, Some(&self.ws.root), action);
        ui.separator();
        let dirty = self.editor.any_dirty();
        let save = egui::Button::new(if dirty { "Save all" } else { "Save all (nothing to save)" }).shortcut_text(shortcut_text(&ctx, crate::keymap::Command::Save));
        if ui.add_enabled(dirty || self.library_dirty.is_some(), save).clicked() {
            self.save_all();
            self.save_library_now();
            self.toasts.info("Saved");
        }
        if ui.button("New file…").clicked() {
            self.view = View::Write;
            self.show_files = true;
            self.left_tab = LeftTab::Files;
            self.new_file_name = Some("chapters/new-chapter.tex".into());
        }
        if ui.add(egui::Button::new("Add paper…").shortcut_text(shortcut_text(&ctx, crate::keymap::Command::AddPaper))).clicked() {
            self.view = View::Library;
            self.form = Some(BibForm::new_paper());
        }
        if ui.button("Import .bib…").clicked()
            && let Some(p) = rfd::FileDialog::new().add_filter("BibTeX", &["bib"]).pick_file()
        {
            self.view = View::Library;
            self.import_bib_file(&p);
        }
        let pdf = self.compiled_pdf();
        let export = ui.add_enabled(pdf.is_some(), egui::Button::new("Export PDF…")).on_disabled_hover_text("Compile the project first");
        if export.clicked()
            && let Some(pdf) = pdf
        {
            self.export_pdf(&pdf);
        }
        if ui.button(reveal_label()).clicked() {
            let _ = crate::fsutil::open_external(&self.ws.root);
        }
        ui.separator();
        if ui.button("Close project").clicked() {
            *action = Some(AppAction::CloseWorkspace);
        }
        if ui.add(egui::Button::new("Quit").shortcut_text(shortcut_text(&ctx, crate::keymap::Command::Quit))).clicked() {
            *action = Some(AppAction::Quit);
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

    fn export_pdf(&mut self, pdf: &Path) {
        let name = format!("{}.pdf", self.ws.name());
        let Some(dest) = rfd::FileDialog::new().set_title("Export PDF").set_file_name(&name).add_filter("PDF", &["pdf"]).save_file() else { return };
        log::info!("export {} to {}", pdf.display(), dest.display());
        match std::fs::copy(pdf, &dest) {
            Ok(_) => self.toasts.info(format!("Exported {}", crate::new_thesis::pretty_path(&dest))),
            Err(e) => self.toasts.error(format!("Export failed: {e}")),
        }
    }

    /// Remember where a part of the interface is drawn, for the tour.
    pub fn anchor(&mut self, anchor: Anchor, rect: egui::Rect) {
        self.anchors.insert(anchor, rect);
    }

    pub fn start_tour(&mut self) {
        self.tour = Some(crate::tour::Tour::default());
        self.apply_tour_step();
    }

    /// Show what the current tour step talks about.
    fn apply_tour_step(&mut self) {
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

    fn run_tour(&mut self, ctx: &egui::Context, cfg: &mut AppConfig) {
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

    /// Slim status line at the bottom of the window.
    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let p = crate::theme::current(ui);
        let frame = egui::Frame::new().fill(p.sidebar).inner_margin(egui::Margin::symmetric(12, 3));
        let bar = egui::Panel::bottom("status-bar").resizable(false).exact_size(24.0).frame(frame).show_separator_line(false).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                let small = |t: String| egui::RichText::new(t).small().color(p.muted);
                ui.label(small(self.ws.name()));
                if self.job.is_some() {
                    ui.spinner();
                    let secs = self.job.as_ref().map(|j| j.started.elapsed().as_secs()).unwrap_or(0);
                    ui.label(small(format!("Compiling… {secs}s")));
                } else if let Some(o) = &self.last_outcome {
                    let color = if o.success { p.success } else { p.warning };
                    ui.label(egui::RichText::new(&o.summary).small().color(color));
                }
                if self.view == View::Write
                    && let Some(vim) = &self.editor.vim
                {
                    vim_status(ui, vim, &p);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(small(format!("{} words", self.scan.words)));
                    ui.label(small(format!("{} cited", self.scan.citations.len())));
                    if self.view == View::Write
                        && let Some(doc) = self.editor.active_doc()
                    {
                        ui.label(small(format!("Ln {}", doc.cursor_line())));
                    }
                });
            });
        });
        self.anchor(Anchor::StatusBar, bar.response.rect);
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

    fn close_tab_dialog(&mut self, ctx: &egui::Context) {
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

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        let mut pdfs = Vec::new();
        for path in dropped {
            let ext = path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase());
            match ext.as_deref() {
                Some("pdf") => pdfs.push(path),
                Some("bib") => self.import_bib_file(&path),
                Some(_) if crate::workspace::is_text_file(&path) => self.open_file(&path, None),
                _ => self.toasts.info(format!("Don't know what to do with {}", path.display())),
            }
        }
        if !pdfs.is_empty() {
            self.add_pdfs(&pdfs);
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

    pub fn ui(&mut self, ui: &mut egui::Ui, cfg: &mut AppConfig) -> Option<AppAction> {
        let ctx = ui.ctx().clone();
        self.tick(&ctx);
        self.shortcuts(&ctx);
        self.handle_dropped_files(&ctx);
        let mut action = None;
        self.anchors.clear();
        self.compile_on_save = cfg.compile_on_save;
        self.autosave_secs = cfg.autosave_secs;
        if self.ai != cfg.ai {
            self.ai = cfg.ai.clone();
        }
        self.editor.set_vim(cfg.vim_mode);
        self.sidebar(ui, cfg, &mut action);
        self.status_bar(ui);
        match self.view {
            View::Write => self.write_view(ui, cfg),
            View::Library => self.library_view(ui),
            View::Grapher => self.grapher_view(ui),
            View::Whiteboard => self.whiteboard_view(ui),
            View::Git => self.git_view(ui),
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
        self.run_tour(&ctx, cfg);
        self.finish_update(&ctx);
        action
    }

    /// An update was installed: save everything, start the new version and
    /// quit. If saving fails, stay open so nothing is lost.
    fn finish_update(&mut self, ctx: &egui::Context) {
        let Some(target) = self.prefs.update.ready.take() else { return };
        if !self.save_all() {
            self.prefs.update.install_error = Some("The update is installed, but some files couldn't be saved. Save them, then quit and reopen Spine.".into());
            return;
        }
        self.save_library_now();
        restart_into(ctx, &mut self.prefs, &target);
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
                    if form.to_bib {
                        p.floating = false;
                        self.toasts.info(format!("{} is in the .bib now: cite it with \\cite{{{}}}", form.entry.key, form.entry.key));
                    }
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

pub struct ThesisApp {
    pub(crate) config: AppConfig,
    config_file: config::ConfigFile,
    pub(crate) ws: Option<WsState>,
    pub(crate) new_dialog: Option<crate::new_thesis::NewThesisDialog>,
    /// Settings state while no thesis is open (the open thesis holds it otherwise).
    pub(crate) prefs: crate::settings_view::PrefsUi,
    /// The welcome screen shows Settings instead of New / Open.
    pub(crate) welcome_settings: bool,
    toasts: Toasts,
    close_dialog: bool,
    allow_close: bool,
    applied_style: Option<(crate::theme::ThemeChoice, u32, bool)>,
    /// The keymap built from `config.keybindings` (rebuilt when they change).
    keymap: (std::collections::BTreeMap<String, Vec<String>>, crate::keymap::Keymap),
}

impl ThesisApp {
    pub fn new(cc: &eframe::CreationContext<'_>, open: Option<PathBuf>) -> Self {
        let config_path = config::config_path();
        Self::with_config(cc, config_path, open)
    }

    /// Construct with an explicit preferences file (used by tests).
    pub fn with_config(cc: &eframe::CreationContext<'_>, config_path: PathBuf, open: Option<PathBuf>) -> Self {
        crate::theme::install_fonts(&cc.egui_ctx);
        config::set_active_path(&cc.egui_ctx, &config_path);
        let (config_file, config) = config::ConfigFile::open(config_path);
        let mut app = Self {
            config,
            config_file,
            ws: None,
            new_dialog: None,
            prefs: Default::default(),
            welcome_settings: false,
            toasts: Toasts::default(),
            close_dialog: false,
            keymap: Default::default(),
            allow_close: false,
            applied_style: None,
        };
        let cwd = std::env::current_dir().unwrap_or_default();
        match open.map(|p| crate::cli::resolve(&p, &cwd)) {
            Some(Ok(launch)) => {
                app.open_workspace(&cc.egui_ctx, &launch.folder);
                if let (Some(file), Some(ws)) = (launch.file, &mut app.ws) {
                    ws.open_file(&file, None);
                }
            }
            Some(Err(e)) => app.toasts.error(e),
            None => {
                if let Some(p) = app.config.last_workspace.clone().filter(|p| p.is_dir()) {
                    app.open_workspace(&cc.egui_ctx, &p);
                }
            }
        }
        app
    }

    /// Open the thesis at `path`, closing (and saving) the current one only
    /// once the new one could be read.
    pub(crate) fn open_workspace(&mut self, ctx: &egui::Context, path: &Path) {
        if let Some(cur) = &self.ws
            && crate::fsutil::canonicalize(path).ok().as_deref() == Some(cur.ws.root.as_path())
        {
            return; // already open
        }
        log::info!("opening project {}", path.display());
        match Workspace::open(path) {
            Ok(ws) => self.show_workspace(ctx, ws),
            Err(e) => self.toasts.error(e),
        }
    }

    fn show_workspace(&mut self, ctx: &egui::Context, ws: Workspace) {
        self.close_workspace(ctx);
        log::info!("project open: {} (main file {})", ws.root.display(), ws.settings.main_file);
        self.config.push_recent(&ws.root);
        self.save_config();
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("{} — Spine", ws.name())));
        let mut state = WsState::new(ctx, ws, &self.config);
        state.prefs = std::mem::take(&mut self.prefs);
        self.welcome_settings = false;
        self.ws = Some(state);
    }

    fn close_workspace(&mut self, ctx: &egui::Context) {
        let Some(mut ws) = self.ws.take() else { return };
        log::info!("closing project {}", ws.ws.root.display());
        self.prefs = std::mem::take(&mut ws.prefs);
        ws.save_all();
        ws.cancel_compile();
        ws.save_library_now();
        self.config.last_workspace = None;
        self.save_config();
        ctx.send_viewport_cmd(egui::ViewportCommand::Title("Spine".into()));
    }

    fn handle_action(&mut self, ctx: &egui::Context, action: AppAction) {
        match action {
            AppAction::CloseWorkspace => self.close_workspace(ctx),
            AppAction::NewThesis => self.new_dialog = Some(crate::new_thesis::NewThesisDialog::new(&self.config.recent_workspaces)),
            AppAction::OpenThesis => {
                if let Some(dir) = rfd::FileDialog::new().set_title("Open a project folder").pick_folder() {
                    self.open_workspace(ctx, &dir);
                }
            }
            AppAction::OpenRecent(p) => self.open_workspace(ctx, &p),
            AppAction::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        }
    }

    fn new_thesis_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.new_dialog else { return };
        match dialog.show(ctx) {
            crate::new_thesis::DialogResult::Open => {}
            crate::new_thesis::DialogResult::Cancel => self.new_dialog = None,
            crate::new_thesis::DialogResult::Create { root, title, author, template } => match Workspace::create(&root, &title, &author, template) {
                Ok(ws) => {
                    self.new_dialog = None;
                    self.show_workspace(ctx, ws);
                }
                Err(e) => self.toasts.error(e),
            },
            crate::new_thesis::DialogResult::Cloned(root) => {
                self.new_dialog = None;
                self.open_workspace(ctx, &root);
            }
        }
    }

    /// ⌘N, ⌘O and ⌘Q work everywhere, unless a dialog is open.
    fn global_shortcuts(&mut self, ctx: &egui::Context) -> Option<AppAction> {
        let busy = self.new_dialog.is_some() || self.close_dialog || self.ws.as_ref().is_some_and(|w| w.form.is_some() || w.tour.is_some());
        if busy {
            return None;
        }
        use crate::keymap::{Command, pressed};
        if pressed(ctx, Command::NewThesis) {
            Some(AppAction::NewThesis)
        } else if pressed(ctx, Command::OpenThesis) {
            Some(AppAction::OpenThesis)
        } else if pressed(ctx, Command::Quit) {
            Some(AppAction::Quit)
        } else {
            None
        }
    }

    fn save_config(&mut self) {
        if let Err(e) = self.config_file.save(&mut self.config) {
            self.toasts.error(format!("Could not save preferences: {e}"));
        }
    }

    fn apply_style(&mut self, ctx: &egui::Context) {
        let key = (self.config.theme, self.config.ui_zoom.to_bits(), self.config.animations);
        if self.applied_style == Some(key) {
            return;
        }
        crate::theme::apply(ctx, self.config.theme, self.config.ui_zoom, self.config.animations);
        self.applied_style = Some(key);
    }

    fn welcome_ui(&mut self, ui: &mut egui::Ui) -> Option<AppAction> {
        let ctx = ui.ctx().clone();
        let p = crate::theme::current(ui);
        let mut action = None;
        // Theme toggle in the corner, so light mode is reachable before a thesis is open.
        egui::Panel::left("welcome-sidebar")
            .resizable(false)
            .exact_size(56.0)
            .frame(egui::Frame::new().fill(p.sidebar).inner_margin(egui::Margin::symmetric(8, 10)))
            .show_separator_line(false)
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    let menu = icons::sidebar_button(ui, Icon::Menu, false, "Menu", "New, open and quit");
                    egui::Popup::menu(&menu).align(egui::RectAlign::RIGHT_START).show(|ui| {
                        ui.set_min_width(220.0);
                        file_menu_section(ui, &self.config.recent_workspaces, None, &mut action);
                        ui.separator();
                        if ui.add(egui::Button::new("Quit").shortcut_text(shortcut_text(ui.ctx(), crate::keymap::Command::Quit))).clicked() {
                            action = Some(AppAction::Quit);
                        }
                    });
                });
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                    if self.welcome_settings && icons::sidebar_button(ui, Icon::Close, false, "Close settings", "Back to New project and Open").clicked() {
                        self.welcome_settings = false;
                    }
                    if icons::sidebar_button(ui, Icon::Settings, self.welcome_settings, "Settings", "Personalization, editor, shortcuts, AI and help").clicked() {
                        self.welcome_settings = !self.welcome_settings;
                    }
                    let dark = ui.visuals().dark_mode;
                    let (icon, title) = if dark { (Icon::Sun, "Light mode") } else { (Icon::Moon, "Dark mode") };
                    if icons::sidebar_button(ui, icon, false, title, "Switch the colour theme").clicked() {
                        self.config.theme = crate::theme::ThemeChoice::toggled(ui.ctx().theme());
                    }
                });
            });
        if self.welcome_settings {
            self.prefs.app_settings_view(ui, &mut self.config, &mut self.toasts);
            return action;
        }
        egui::CentralPanel::default().show(ui, |ui| {
            let width = 640.0_f32.min(ui.available_width() - 32.0);
            ui.add_space((ui.available_height() * 0.12).min(90.0));
            ui.vertical_centered(|ui| {
                ui.set_max_width(width);
                ui.label(egui::RichText::new("Spine").size(30.0).strong().color(p.text));
                ui.label(egui::RichText::new("Write, compile and organise your projects. Fully offline.").color(p.muted));
                ui.add_space(28.0);
            });
            let card = |ui: &mut egui::Ui, add: &mut dyn FnMut(&mut egui::Ui)| {
                egui::Frame::new()
                    .fill(p.surface)
                    .stroke(egui::Stroke::new(1.0, p.border))
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::same(18))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        add(ui)
                    });
            };
            ui.vertical_centered(|ui| {
                ui.set_max_width(width);
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    card(ui, &mut |ui| {
                        ui.label(egui::RichText::new("New project").size(16.0).strong());
                        ui.label(egui::RichText::new("Start from the full template (title page, chapters, bibliography) or from an empty project.").color(p.muted));
                        ui.add_space(6.0);
                        if icons::accent_button(ui, Icon::Plus, "New project…").clicked() {
                            action = Some(AppAction::NewThesis);
                        }
                    });
                    ui.add_space(12.0);
                    card(ui, &mut |ui| {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Open").size(16.0).strong());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button("Open folder…").clicked() {
                                    action = Some(AppAction::OpenThesis);
                                }
                            });
                        });
                        ui.add_space(4.0);
                        let mut open = None;
                        for path in &self.config.recent_workspaces {
                            let exists = path.is_dir();
                            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                            let parent = path.parent().map(|d| d.display().to_string()).unwrap_or_default();
                            let job = {
                                let mut job = egui::text::LayoutJob::default();
                                let body = egui::TextStyle::Body.resolve(ui.style());
                                let small = egui::TextStyle::Small.resolve(ui.style());
                                job.append(&name, 0.0, egui::TextFormat::simple(body, if exists { p.text } else { p.muted }));
                                job.append(&format!("   {parent}"), 0.0, egui::TextFormat::simple(small, p.muted));
                                job
                            };
                            let r = ui.add_enabled(exists, egui::Button::new(job).frame_when_inactive(false).min_size(egui::vec2(ui.available_width(), 28.0)));
                            if r.clicked() {
                                open = Some(path.clone());
                            }
                        }
                        if self.config.recent_workspaces.is_empty() {
                            ui.label(egui::RichText::new("No recent projects yet").color(p.muted));
                        }
                        if let Some(path) = open {
                            action = Some(AppAction::OpenRecent(path));
                        }
                    });
                    ui.add_space(12.0);
                    ui.label(egui::RichText::new(format!("Preferences are stored in {}", self.config_file.path.display())).small().color(p.muted));
                });
            });
        });
        let _ = &ctx;
        action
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

    #[cfg(test)]
    pub fn shutdown_for_test(&mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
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

impl eframe::App for ThesisApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.apply_style(&ctx);
        if self.keymap.0 != self.config.keybindings {
            self.keymap = (self.config.keybindings.clone(), crate::keymap::Keymap::from_overrides(&self.config.keybindings));
        }
        crate::keymap::install(&ctx, &self.keymap.1);
        let capturing = match &mut self.ws {
            Some(w) => w.prefs.capturing_shortcut(w.view == View::Settings),
            None => self.prefs.capturing_shortcut(self.welcome_settings),
        };
        crate::keymap::set_capturing(&ctx, capturing);
        self.handle_close_request(&ctx);
        let before = self.config.clone();
        let shortcut = self.global_shortcuts(&ctx);
        let action = match &mut self.ws {
            None => {
                self.prefs.poll();
                let action = self.welcome_ui(ui);
                // An update installed from the welcome screen: nothing to save.
                if let Some(target) = self.prefs.update.ready.take() {
                    restart_into(&ctx, &mut self.prefs, &target);
                }
                action
            }
            Some(ws) => ws.ui(ui, &mut self.config),
        };
        if self.config != before {
            if let Some(ws) = &mut self.ws {
                ws.editor.font_size = self.config.editor_font_size;
                ws.editor.wrap = self.config.word_wrap;
                ws.editor.line_numbers = self.config.show_line_numbers;
                ws.editor.hard_wrap = self.config.hard_wrap;
                ws.editor.set_indent(&self.config);
            }
            self.save_config();
        }
        if let Some(action) = action.or(shortcut) {
            self.handle_action(&ctx, action);
        }
        self.new_thesis_dialog(&ctx);
        self.toasts.show(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.shutdown();
    }
}

/// Start the updated app and close this one.
fn restart_into(ctx: &egui::Context, prefs: &mut crate::settings_view::PrefsUi, target: &crate::update::Target) {
    match crate::update::relaunch(target) {
        Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        Err(e) => prefs.update.install_error = Some(format!("The update is installed: quit and reopen Spine to use it. ({e})")),
    }
}

/// A file LaTeX can compile on its own: \documentclass outside a comment
/// near the top.
fn is_whole_document(text: &str) -> bool {
    text.lines().take(300).any(|l| l.trim_start().starts_with("\\documentclass"))
}

/// Vim's mode and the keys typed so far, or the `:` / `/` command line
/// being typed, as vim shows them at the bottom of its window.
fn vim_status(ui: &mut egui::Ui, vim: &crate::vim::Vim, p: &crate::theme::Palette) {
    ui.add(egui::Separator::default().vertical().spacing(12.0));
    if let Some(cmd) = &vim.command {
        // The command line: what's typed plus a caret, in the text colour.
        let r = ui.label(egui::RichText::new(format!("{cmd}\u{258f}")).monospace().color(p.text));
        r.on_hover_text("Enter runs it, Esc cancels");
        return;
    }
    let insert = vim.mode == crate::vim::Mode::Insert;
    let mode = format!("-- {} --", vim.mode_name());
    ui.label(egui::RichText::new(mode).small().monospace().color(if insert { p.success } else { p.accent }));
    let pending = vim.pending();
    if !pending.is_empty() {
        ui.label(egui::RichText::new(pending).monospace().color(p.text));
    }
}
