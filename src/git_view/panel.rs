//! The Source control panel: changes to commit, history, branches and remotes.

use super::*;

impl WsState {
    pub(super) fn git_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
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

    pub(super) fn remotes_section(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, status: &git::RepoStatus) {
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
}
