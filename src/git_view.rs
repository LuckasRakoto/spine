//! Source control view, modelled on VS Code's: commit box, staged and
//! unstaged changes, history with revert / roll back, and remotes. Diffs
//! show in the main area.

use crate::app::WsState;
use crate::git::{self, Event, FileChange};
use crate::icons::{self, Icon};
use crate::theme::{self, Palette};
use egui::{Rect, RichText, Sense, pos2, vec2};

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

fn letter_color(p: &Palette, c: char) -> egui::Color32 {
    match c {
        'M' | 'T' => p.warning,
        'A' | 'U' | 'C' => p.success,
        'D' | '!' => p.error,
        'R' => p.accent,
        _ => p.muted,
    }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Collapsible section header with optional buttons on the right.
fn section(ui: &mut egui::Ui, title: &str, count: Option<usize>, open: &mut bool, buttons: impl FnOnce(&mut egui::Ui)) {
    let p = theme::current(ui);
    ui.add_space(6.0);
    // Buttons first, from the right; the title takes what is left. (A fixed
    // share for the buttons made the row wider than the panel when they
    // needed more, and the panel grew every frame until it filled the window.)
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 22.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        buttons(ui);
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
        let tri = Rect::from_center_size(pos2(rect.left() + 6.0, rect.center().y), vec2(8.0, 8.0));
        let pts = if *open {
            vec![tri.left_top(), tri.right_top(), pos2(tri.center().x, tri.bottom())]
        } else {
            vec![tri.left_top(), pos2(tri.right(), tri.center().y), tri.left_bottom()]
        };
        ui.painter().add(egui::Shape::convex_polygon(pts, p.muted, egui::Stroke::NONE));
        let text = match count {
            Some(n) => format!("{}  {n}", title.to_uppercase()),
            None => title.to_uppercase(),
        };
        ui.painter().text(
            pos2(rect.left() + 16.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            text,
            egui::FontId::proportional(11.5),
            if r.hovered() { p.text } else { p.muted },
        );
        if r.clicked() {
            *open = !*open;
        }
        let _ = r.accessible_name(title);
    });
}

enum RowAction {
    Select,
    Open,
    Stage,
    Unstage,
    Discard,
}

