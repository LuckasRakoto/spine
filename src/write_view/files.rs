//! The Files tab: the project's tree, its right-click menu, and creating,
//! renaming, moving and deleting files.

use super::*;

/// A name field with OK / Cancel. The name (without its extension, for a
/// file) is selected when the dialog opens. Some(true) when confirmed.
pub(super) fn name_field(ui: &mut egui::Ui, name: &mut String, focus: &mut bool, keep_ext: bool) -> Option<bool> {
    let id = ui.make_persistent_id("file-name-field");
    let mut out = egui::TextEdit::singleline(name).id(id).desired_width(f32::INFINITY).show(ui);
    if *focus {
        *focus = false;
        out.response.request_focus();
        let end = match name.rsplit_once('.') {
            Some((stem, _)) if keep_ext && !stem.is_empty() => stem.chars().count(),
            _ => name.chars().count(),
        };
        out.state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(end))));
        out.state.store(ui.ctx(), id);
    }
    let problem = crate::file_ops::check_name(name).err();
    if let Some(e) = &problem {
        ui.label(RichText::new(e).small().color(crate::theme::current(ui).error));
    }
    let enter = out.response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    ui.add_space(8.0);
    let mut done = None;
    ui.horizontal(|ui| {
        if ui.add_enabled(problem.is_none(), egui::Button::new("OK")).clicked() || (enter && problem.is_none()) {
            done = Some(true);
        }
        if ui.button("Cancel").clicked() {
            done = Some(false);
        }
    });
    done
}

/// The folder a path is in, as a tree path ("" for the thesis folder).
pub(super) fn parent_rel(rel: &str) -> String {
    rel.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default()
}

pub(super) fn menu_item(ui: &mut egui::Ui, label: &str, enabled: bool, a: impl FnOnce() -> TreeAction, action: &mut Option<TreeAction>) {
    if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
        *action = Some(a());
        ui.close();
    }
}

/// Right-click menu of a file or folder in the tree.
pub(super) fn entry_menu(ui: &mut egui::Ui, n: &FileNode, main: &str, can_paste: bool, action: &mut Option<TreeAction>) {
    let rel = &n.rel;
    let r = || rel.clone();
    if n.is_dir {
        menu_item(ui, "New file…", true, || TreeAction::NewFile(r()), action);
        menu_item(ui, "New folder…", true, || TreeAction::NewFolder(r()), action);
    } else {
        if rel.ends_with(".tex") && rel != main {
            menu_item(ui, "Set as main file", true, || TreeAction::SetMain(r()), action);
        }
        menu_item(ui, "Open with system app", true, || TreeAction::OpenExternal(r()), action);
        if crate::workspace::is_text_file(std::path::Path::new(rel)) {
            menu_item(ui, "Add to Chatbot", true, || TreeAction::AddToAssistant(r()), action);
        }
    }
    ui.separator();
    menu_item(ui, "Cut", true, || TreeAction::Cut(r()), action);
    menu_item(ui, "Copy", true, || TreeAction::Copy(r()), action);
    let into = if n.is_dir { rel.clone() } else { parent_rel(rel) };
    menu_item(ui, "Paste", can_paste, || TreeAction::Paste(into), action);
    menu_item(ui, "Duplicate", true, || TreeAction::Duplicate(r()), action);
    ui.separator();
    menu_item(ui, "Copy path", true, || TreeAction::CopyPath(r()), action);
    menu_item(ui, "Copy relative path", true, || TreeAction::CopyRelPath(r()), action);
    ui.separator();
    menu_item(ui, "Rename…", true, || TreeAction::Rename(r()), action);
    menu_item(ui, &format!("Move to {}", crate::file_ops::trash_name()), true, || TreeAction::Delete(r()), action);
    ui.separator();
    menu_item(ui, crate::file_ops::reveal_label(), true, || TreeAction::Reveal(r()), action);
}

