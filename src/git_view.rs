//! Source control view, modelled on VS Code's: commit box, staged and
//! unstaged changes, history with revert / roll back, and remotes. Diffs
//! show in the main area.

use crate::app::WsState;
use crate::git::{self, Event, FileChange};
use crate::icons::{self, Icon};
use crate::theme;
use egui::{RichText, Sense, pos2, vec2};

mod dialogs;
mod panel;
mod rows;

use rows::*;

/// What the main area shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitSelection {
    File { path: String, staged: bool },
    Commit { hash: String },
}

impl GitSelection {
    fn key(&self) -> String {
        match self {
            GitSelection::File { path, staged } => format!("file:{staged}:{path}"),
            GitSelection::Commit { hash } => format!("commit:{hash}"),
        }
    }
}

/// Actions that need a confirmation first.
#[derive(Debug, Clone)]
pub enum GitConfirm {
    Discard(FileChange),
    DiscardAll,
    Rollback { hash: String, subject: String },
    RemoveRemote(String),
}

#[derive(Default)]
pub struct GitUi {
    pub message: String,
    pub selection: Option<GitSelection>,
    /// (selection key, text) of the loaded diff.
    pub diff: Option<(String, Result<String, String>)>,
    pub confirm: Option<GitConfirm>,
    pub show_staged: bool,
    pub show_changes: bool,
    pub show_history: bool,
    pub show_remotes: bool,
    pub new_remote_name: String,
    pub new_remote_url: String,
    pub name: String,
    pub email: String,
    pub commit_requested: bool,
    initialized: bool,
}

impl GitUi {
    fn init_defaults(&mut self) {
        if !self.initialized {
            self.initialized = true;
            self.show_staged = true;
            self.show_changes = true;
            self.show_history = true;
            self.show_remotes = true;
        }
    }
}

impl WsState {
    /// Save everything before git changes files on disk.
    fn before_git_change(&mut self) {
        self.save_all();
        self.save_library_now();
    }

    /// Pick up files git changed: library, open documents, file tree.
    pub fn after_git_change(&mut self) {
        match crate::library::Library::load(&self.ws.library_path()) {
            Ok(lib) => {
                self.library = lib;
                self.lib_ui.history = Default::default();
                self.library_locked = None;
                self.library_changed();
            }
            Err(e) => self.toasts.error(format!("Could not reload the library: {e}")),
        }
        // Whiteboards live in the repository too: take the version git wrote,
        // so the stale copy in memory doesn't overwrite it on the next save.
        // Undo history and selection refer to the old boards, so reset them.
        let (boards, error) = WsState::load_boards(&self.ws, &self.board_places);
        if let Some(e) = &error {
            self.toasts.error(format!("Could not reload the whiteboards: {e}"));
        }
        self.boards = boards;
        self.board_ui = crate::whiteboard_view::BoardUi::with_lock(error);
        let (graph, error) = WsState::load_graph(&self.ws);
        if let Some(e) = &error {
            self.toasts.error(format!("Could not reload the grapher: {e}"));
        }
        self.graph = graph;
        self.graph_ui = crate::grapher_view::GraphUi::with_lock(error);
        let (worklog, error) = WsState::load_worklog(&self.ws);
        if let Some(e) = &error {
            self.toasts.error(format!("Could not reload the work log: {e}"));
        }
        self.worklog = worklog;
        self.cal_ui.locked = error;
        self.cal_ui.dirty = None;
        match crate::snippets::load(&self.ws.root) {
            Ok(s) => {
                self.editor.snippets = s;
                self.snippets_locked = None;
            }
            Err(e) => {
                self.toasts.error(format!("Could not reload the snippets: {e}"));
                self.snippets_locked = Some(e);
            }
        }
        self.load_dictionary();
        for d in &mut self.editor.docs {
            let _ = d.reload_if_changed();
        }
        self.refresh_tree();
        self.request_scan();
    }

    /// Handle finished git work (called every frame).
    pub fn poll_git(&mut self, ctx: &egui::Context) {
        let every = if self.view == crate::app::View::Git { 3 } else { 15 };
        self.git.refresh_if_due(ctx, std::time::Duration::from_secs(every));
        for ev in self.git.poll(ctx) {
            match ev {
                Event::Done { what, result } => {
                    match result {
                        Ok(msg) => {
                            if !msg.is_empty() {
                                self.toasts.info(msg);
                            }
                        }
                        Err(e) => self.toasts.error(format!("{what}: {e}")),
                    }
                    if matches!(what.as_str(), "Discard" | "Revert" | "Roll back" | "Pull") {
                        self.after_git_change();
                    }
                    // the shown diff may be outdated
                    if let Some(sel) = self.git_ui.selection.clone() {
                        self.load_git_selection(ctx, sel);
                    }
                }
                Event::Initialized(Ok(_)) => {
                    self.keep_tracked();
                    self.toasts.info("Version control is on. Make your first commit.");
                }
                Event::Initialized(Err(e)) => self.toasts.error(format!("Could not create the repository: {e}")),
                Event::Diff { key, text } => {
                    if self.git_ui.selection.as_ref().map(GitSelection::key) == Some(key.clone()) {
                        self.git_ui.diff = Some((key, text));
                    }
                }
                Event::Refreshed { .. } => {}
            }
        }
    }

    fn load_git_selection(&mut self, ctx: &egui::Context, sel: GitSelection) {
        let key = sel.key();
        self.git_ui.selection = Some(sel.clone());
        match sel {
            GitSelection::File { path, staged } => {
                let change = self.git.status.as_ref().and_then(|s| s.changes.iter().find(|c| c.path == path).cloned());
                match change {
                    Some(c) => self.git.load_diff(ctx, key, move |g| g.file_diff(&c, staged)),
                    None => {
                        self.git_ui.selection = None;
                        self.git_ui.diff = None;
                    }
                }
            }
            GitSelection::Commit { hash } => self.git.load_diff(ctx, key, move |g| g.show(&hash)),
        }
    }

    fn do_commit(&mut self, ctx: &egui::Context) {
        let Some(st) = &self.git.status else { return };
        if st.changes.is_empty() {
            self.toasts.info("Nothing to commit");
            return;
        }
        let msg = self.git_ui.message.trim().to_string();
        if msg.is_empty() {
            self.toasts.error("Write a short message describing the changes");
            return;
        }
        let all = !st.has_staged();
        self.save_all();
        self.save_library_now();
        self.git_ui.message.clear();
        self.git.run_op(ctx, "Commit", move |g| g.commit(&msg, all).map(|h| format!("Committed {h}")));
    }

    pub fn git_view(&mut self, ui: &mut egui::Ui) {
        self.git_ui.init_defaults();
        let ctx = ui.ctx().clone();
        let p = theme::current(ui);
        // Never more than 60 % of the window: the diff needs the rest.
        let most = (ui.available_width() * 0.6).max(260.0);
        let share = theme::Share::left("git-panel", 0.23);
        let panel = share
            .panel()
            .min_size(260.0)
            .max_size(most)
            .frame(egui::Frame::new().fill(p.panel).inner_margin(egui::Margin { left: 12, right: 10, top: 12, bottom: 8 }));
        share.show(panel, ui, |ui| self.git_panel(ui, &ctx));
        egui::CentralPanel::default().show(ui, |ui| self.git_diff_area(ui));
        self.git_confirm_dialog(&ctx);
        if std::mem::take(&mut self.git_ui.commit_requested) {
            self.do_commit(&ctx);
        }
    }
}
