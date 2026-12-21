//! The diff of the selected change, and the confirmations before discarding,
//! rolling back or pulling.

use super::*;

impl WsState {
    pub(super) fn git_diff_area(&mut self, ui: &mut egui::Ui) {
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

    pub(super) fn git_confirm_dialog(&mut self, ctx: &egui::Context) {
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
