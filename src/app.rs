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

mod closing;
mod compile;
mod dialogs;
mod figures;
mod find_keys;
mod project;
mod rename;
mod shortcuts;
mod sidebar;
mod status_bar;
mod toasts;
mod welcome;

use closing::restart_into;
use shortcuts::shortcut_text;
use sidebar::{file_menu_section, recent_name, recent_row};

pub use toasts::Toasts;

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
    Calendar,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftTab {
    Files,
    Outline,
    Todos,
    Search,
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
    pub(crate) last_tree_refresh: Instant,
    last_disk_check: Instant,
    pub left_tab: LeftTab,
    /// Search and replace across the project (the Search tab).
    pub search: crate::search_view::SearchUi,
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
    /// A label or citation key being renamed.
    pub rename: Option<rename::RenameDialog>,
    pub git: crate::git::GitState,
    pub git_ui: crate::git_view::GitUi,
    pub boards: crate::whiteboard::Whiteboards,
    /// Where the view of each board is remembered.
    pub board_places: std::path::PathBuf,
    pub board_ui: crate::whiteboard_view::BoardUi,
    pub graph: crate::grapher::Graph,
    pub graph_ui: crate::grapher_view::GraphUi,
    /// The days worked on the project.
    pub worklog: crate::calendar::worklog::WorkLog,
    pub cal_ui: crate::calendar_view::CalendarUi,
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
        let board_places = crate::whiteboard_view::places::path(ctx);
        let (boards, boards_error) = WsState::load_boards(&ws, &board_places);
        let (graph, graph_error) = WsState::load_graph(&ws);
        if let Some(e) = &graph_error {
            toasts.error(format!("Could not read the grapher — it will not be modified until fixed: {e}"));
        }
        let (worklog, worklog_error) = WsState::load_worklog(&ws);
        if let Some(e) = &worklog_error {
            toasts.error(format!("Could not read the work log — it will not be modified until fixed: {e}"));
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
            search: Default::default(),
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
            rename: None,
            git: crate::git::GitState::new(&ws.root),
            git_ui: Default::default(),
            boards,
            board_places,
            board_ui: crate::whiteboard_view::BoardUi::with_lock(boards_error),
            graph,
            graph_ui: crate::grapher_view::GraphUi::with_lock(graph_error),
            worklog,
            cal_ui: crate::calendar_view::CalendarUi::with_lock(worklog_error),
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
        s.load_dictionary();
        s.load_chats();
        s.editor.hard_wrap = cfg.hard_wrap;
        s.editor.set_indent(cfg);
        s.sync_bib_on_open();
        s.keep_tracked();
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
            View::Library => self.library_view(ui, cfg),
            View::Grapher => self.grapher_view(ui),
            View::Whiteboard => self.whiteboard_view(ui),
            View::Git => self.git_view(ui),
            View::Calendar => self.calendar_view(ui, cfg),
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
        self.rename_dialog(&ctx);
        self.close_tab_dialog(&ctx);
        self.toasts.show(&ctx);
        self.run_tour(&ctx, cfg);
        self.finish_update(&ctx);
        action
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
    /// The keymap, and the `config.keybindings` and sidebar tools it was built
    /// from (rebuilt when they change).
    keymap: ((crate::keymap::Overrides, Vec<crate::keymap::Command>), crate::keymap::Keymap),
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
}

impl eframe::App for ThesisApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.apply_style(&ctx);
        let tools = self.config.numbered_commands();
        if self.keymap.0.0 != self.config.keybindings || self.keymap.0.1 != tools {
            self.keymap = ((self.config.keybindings.clone(), tools), self.config.keymap());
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