pub(super) fn tree_ui(ui: &mut egui::Ui, nodes: &[FileNode], main: &str, active: Option<&str>, cut: Option<&str>, can_paste: bool, action: &mut Option<TreeAction>) {
    for n in nodes {
        let is_cut = cut == Some(n.rel.as_str());
        if n.is_dir {
            let title = if is_cut { RichText::new(&n.name).weak() } else { RichText::new(&n.name) };
            let r = egui::CollapsingHeader::new(title).id_salt(&n.rel).default_open(true).show(ui, |ui| {
                tree_ui(ui, &n.children, main, active, cut, can_paste, action);
            });
            r.header_response.context_menu(|ui| entry_menu(ui, n, main, can_paste, action));
        } else {
            let mut text = RichText::new(&n.name);
            if n.rel == main {
                text = text.strong();
            }
            if is_cut {
                text = text.weak();
            }
            let r = icons::list_row(ui, Icon::File, text, active == Some(n.rel.as_str()));
            let r = if n.rel == main { r.on_hover_text("Main file (this is what gets compiled)") } else { r };
            if r.clicked() {
                *action = Some(TreeAction::Open(n.rel.clone()));
            }
            r.context_menu(|ui| entry_menu(ui, n, main, can_paste, action));
        }
    }
}

/// A row that scrolls sideways when it doesn't fit, with a fade on the
/// edge where something is cut off, so it's clear there is more.
pub(super) fn tools_strip(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    // A plain mouse wheel scrolls it too, without holding Shift.
    ui.style_mut().always_scroll_the_only_direction = true;
    let out = egui::ScrollArea::horizontal()
        .id_salt("editor-tools")
        .auto_shrink([false, true])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
        // Left to right explicitly: `horizontal` would follow a right-to-left
        // layout around it.
        .show(ui, |ui| ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), add));
    let (view, offset, content) = (out.inner_rect, out.state.clamped_offset().x, out.content_size.x);
    let bg = ui.visuals().panel_fill;
    if offset + view.width() < content - 1.0 {
        fade(ui.painter(), egui::Rect::from_min_max(egui::pos2(view.right() - 28.0, view.top()), view.max), bg, false);
    }
    if offset > 1.0 {
        fade(ui.painter(), egui::Rect::from_min_max(view.min, egui::pos2(view.left() + 28.0, view.bottom())), bg, true);
    }
}