/// One changed file: name, folder, status letter; buttons on hover.
fn change_row(ui: &mut egui::Ui, c: &FileChange, staged: bool, selected: bool) -> Option<RowAction> {
    let p = theme::current(ui);
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    let hovered = ui.rect_contains_pointer(rect);
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 5.0, p.accent_soft);
    } else if hovered {
        painter.rect_filled(rect, 5.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    icons::paint(painter, Rect::from_center_size(pos2(rect.left() + 13.0, rect.center().y), vec2(14.0, 14.0)), Icon::File, p.muted);
    let (dir, name) = match c.path.rsplit_once('/') {
        Some((d, n)) => (d, n),
        None => ("", c.path.as_str()),
    };
    let letter = c.letter(staged);
    let deleted = letter == 'D';
    let name_color = if selected { p.accent } else if deleted { p.muted } else { p.text };
    let x = rect.left() + 26.0;
    let max_w = rect.width() - 26.0 - 90.0;
    let body = egui::TextStyle::Body.resolve(ui.style());
    let name_g = painter.layout(name.to_string(), body, name_color, f32::INFINITY);
    let name_w = name_g.size().x.min(max_w);
    let y = rect.center().y - name_g.size().y / 2.0;
    painter.with_clip_rect(Rect::from_min_max(pos2(x, rect.top()), pos2(x + max_w, rect.bottom()))).galley(pos2(x, y), name_g, name_color);
    if deleted {
        painter.line_segment([pos2(x, rect.center().y), pos2(x + name_w, rect.center().y)], egui::Stroke::new(1.0, p.muted));
    }
    if !dir.is_empty() && name_w + 8.0 < max_w {
        let dir_g = painter.layout_no_wrap(dir.to_string(), egui::FontId::proportional(11.5), p.muted);
        let dx = x + name_w + 8.0;
        let clip = Rect::from_min_max(pos2(dx, rect.top()), pos2(x + max_w, rect.bottom()));
        painter.with_clip_rect(clip).galley(pos2(dx, rect.center().y - dir_g.size().y / 2.0), dir_g, p.muted);
    }
    painter.text(
        pos2(rect.right() - 10.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        letter.to_string(),
        egui::FontId::monospace(12.0),
        letter_color(&p, letter),
    );
    let tooltip = match &c.from {
        Some(from) => format!("{} · {} (from {from})", c.path, git::letter_meaning(letter)),
        None => format!("{} · {}", c.path, git::letter_meaning(letter)),
    };
    let mut action = None;
    if hovered {
        let btns = Rect::from_min_max(pos2(rect.right() - 104.0, rect.top()), pos2(rect.right() - 22.0, rect.bottom()));
        ui.scope_builder(egui::UiBuilder::new().max_rect(btns).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if staged {
                if icons::icon_button(ui, Icon::Minus, "Unstage").clicked() {
                    action = Some(RowAction::Unstage);
                }
            } else {
                if icons::icon_button(ui, Icon::Plus, "Stage").clicked() {
                    action = Some(RowAction::Stage);
                }
                if icons::icon_button(ui, Icon::Undo, "Discard changes").clicked() {
                    action = Some(RowAction::Discard);
                }
            }
            if !deleted && icons::icon_button(ui, Icon::External, "Open file").clicked() {
                action = Some(RowAction::Open);
            }
        });
    }
    let r = r.on_hover_text(tooltip).accessible_name(c.path.clone());
    if action.is_none() && r.clicked() {
        action = Some(RowAction::Select);
    }
    if action.is_none() && r.double_clicked() {
        action = Some(RowAction::Open);
    }
    action
}

enum CommitAction {
    Show,
    Revert,
    Rollback,
}

fn commit_row(ui: &mut egui::Ui, c: &git::Commit, selected: bool, is_head: bool, now: u64) -> Option<CommitAction> {
    let p = theme::current(ui);
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 5.0, p.accent_soft);
    } else if r.hovered() {
        painter.rect_filled(rect, 5.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    // the history line with a dot per commit
    let cx = rect.left() + 12.0;
    painter.line_segment([pos2(cx, rect.top()), pos2(cx, rect.bottom())], egui::Stroke::new(1.5, p.border));
    painter.circle(pos2(cx, rect.top() + 13.0), 4.0, if is_head { p.accent } else { p.panel }, egui::Stroke::new(1.5, if is_head { p.accent } else { p.muted }));
    let x = rect.left() + 26.0;
    let w = rect.width() - 30.0;
    let clip = painter.with_clip_rect(Rect::from_min_max(pos2(x, rect.top()), pos2(x + w, rect.bottom())));
    let mut job = egui::text::LayoutJob::default();
    for r in &c.refs {
        job.append(&format!(" {r} "), 0.0, egui::TextFormat { font_id: egui::FontId::proportional(11.0), color: p.accent, background: p.accent_soft, ..Default::default() });
        job.append(" ", 0.0, egui::TextFormat::simple(egui::FontId::proportional(11.0), p.text));
    }
    job.append(&c.subject, 0.0, egui::TextFormat::simple(egui::TextStyle::Body.resolve(ui.style()), if selected { p.accent } else { p.text }));
    job.wrap.max_rows = 1;
    job.wrap.max_width = w;
    job.wrap.break_anywhere = true;
    let g = ui.fonts_mut(|f| f.layout_job(job));
    clip.galley(pos2(x, rect.top() + 4.0), g, p.text);
    clip.text(
        pos2(x, rect.top() + 24.0),
        egui::Align2::LEFT_TOP,
        format!("{} · {} · {}", c.short, c.author, git::relative_time(now, c.time)),
        egui::FontId::proportional(11.5),
        p.muted,
    );
    let r = r.accessible_name(c.subject.clone()).on_hover_text(format!("{}\n{}\n{}", c.subject, c.hash, crate::library::format_date(c.time)));
    let mut action = None;
    if r.clicked() {
        action = Some(CommitAction::Show);
    }
    r.context_menu(|ui| {
        if ui.button("Revert this commit").on_hover_text("Undo just this commit's changes with a new commit").clicked() {
            action = Some(CommitAction::Revert);
            ui.close();
        }
        if !is_head && ui.button("Roll back to this commit…").on_hover_text("Restore every file to how it was here").clicked() {
            action = Some(CommitAction::Rollback);
            ui.close();
        }
        if ui.button("Copy commit id").clicked() {
            ui.ctx().copy_text(c.hash.clone());
            ui.close();
        }
    });
    action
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
                self.library_locked = None;
                self.mark_library_dirty();
            }
            Err(e) => self.toasts.error(format!("Could not reload the library: {e}")),
        }
        // Whiteboards live in the repository too: take the version git wrote,
        // so the stale copy in memory doesn't overwrite it on the next save.
        // Undo history and selection refer to the old boards, so reset them.
        let (boards, error) = WsState::load_boards(&self.ws);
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
                    self.git.keep_tracked(self.ws.papers_dir());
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

    fn git_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let p = theme::current(ui);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Source control").strong().size(15.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.git.repo.is_some() && icons::icon_button(ui, Icon::Refresh, "Refresh").clicked() {
                    self.git.refresh(ctx);
                }
                if !self.git.busy.is_empty() {
                    ui.spinner().on_hover_text(self.git.busy.join(", "));
                }
            });
        });
        ui.add_space(6.0);

        if !self.git.available() {
            ui.label(RichText::new("Git is not installed").strong());
            ui.label(RichText::new(
                "Version control uses git, which works fully offline. Install it (macOS: run `xcode-select --install`; Windows: Git for Windows) or put a portable git in a folder named `git` next to the app, then reopen the project.",
            ).color(p.muted));
            return;
        }
        if self.git.repo.is_none() {
            ui.label(RichText::new("This project has no version history yet").strong());
            ui.label(RichText::new(
                "Turn on version control to save snapshots (commits) of your project, see exactly what changed, and go back to any earlier version. Everything stays on this computer unless you add a remote.",
            ).color(p.muted));
            ui.add_space(8.0);
            let busy = self.git.busy.iter().any(|b| b == "Initialize");
            if ui.add_enabled_ui(!busy, |ui| icons::accent_button(ui, Icon::Git, "Initialize repository")).inner.clicked() {
                self.git.init(ctx);
            }
            return;
        }
        let Some(status) = self.git.status.clone() else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new("Reading the repository…").color(p.muted));
            });
            if let Some(e) = &self.git.last_error {
                ui.colored_label(p.error, e);
            }
            return;
        };

        // Branch and sync state.
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
            icons::paint(ui.painter(), r, Icon::Git, p.muted);
            let branch = status.branch.clone().unwrap_or_else(|| "detached HEAD".into());
            ui.label(RichText::new(branch).strong());
            let counter = |ui: &mut egui::Ui, icon: Icon, n: u32, color: egui::Color32, hint: String| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 1.0;
                    let (r, _) = ui.allocate_exact_size(vec2(13.0, 13.0), Sense::hover());
                    icons::paint(ui.painter(), r, icon, color);
                    ui.label(RichText::new(n.to_string()).color(color));
                })
                .response
                .on_hover_text(hint);
            };
            if status.ahead > 0 {
                counter(ui, Icon::Upload, status.ahead, p.accent, format!("{} commit(s) not pushed yet", status.ahead));
            }
            if status.behind > 0 {
                counter(ui, Icon::Download, status.behind, p.warning, format!("{} new commit(s) on the remote", status.behind));
            }
            if let Some(up) = &status.upstream {
                ui.label(RichText::new(up).small().color(p.muted));
            }
        });
        ui.add_space(6.0);

        // Who commits: needed once per computer.
        let (name, email) = self.git.identity.clone();
        if name.is_none() || email.is_none() {
            egui::Frame::new().fill(p.surface).stroke(egui::Stroke::new(1.0, p.border)).corner_radius(8.0).inner_margin(10.0).show(ui, |ui| {
                ui.label(RichText::new("Who is writing?").strong());
                ui.label(RichText::new("Git records a name and email with every commit. They stay in this repository.").small().color(p.muted));
                ui.add(egui::TextEdit::singleline(&mut self.git_ui.name).hint_text("Your name").desired_width(f32::INFINITY));
                ui.add(egui::TextEdit::singleline(&mut self.git_ui.email).hint_text("Email").desired_width(f32::INFINITY));
                let ok = !self.git_ui.name.trim().is_empty() && self.git_ui.email.contains('@');
                if ui.add_enabled(ok, egui::Button::new("Save")).clicked() {
                    let (n, e) = (self.git_ui.name.clone(), self.git_ui.email.clone());
                    self.git.run_op(ctx, "Save identity", move |g| g.set_identity(&n, &e).map(|_| String::new()));
                }
            });
            ui.add_space(6.0);
        }

        // Commit box.
        let has_changes = !status.changes.is_empty();
        let staged_n = status.staged().count();
        let r = ui.add(
            egui::TextEdit::multiline(&mut self.git_ui.message)
                .hint_text(crate::keymap::fill(ui.ctx(), "Message ({key:commit} to commit)"))
                .desired_rows(2)
                .desired_width(f32::INFINITY),
        );
        let r = r.accessible_name("Commit message");
        if r.has_focus() && crate::keymap::pressed(ui.ctx(), crate::keymap::Command::Commit) {
            self.git_ui.commit_requested = true;
        }
        let label = if staged_n > 0 { format!("Commit {staged_n} staged") } else { "Commit all".to_string() };
        let can = has_changes && !self.git_ui.message.trim().is_empty();
        ui.add_space(2.0);
        let full = ui.available_width();
        ui.add_enabled_ui(can, |ui| {
            ui.set_min_width(full);
            let b = icons::accent_button(ui, Icon::Check, &label);
            let hint = if !has_changes {
                "No changes to commit"
            } else if staged_n > 0 {
                "Commit the staged changes"
            } else {
                "Stage every change and commit"
            };
            if b.on_hover_text(hint).on_disabled_hover_text(if has_changes { "Write a message first" } else { "No changes to commit" }).clicked() {
                self.git_ui.commit_requested = true;
            }
        });

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let mut row_actions: Vec<(FileChange, bool, RowAction)> = Vec::new();
            let staged: Vec<FileChange> = status.staged().cloned().collect();
            let unstaged: Vec<FileChange> = status.unstaged().cloned().collect();
            let mut stage_all = false;
            let mut unstage_all = false;
            let mut discard_all = false;
            if !staged.is_empty() {
                let mut open = self.git_ui.show_staged;
                section(ui, "Staged changes", Some(staged.len()), &mut open, |ui| {
                    if icons::icon_button(ui, Icon::Minus, "Unstage all").clicked() {
                        unstage_all = true;
                    }
                });
                self.git_ui.show_staged = open;
                if open {
                    for c in &staged {
                        let sel = self.git_ui.selection == Some(GitSelection::File { path: c.path.clone(), staged: true });
                        if let Some(a) = change_row(ui, c, true, sel) {
                            row_actions.push((c.clone(), true, a));
                        }
                    }
                }
            }
            let mut open = self.git_ui.show_changes;
            section(ui, "Changes", Some(unstaged.len()), &mut open, |ui| {
                if !unstaged.is_empty() {
                    if icons::icon_button(ui, Icon::Plus, "Stage all").clicked() {
                        stage_all = true;
                    }
                    if icons::icon_button(ui, Icon::Undo, "Discard all changes").clicked() {
                        discard_all = true;
                    }
                }
            });
            self.git_ui.show_changes = open;
            if open {
                if unstaged.is_empty() && staged.is_empty() {
                    ui.label(RichText::new("Everything is committed.").color(p.muted));
                }
                for c in &unstaged {
                    let sel = self.git_ui.selection == Some(GitSelection::File { path: c.path.clone(), staged: false });
                    if let Some(a) = change_row(ui, c, false, sel) {
                        row_actions.push((c.clone(), false, a));
                    }
                }
            }
            if stage_all {
                self.save_all();
                self.git.run_op(ctx, "Stage", |g| g.stage_all().map(|_| String::new()));
            }
            if unstage_all {
                let paths: Vec<String> = staged.iter().map(|c| c.path.clone()).collect();
                let unborn = status.unborn;
                self.git.run_op(ctx, "Unstage", move |g| g.unstage(&paths, unborn).map(|_| String::new()));
            }
            if discard_all {
                self.git_ui.confirm = Some(GitConfirm::DiscardAll);
            }
            for (c, staged, a) in row_actions {
                match a {
                    RowAction::Select => self.load_git_selection(ctx, GitSelection::File { path: c.path.clone(), staged }),
                    RowAction::Open => {
                        let path = self.git.repo.as_ref().map(|g| g.dir.join(&c.path));
                        if let Some(path) = path {
                            if crate::workspace::is_text_file(&path) {
                                self.open_file(&path, None);
                                self.view = crate::app::View::Write;
                            } else {
                                let _ = crate::fsutil::open_external(&path);
                            }
                        }
                    }
                    RowAction::Stage => {
                        self.save_all();
                        self.git.run_op(ctx, "Stage", move |g| g.stage(std::slice::from_ref(&c.path)).map(|_| String::new()));
                    }
                    RowAction::Unstage => {
                        let unborn = status.unborn;
                        self.git.run_op(ctx, "Unstage", move |g| g.unstage(std::slice::from_ref(&c.path), unborn).map(|_| String::new()));
                    }
                    RowAction::Discard => self.git_ui.confirm = Some(GitConfirm::Discard(c)),
                }
            }

            // History.
            let mut open = self.git_ui.show_history;
            section(ui, "History", Some(self.git.log.len()), &mut open, |_| {});
            self.git_ui.show_history = open;
            if open {
                if self.git.log.is_empty() {
                    ui.label(RichText::new("No commits yet. Your first commit saves a snapshot of the whole project.").color(p.muted));
                }
                let now = now_secs();
                let mut action = None;
                for (i, c) in self.git.log.iter().enumerate() {
                    let sel = self.git_ui.selection == Some(GitSelection::Commit { hash: c.hash.clone() });
                    if let Some(a) = commit_row(ui, c, sel, i == 0, now) {
                        action = Some((c.clone(), a));
                    }
                }
                if let Some((c, a)) = action {
                    match a {
                        CommitAction::Show => self.load_git_selection(ctx, GitSelection::Commit { hash: c.hash }),
                        CommitAction::Revert => {
                            self.before_git_change();
                            let hash = c.hash.clone();
                            self.git.run_op(ctx, "Revert", move |g| g.revert(&hash).map(|_| format!("Reverted “{}”", c.subject)));
                        }
                        CommitAction::Rollback => self.git_ui.confirm = Some(GitConfirm::Rollback { hash: c.hash, subject: c.subject }),
                    }
                }
                if !self.git.log.is_empty() {
                    ui.label(RichText::new("Right-click a commit to revert it or roll back to it.").small().color(p.muted));
                }
            }

            // Remotes.
            let mut open = self.git_ui.show_remotes;
            section(ui, "Remotes", Some(self.git.remotes.len()), &mut open, |_| {});
            self.git_ui.show_remotes = open;
            if open {
                self.remotes_section(ui, ctx, &status);
            }
        });
    }

    fn remotes_section(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, status: &git::RepoStatus) {
        let p = theme::current(ui);
        let remotes = self.git.remotes.clone();
        if remotes.is_empty() {
            ui.label(RichText::new("A remote is a copy elsewhere (GitHub, GitLab, a server or a USB drive) you can push your commits to as a backup.").color(p.muted));
        }
        for r in &remotes {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&r.name).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icons::icon_button(ui, Icon::Close, &format!("Remove remote {}", r.name)).clicked() {
                        self.git_ui.confirm = Some(GitConfirm::RemoveRemote(r.name.clone()));
                    }
                    ui.add(egui::Label::new(RichText::new(&r.url).small().color(p.muted)).truncate());
                });
            });
        }
        if let Some(first) = remotes.first() {
            ui.horizontal(|ui| {
                let busy_ops = self.git.busy.clone();
                let busy = |w: &str| busy_ops.iter().any(|b| b == w);
                let push_hint = if status.upstream.is_some() {
                    format!("Upload your commits ({} to push)", status.ahead)
                } else {
                    format!("Upload this branch to {} for the first time", first.name)
                };
                if ui.add_enabled_ui(!busy("Push") && !status.unborn, |ui| icons::accent_button(ui, Icon::Upload, "Push")).inner.on_hover_text(push_hint).clicked() {
                    let (name, st) = (first.name.clone(), status.clone());
                    self.git.run_op(ctx, "Push", move |g| g.push(&name, &st));
                }
                let can_pull = status.upstream.is_some() && !busy("Pull");
                let pull_hint = "Download new commits. Changes you haven't committed are kept, commits on both sides are combined, and Spine merges its library and settings itself.";
                if ui.add_enabled_ui(can_pull, |ui| icons::secondary_button(ui, Icon::Download, "Pull")).inner.on_hover_text(pull_hint).on_disabled_hover_text("Push once first to link the branch").clicked() {
                    self.before_git_change();
                    let driver = git::merge_driver_exe();
                    self.git.run_op(ctx, "Pull", move |g| g.pull(driver.as_deref()));
                }
                if ui.add_enabled_ui(!busy("Fetch"), |ui| icons::secondary_button(ui, Icon::Refresh, "Fetch")).inner.on_hover_text("Check the remote for new commits").clicked() {
                    self.git.run_op(ctx, "Fetch", |g| g.fetch());
                }
            });
        }
        ui.add_space(6.0);
        ui.label(RichText::new("Add a remote").small().color(p.muted));
        if self.git_ui.new_remote_name.is_empty() && remotes.is_empty() {
            self.git_ui.new_remote_name = "origin".into();
        }
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.git_ui.new_remote_name).hint_text("name").desired_width(70.0));
            // Add on the right, the address in what is left (never wider).
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let ok = git::is_valid_remote_name(self.git_ui.new_remote_name.trim()) && git::is_plausible_remote_url(&self.git_ui.new_remote_url);
                if ui.add_enabled(ok, egui::Button::new("Add")).clicked() {
                    let (n, u) = (self.git_ui.new_remote_name.trim().to_string(), self.git_ui.new_remote_url.trim().to_string());
                    self.git_ui.new_remote_name.clear();
                    self.git_ui.new_remote_url.clear();
                    self.git.run_op(ctx, "Add remote", move |g| g.add_remote(&n, &u).map(|_| format!("Added remote {n}")));
                }
                ui.add(egui::TextEdit::singleline(&mut self.git_ui.new_remote_url).hint_text("https://… or git@host:me/project.git").desired_width(f32::INFINITY));
            });
        });
        ui.label(RichText::new("Push, pull and fetch are the only actions that use the network. Sign-in uses your git credentials or SSH key.").small().color(p.muted));
    }

    fn git_diff_area(&mut self, ui: &mut egui::Ui) {
        let p = theme::current(ui);
        let Some(sel) = self.git_ui.selection.clone() else {
            ui.centered_and_justified(|ui| {
                ui.label(RichText::new("Select a changed file or a commit to see what changed.").color(p.muted));
            });
            return;
        };
        ui.horizontal(|ui| {
            match &sel {
                GitSelection::File { path, staged } => {
                    ui.label(RichText::new(path).strong());
                    ui.label(RichText::new(if *staged { "staged" } else { "working tree" }).small().color(p.muted));
                }
                GitSelection::Commit { hash } => {
                    let subject = self.git.log.iter().find(|c| c.hash == *hash).map(|c| c.subject.clone()).unwrap_or_default();
                    ui.label(RichText::new(subject).strong());
                    ui.label(RichText::new(&hash[..hash.len().min(10)]).small().monospace().color(p.muted));
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::icon_button(ui, Icon::Close, "Close").clicked() {
                    self.git_ui.selection = None;
                    self.git_ui.diff = None;
                }
            });
        });
        ui.separator();
        let key = sel.key();
        let text = match &self.git_ui.diff {
            Some((k, t)) if *k == key => t.clone(),
            _ => {
                ui.spinner();
                return;
            }
        };
        let text = match text {
            Ok(t) if t.trim().is_empty() => {
                ui.label(RichText::new("No textual changes.").color(p.muted));
                return;
            }
            Ok(t) => t,
            Err(e) => {
                ui.colored_label(p.error, e);
                return;
            }
        };
        let lines: Vec<&str> = text.lines().take(50_000).collect();
        let row_h = ui.text_style_height(&egui::TextStyle::Monospace) + 2.0;
        let add_bg = p.success.gamma_multiply(0.14);
        let del_bg = p.error.gamma_multiply(0.14);
        egui::ScrollArea::both().auto_shrink([false, false]).show_rows(ui, row_h, lines.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for line in &lines[range] {
                let (color, bg) = if line.starts_with("+++") || line.starts_with("---") || line.starts_with("diff ") || line.starts_with("index ") {
                    (p.muted, None)
                } else if line.starts_with('+') {
                    (p.success, Some(add_bg))
                } else if line.starts_with('-') {
                    (p.error, Some(del_bg))
                } else if line.starts_with("@@") {
                    (p.accent, None)
                } else {
                    (p.text, None)
                };
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().max(800.0), row_h), Sense::hover());
                if let Some(bg) = bg {
                    ui.painter().rect_filled(rect, 0.0, bg);
                }
                ui.painter().text(pos2(rect.left() + 6.0, rect.center().y), egui::Align2::LEFT_CENTER, *line, egui::FontId::monospace(12.5), color);
            }
        });
    }

    fn git_confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some(confirm) = self.git_ui.confirm.clone() else { return };
        let mut close = false;
        let mut go = false;
        egui::Modal::new(egui::Id::unique("git-confirm")).show(ctx, |ui| {
            ui.set_max_width(440.0);
            let p = theme::current(ui);
            let (title, body, button): (String, String, &str) = match &confirm {
                GitConfirm::Discard(c) if c.is_untracked() => (
                    format!("Delete {}?", c.path),
                    "This file was never committed, so discarding it deletes it permanently. This cannot be undone.".into(),
                    "Delete file",
                ),
                GitConfirm::Discard(c) => (
                    format!("Discard changes to {}?", c.path),
                    "The file goes back to its last committed version. Your uncommitted edits to it are lost.".into(),
                    "Discard changes",
                ),
                GitConfirm::DiscardAll => (
                    "Discard all changes?".into(),
                    "Every file goes back to the last commit and files that were never committed are deleted. This cannot be undone.".into(),
                    "Discard all",
                ),
                GitConfirm::Rollback { hash, subject } => (
                    format!("Roll back to “{subject}”?"),
                    format!(
                        "Every file is restored to how it was at commit {}. Later commits are kept on a backup branch and uncommitted changes are stashed, so you can get them back.",
                        &hash[..hash.len().min(8)]
                    ),
                    "Roll back",
                ),
                GitConfirm::RemoveRemote(name) => (
                    format!("Remove the remote “{name}”?"),
                    "Only the link is removed. Nothing is deleted on the remote or on this computer.".into(),
                    "Remove",
                ),
            };
            ui.label(RichText::new(title).strong().size(16.0));
            ui.add_space(4.0);
            ui.label(RichText::new(body).color(p.muted));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    close = true;
                }
                let danger = matches!(confirm, GitConfirm::Discard(_) | GitConfirm::DiscardAll);
                let fill = if danger { p.error } else { p.accent };
                if ui.add(egui::Button::new(RichText::new(button).color(egui::Color32::WHITE)).fill(fill)).clicked() {
                    go = true;
                }
            });
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                close = true;
            }
        });
        if go {
            match confirm {
                GitConfirm::Discard(c) => {
                    self.before_git_change();
                    self.git.run_op(ctx, "Discard", move |g| g.discard(&c).map(|_| String::new()));
                }
                GitConfirm::DiscardAll => {
                    self.before_git_change();
                    let changes: Vec<FileChange> = self.git.status.as_ref().map(|s| s.unstaged().cloned().collect()).unwrap_or_default();
                    self.git.run_op(ctx, "Discard", move |g| {
                        for c in &changes {
                            g.discard(c)?;
                        }
                        Ok(format!("Discarded {} change(s)", changes.len()))
                    });
                }
                GitConfirm::Rollback { hash, subject } => {
                    self.before_git_change();
                    self.git.run_op(ctx, "Roll back", move |g| {
                        g.rollback(&hash).map(|r| {
                            let mut msg = format!("Rolled back to “{subject}”. Previous state saved on branch {}", r.backup);
                            if r.stashed {
                                msg.push_str("; uncommitted changes are in the stash");
                            }
                            msg
                        })
                    });
                }
                GitConfirm::RemoveRemote(name) => {
                    self.git.run_op(ctx, "Remove remote", move |g| g.remove_remote(&name).map(|_| format!("Removed remote {name}")));
                }
            }
            close = true;
        }
        if close {
            self.git_ui.confirm = None;
        }
    }
}