/// A horizontal fade from transparent to `color`: towards the right edge,
/// or the left one when `left`.
pub(super) fn fade(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32, left: bool) {
    let clear = egui::Color32::TRANSPARENT;
    let (l, r) = if left { (color, clear) } else { (clear, color) };
    let mut mesh = egui::Mesh::default();
    for (pos, c) in [(rect.left_top(), l), (rect.right_top(), r), (rect.right_bottom(), r), (rect.left_bottom(), l)] {
        mesh.colored_vertex(pos, c);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

impl WsState {
    pub(super) fn files_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if icons::icon_button(ui, Icon::Plus, "New file").clicked() {
                self.new_file_name = Some("chapters/new-chapter.tex".into());
            }
            if icons::icon_button(ui, Icon::Refresh, "Refresh").clicked() {
                self.refresh_tree();
            }
            if icons::icon_button(ui, Icon::Folder, "Show the project folder in Finder").clicked() {
                let _ = crate::fsutil::open_external(&self.ws.root);
            }
        });
        if let Some(name) = &mut self.new_file_name {
            let mut create = false;
            let mut cancel = false;
            ui.horizontal(|ui| {
                let r = ui.add(egui::TextEdit::singleline(name).desired_width((ui.available_width() - 50.0).clamp(60.0, 150.0)));
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    create = true;
                }
                if ui.small_button("✔").clicked() {
                    create = true;
                }
                if ui.small_button("✖").clicked() {
                    cancel = true;
                }
            });
            if create {
                let mut rel = name.trim().trim_start_matches('/').to_string();
                if !rel.contains('.') {
                    rel.push_str(".tex");
                }
                let path = crate::fsutil::normalize(&self.ws.root.join(&rel));
                if !path.starts_with(&self.ws.root) || rel.contains("..") {
                    self.toasts.error("New files must be inside the project folder");
                } else if path.exists() {
                    self.open_file(&path, None);
                } else {
                    let initial = if rel.ends_with(".tex") { "\\chapter{New chapter}\n\n".to_string() } else { String::new() };
                    let result = path.parent().map(std::fs::create_dir_all).transpose().and_then(|_| std::fs::write(&path, initial));
                    match result {
                        Ok(()) => {
                            self.refresh_tree();
                            self.open_file(&path, None);
                            if rel.ends_with(".tex") {
                                let stem = rel.trim_end_matches(".tex");
                                self.toasts.info(format!("Created {rel}. Add \\include{{{stem}}} to {}.", self.ws.settings.main_file));
                            }
                        }
                        Err(e) => self.toasts.error(format!("{rel}: {e}")),
                    }
                }
                self.new_file_name = None;
            } else if cancel {
                self.new_file_name = None;
            }
        }
        ui.add_space(4.0);
        let active = self.editor.active_doc().map(|d| d.rel.clone());
        let mut action = None;
        let cut = self.file_clip.as_ref().filter(|c| c.cut).map(|c| self.ws.rel(&c.path));
        let can_paste = self.file_clip.as_ref().is_some_and(|c| c.path.exists());
        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
            tree_ui(ui, &self.file_tree, &self.ws.settings.main_file, active.as_deref(), cut.as_deref(), can_paste, &mut action);
            // Right-click below the files: the thesis folder itself.
            let rest = ui.allocate_response(ui.available_size().max(egui::vec2(0.0, 40.0)), egui::Sense::click());
            rest.context_menu(|ui| {
                menu_item(ui, "New file…", true, || TreeAction::NewFile(String::new()), &mut action);
                menu_item(ui, "New folder…", true, || TreeAction::NewFolder(String::new()), &mut action);
                menu_item(ui, "Paste", can_paste, || TreeAction::Paste(String::new()), &mut action);
                ui.separator();
                menu_item(ui, crate::file_ops::reveal_label(), true, || TreeAction::Reveal(String::new()), &mut action);
            });
        });
        if let Some(a) = action {
            self.tree_action(ui.ctx(), a);
        }
        self.file_dialog_ui(ui.ctx());
    }

    pub(super) fn tree_action(&mut self, ctx: &egui::Context, a: TreeAction) {
        use crate::file_ops;
        match a {
            TreeAction::Open(rel) => {
                let p = self.ws.root.join(&rel);
                self.open_file(&p, None);
            }
            TreeAction::AddToAssistant(rel) => self.add_file_to_assistant(&rel),
            TreeAction::SetMain(rel) => {
                self.ws.settings.main_file = rel;
                self.ws.settings.compile_open_file = false;
                if let Err(e) = self.ws.save_settings() {
                    self.toasts.error(format!("Could not save the project settings: {e}"));
                }
                self.request_scan();
            }
            TreeAction::OpenExternal(rel) => {
                let _ = crate::fsutil::open_external(&self.tree_path(&rel));
            }
            TreeAction::Reveal(rel) => {
                if let Err(e) = file_ops::reveal(&self.tree_path(&rel)) {
                    self.toasts.error(e);
                }
            }
            TreeAction::NewFile(dir) => {
                self.new_file_name = Some(if dir.is_empty() { "untitled.tex".into() } else { format!("{dir}/untitled.tex") });
            }
            TreeAction::NewFolder(dir) => {
                self.file_dialog = Some(FileDialog::NewFolder { dir: self.tree_path(&dir), name: "New folder".into(), focus: true });
            }
            TreeAction::Cut(rel) | TreeAction::Copy(rel) if rel.is_empty() => {}
            TreeAction::Cut(rel) => self.file_clip = Some(FileClip { path: self.tree_path(&rel), cut: true }),
            TreeAction::Copy(rel) => self.file_clip = Some(FileClip { path: self.tree_path(&rel), cut: false }),
            TreeAction::Paste(dir) => {
                let Some(clip) = self.file_clip.take() else { return };
                let dir = self.tree_path(&dir);
                if clip.cut {
                    match file_ops::move_into(&clip.path, &dir) {
                        Ok(dest) => self.after_move(&clip.path, &dest),
                        Err(e) => {
                            self.toasts.error(e);
                            self.file_clip = Some(clip);
                        }
                    }
                } else {
                    match file_ops::copy_into(&clip.path, &dir) {
                        Ok(_) => self.refresh_tree(),
                        Err(e) => self.toasts.error(e),
                    }
                    // A copy can be pasted again.
                    self.file_clip = Some(clip);
                }
            }
            TreeAction::Duplicate(rel) => match file_ops::duplicate(&self.tree_path(&rel)) {
                Ok(_) => self.refresh_tree(),
                Err(e) => self.toasts.error(e),
            },
            TreeAction::CopyPath(rel) => ctx.copy_text(self.tree_path(&rel).display().to_string()),
            TreeAction::CopyRelPath(rel) => ctx.copy_text(rel),
            TreeAction::Rename(rel) => {
                let path = self.tree_path(&rel);
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.file_dialog = Some(FileDialog::Rename { path, name, focus: true });
            }
            TreeAction::Delete(rel) => {
                let path = self.tree_path(&rel);
                let unsaved = self.editor.unsaved_under(&path);
                self.file_dialog = Some(FileDialog::Delete { path, unsaved });
            }
        }
    }

    /// `from` now lives at `to`: open tabs, the main file and the clipboard follow.
    pub(super) fn after_move(&mut self, from: &std::path::Path, to: &std::path::Path) {
        let ws = &self.ws;
        self.editor.paths_moved(from, to, |p| ws.rel(p));
        let main = self.ws.root.join(&self.ws.settings.main_file);
        if let Ok(rest) = main.strip_prefix(from) {
            let moved = if rest.as_os_str().is_empty() { to.to_path_buf() } else { to.join(rest) };
            self.ws.settings.main_file = self.ws.rel(&moved);
            if let Err(e) = self.ws.save_settings() {
                self.toasts.error(e);
            }
        }
        if let Some(c) = &mut self.file_clip
            && let Ok(rest) = c.path.strip_prefix(from)
        {
            c.path = if rest.as_os_str().is_empty() { to.to_path_buf() } else { to.join(rest) };
        }
        self.refresh_tree();
        self.request_scan();
    }

    pub(super) fn file_dialog_ui(&mut self, ctx: &egui::Context) {
        use crate::file_ops;
        let Some(mut dialog) = self.file_dialog.take() else { return };
        // None: still open. Some(true): do it. Some(false): cancelled.
        let mut done: Option<bool> = None;
        let modal = egui::Modal::new(egui::Id::unique("file-dialog")).show(ctx, |ui| {
            ui.set_width(360.0);
            let p = crate::theme::current(ui);
            match &mut dialog {
                FileDialog::Rename { path, name, focus } => {
                    let old = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    ui.label(RichText::new(format!("Rename {old}")).strong());
                    done = name_field(ui, name, focus, true);
                }
                FileDialog::NewFolder { dir, name, focus } => {
                    let place = if *dir == self.ws.root { "the project folder".to_string() } else { self.ws.rel(dir) };
                    ui.label(RichText::new(format!("New folder in {place}")).strong());
                    done = name_field(ui, name, focus, false);
                }
                FileDialog::Delete { path, unsaved } => {
                    let what = self.ws.rel(path);
                    ui.label(RichText::new(format!("Move {what} to the {}?", file_ops::trash_name())).strong());
                    if path.is_dir() {
                        ui.label("Everything in this folder goes with it.");
                    }
                    if !unsaved.is_empty() {
                        ui.colored_label(p.warning, format!("Unsaved changes will be lost: {}.", unsaved.join(", ")));
                    }
                    ui.label(RichText::new(format!("You can restore it from the {}.", file_ops::trash_name())).small().color(p.muted));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button(format!("Move to {}", file_ops::trash_name())).clicked() {
                            done = Some(true);
                        }
                        if ui.button("Cancel").clicked() {
                            done = Some(false);
                        }
                    });
                }
            }
        });
        if modal.should_close() && done.is_none() {
            done = Some(false);
        }
        match done {
            None => self.file_dialog = Some(dialog),
            Some(false) => {}
            Some(true) => self.finish_file_dialog(dialog),
        }
    }

    pub(super) fn finish_file_dialog(&mut self, dialog: FileDialog) {
        use crate::file_ops;
        match dialog {
            FileDialog::Rename { path, name, .. } => match file_ops::rename(&path, &name) {
                Ok(dest) => self.after_move(&path, &dest),
                Err(e) => self.toasts.error(e),
            },
            FileDialog::NewFolder { dir, name, .. } => match file_ops::new_folder(&dir, &name) {
                Ok(_) => self.refresh_tree(),
                Err(e) => self.toasts.error(e),
            },
            FileDialog::Delete { path, .. } => match file_ops::trash(&path) {
                Ok(()) => {
                    self.editor.close_under(&path);
                    if self.file_clip.as_ref().is_some_and(|c| c.path.starts_with(&path)) {
                        self.file_clip = None;
                    }
                    self.toasts.info(format!("Moved {} to the {}.", self.ws.rel(&path), file_ops::trash_name()));
                    self.refresh_tree();
                    self.request_scan();
                }
                Err(e) => self.toasts.error(e),
            },
        }
    }
}
