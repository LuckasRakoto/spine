//! The "Write" view: project files / outline / TODOs, the editor, the PDF
//! preview and the problems & log panel.

use crate::app::{BottomTab, LeftTab, WsState};
use crate::config::AppConfig;
use crate::logparse::Severity;
use crate::theme;
use crate::workspace::FileNode;
use crate::icons::{self, Icon};
use egui::RichText;

enum TreeAction {
    Open(String),
    SetMain(String),
    OpenExternal(String),
    Reveal(String),
    NewFile(String),
    NewFolder(String),
    Cut(String),
    Copy(String),
    /// Into this folder ("" is the thesis folder).
    Paste(String),
    Duplicate(String),
    CopyPath(String),
    CopyRelPath(String),
    Rename(String),
    Delete(String),
    AddToAssistant(String),
}

/// A file or folder cut or copied in the Files tree.
pub struct FileClip {
    pub path: std::path::PathBuf,
    pub cut: bool,
}

/// A dialog over the Files tree.
pub enum FileDialog {
    Rename { path: std::path::PathBuf, name: String, focus: bool },
    NewFolder { dir: std::path::PathBuf, name: String, focus: bool },
    Delete { path: std::path::PathBuf, unsaved: Vec<String> },
}

/// A name field with OK / Cancel. The name (without its extension, for a
/// file) is selected when the dialog opens. Some(true) when confirmed.
fn name_field(ui: &mut egui::Ui, name: &mut String, focus: &mut bool, keep_ext: bool) -> Option<bool> {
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
fn parent_rel(rel: &str) -> String {
    rel.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default()
}

fn menu_item(ui: &mut egui::Ui, label: &str, enabled: bool, a: impl FnOnce() -> TreeAction, action: &mut Option<TreeAction>) {
    if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
        *action = Some(a());
        ui.close();
    }
}

/// Right-click menu of a file or folder in the tree.
fn entry_menu(ui: &mut egui::Ui, n: &FileNode, main: &str, can_paste: bool, action: &mut Option<TreeAction>) {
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
    menu_item(ui, crate::app::reveal_label(), true, || TreeAction::Reveal(r()), action);
}

fn tree_ui(ui: &mut egui::Ui, nodes: &[FileNode], main: &str, active: Option<&str>, cut: Option<&str>, can_paste: bool, action: &mut Option<TreeAction>) {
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
fn tools_strip(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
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
fn fade(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32, left: bool) {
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
    pub fn write_view(&mut self, ui: &mut egui::Ui, cfg: &mut AppConfig) {
        // Each panel slides in and out (Settings > Personalization >
        // Animations; with them off, it's there at once).
        self.left_panel(ui);
        // At the far right, full height; the PDF stays next to the editor.
        self.assistant_panel(ui);
        self.bottom_panel(ui);
        let share = theme::Share::right("pdf-preview", 0.38);
        let preview = share.slide(share.panel().min_size(200.0), ui, self.show_preview, |ui| {
            let r = self.preview.show(ui, None);
            if let Some((page, x, y)) = r.sync_click {
                self.sync_from_pdf(page, x, y);
            }
            if self.preview.path().is_none() {
                ui.weak(crate::keymap::fill(ui.ctx(), "Compile ({key:compile}) to see the PDF here. Double-click in the PDF to jump to the source, or a line of the source to find it in the PDF."));
            }
        });
        if let Some(preview) = preview {
            self.anchor(crate::tour::Anchor::Preview, preview.response.rect);
        }
        let central = egui::CentralPanel::default().show(ui, |ui| {
            let toolbar = ui.horizontal(|ui| {
                if self.job.is_some() {
                    if icons::toolbar_accent_button(ui, Icon::Stop, "Stop", "Cancel the running compile").clicked() {
                        self.cancel_compile();
                    }
                } else if icons::toolbar_accent_button(ui, Icon::Play, "Compile", &crate::keymap::fill(ui.ctx(), "Save all and compile ({key:compile})")).clicked() {
                    self.compile(ui.ctx());
                }
                ui.add_space(4.0);
                // Compile on the left and the toggles on the right; the tools get
                // what is left, and scroll sideways when they don't fit (they used
                // to be drawn under the toggles). When even the toggles don't fit,
                // they scroll along after the tools.
                let toggles_id = egui::Id::unique("editor-toggles-width");
                let toggles_w: f32 = ui.data(|d| d.get_temp(toggles_id)).unwrap_or(200.0);
                if ui.available_width() >= toggles_w + 60.0 {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let w = ui.scope(|ui| self.toolbar_toggles(ui, cfg)).response.rect.width();
                        ui.data_mut(|d| d.insert_temp(toggles_id, w));
                        ui.add_space(4.0);
                        tools_strip(ui, |ui| self.editor_tools(ui));
                    });
                } else {
                    tools_strip(ui, |ui| {
                        self.editor_tools(ui);
                        ui.add_space(8.0);
                        let w = ui.scope(|ui| self.toolbar_toggles(ui, cfg)).response.rect.width();
                        ui.data_mut(|d| d.insert_temp(toggles_id, w));
                    });
                }
            });
            self.anchor(crate::tour::Anchor::Toolbar, toolbar.response.rect);
            ui.add_space(2.0);
            let dark = ui.visuals().dark_mode;
            let r = self.editor.show(ui, dark, &self.completions);
            if r.changed {
                self.request_scan();
            }
            if r.save_requested {
                self.save_and_compile(ui.ctx());
            }
            if let Some(m) = r.message {
                self.toasts.info(m);
            }
            // Double-clicking a word selects it too, so only follow it in the
            // PDF when the PDF is shown, and quietly.
            if r.sync_to_pdf && self.show_preview {
                self.forward_sync();
            }
            if r.add_to_assistant {
                self.add_selection_to_assistant();
            }
            if let Some(rel) = r.add_file_to_assistant {
                self.add_file_to_assistant(&rel);
            }
            if let Some(a) = r.quick_action {
                self.quick_action(ui.ctx(), a);
            }
        });
        self.anchor(crate::tour::Anchor::Editor, central.response.rect);
    }

    /// Wrap, Problems, PDF and Chatbot, in this order whichever way the layout runs.
    fn toolbar_toggles(&mut self, ui: &mut egui::Ui, cfg: &mut AppConfig) {
        let n = self.last_outcome.as_ref().map(|o| o.diagnostics.len()).unwrap_or(0);
        let chat_hint = crate::keymap::fill(ui.ctx(), "Ask the chatbot about LaTeX, wording or grammar ({key:toggle-assistant})");
        let mut chat_shown = self.show_assistant;
        let mut toggles: [&mut dyn FnMut(&mut egui::Ui); 4] = [
            &mut |ui| {
                icons::toolbar_toggle(ui, &mut cfg.word_wrap, Icon::Wrap, "Wrap", "Wrap long lines", 0);
            },
            &mut |ui| {
                icons::toolbar_toggle(ui, &mut self.show_bottom, Icon::Warning, "Problems", "Errors, warnings and the compile log", n);
            },
            &mut |ui| {
                icons::toolbar_toggle(ui, &mut self.show_preview, Icon::Preview, "PDF", "Show or hide the PDF preview", 0);
            },
            &mut |ui| {
                icons::toolbar_toggle(ui, &mut chat_shown, Icon::Chat, "Chatbot", chat_hint.as_str(), 0);
            },
        ];
        if ui.layout().prefer_right_to_left() {
            toggles.reverse();
        }
        for t in toggles {
            t(ui);
        }
        if chat_shown != self.show_assistant {
            self.set_assistant_shown(chat_shown);
        }
    }

    /// Cite, Show in PDF, Find and Snippets, in the editor's toolbar.
    fn editor_tools(&mut self, ui: &mut egui::Ui) {
        if icons::toolbar_button(ui, Icon::Quote, "Cite", &crate::keymap::fill(ui.ctx(), "Insert a citation from the library ({key:insert-citation})")).clicked() {
            self.cite_picker = Some(String::new());
        }
        if icons::toolbar_button(ui, Icon::Target, "Show in PDF", &crate::keymap::fill(ui.ctx(), "Jump to the cursor position in the PDF ({key:show-in-pdf})")).clicked() {
            self.sync_to_pdf();
        }
        if icons::toolbar_button(ui, Icon::Search, "Find", &crate::keymap::fill(ui.ctx(), "Find and replace ({key:find})")).clicked() {
            self.editor.open_find();
        }
        let snip = icons::toolbar_button(ui, Icon::Braces, "Snippets", "Insert a snippet of this project. Or type its trigger and press Tab.");
        egui::Popup::menu(&snip).show(|ui| {
            ui.set_min_width(260.0);
            if self.editor.snippets.is_empty() {
                ui.weak("No snippets in this project yet.");
            }
            let list = self.editor.snippets.clone();
            for sn in list.iter().filter(|s| !s.trigger.is_empty()) {
                let label = if sn.description.is_empty() { sn.trigger.clone() } else { sn.description.clone() };
                if ui.add(egui::Button::new(label).shortcut_text(sn.trigger.as_str())).clicked() {
                    self.editor.insert_snippet(sn);
                    self.request_scan();
                }
            }
            ui.separator();
            if ui.button("Manage snippets…").clicked() {
                self.view = crate::app::View::Settings;
                self.prefs.tab = crate::settings_view::SettingsTab::Snippets;
            }
        });
    }

    fn left_panel(&mut self, ui: &mut egui::Ui) {
        let share = theme::Share::left("project-panel", 0.16);
        let panel = share.slide(share.panel().min_size(150.0), ui, self.show_files, |ui| {
            egui::ScrollArea::horizontal().id_salt("left-tabs").show(ui, |ui| ui.horizontal(|ui| {
                ui.selectable_value(&mut self.left_tab, LeftTab::Files, "Files");
                ui.selectable_value(&mut self.left_tab, LeftTab::Outline, "Outline");
                ui.selectable_value(&mut self.left_tab, LeftTab::Todos, format!("TODO ({})", self.scan.todos.len()));
            }));
            ui.separator();
            match self.left_tab {
                LeftTab::Files => self.files_tab(ui),
                LeftTab::Outline => self.outline_tab(ui),
                LeftTab::Todos => self.todos_tab(ui),
            }
        });
        if let Some(panel) = panel {
            self.anchor(crate::tour::Anchor::Files, panel.response.rect);
        }
    }

    fn files_tab(&mut self, ui: &mut egui::Ui) {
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
                menu_item(ui, crate::app::reveal_label(), true, || TreeAction::Reveal(String::new()), &mut action);
            });
        });
        if let Some(a) = action {
            self.tree_action(ui.ctx(), a);
        }
        self.file_dialog_ui(ui.ctx());
    }

    fn tree_path(&self, rel: &str) -> std::path::PathBuf {
        if rel.is_empty() { self.ws.root.clone() } else { self.ws.root.join(rel) }
    }

    fn tree_action(&mut self, ctx: &egui::Context, a: TreeAction) {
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
    fn after_move(&mut self, from: &std::path::Path, to: &std::path::Path) {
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

    fn file_dialog_ui(&mut self, ctx: &egui::Context) {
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

    fn finish_file_dialog(&mut self, dialog: FileDialog) {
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

    fn outline_tab(&mut self, ui: &mut egui::Ui) {
        if self.scan.outline.is_empty() {
            ui.weak("No \\chapter or \\section found yet.");
            return;
        }
        let mut goto = None;
        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
            for item in &self.scan.outline {
                ui.horizontal(|ui| {
                    ui.add_space(item.level as f32 * 12.0);
                    let mut t = RichText::new(&item.title);
                    if item.level <= 1 {
                        t = t.strong();
                    }
                    if ui.selectable_label(false, t).on_hover_text(format!("{}:{}", self.ws.rel(&item.file), item.line)).clicked() {
                        goto = Some((item.file.clone(), item.line));
                    }
                });
            }
        });
        if let Some((f, l)) = goto {
            self.open_file(&f, Some(l));
        }
    }

    fn todos_tab(&mut self, ui: &mut egui::Ui) {
        if self.scan.todos.is_empty() {
            ui.weak("No TODOs. Write `% TODO: …` or \\todo{…} to add one.");
            return;
        }
        let mut goto = None;
        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
            for t in &self.scan.todos {
                let loc = format!("{}:{}", self.ws.rel(&t.file), t.line);
                if ui.selectable_label(false, format!("☐ {}", t.text)).on_hover_text(&loc).clicked() {
                    goto = Some((t.file.clone(), t.line));
                }
            }
        });
        if let Some((f, l)) = goto {
            self.open_file(&f, Some(l));
        }
    }

    fn bottom_panel(&mut self, ui: &mut egui::Ui) {
        let share = theme::Share::bottom("problems-panel", 0.17);
        share.slide(share.panel().min_size(60.0), ui, self.show_bottom, |ui| {
            let diags = self.last_outcome.as_ref().map(|o| o.diagnostics.as_slice()).unwrap_or(&[]);
            let errors = diags.iter().filter(|d| d.severity == Severity::Error).count();
            let warnings = diags.iter().filter(|d| d.severity == Severity::Warning).count();
            let boxes = diags.len() - errors - warnings;
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.bottom_tab, BottomTab::Problems, format!("Problems  ⛔{errors}  ⚠{warnings}  ▪{boxes}"));
                ui.selectable_value(&mut self.bottom_tab, BottomTab::Log, "Log");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("✖").clicked() {
                        self.show_bottom = false;
                    }
                    if self.bottom_tab == BottomTab::Log && ui.small_button("Copy").clicked() {
                        ui.ctx().copy_text(self.compile_log.join("\n"));
                    }
                });
            });
            ui.separator();
            match self.bottom_tab {
                BottomTab::Problems => {
                    let mut goto = None;
                    let mut explain = None;
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                        if diags.is_empty() {
                            ui.weak(if self.last_outcome.is_some() { "No problems 🎉" } else { "Compile to see errors and warnings." });
                        }
                        for d in diags {
                            let (icon, color) = match d.severity {
                                Severity::Error => ("⛔", ui.visuals().error_fg_color),
                                Severity::Warning => ("⚠", ui.visuals().warn_fg_color),
                                Severity::BadBox => ("▪", ui.visuals().weak_text_color()),
                            };
                            let loc = match (&d.file, d.line) {
                                (Some(f), Some(l)) => format!("{f}:{l}"),
                                (Some(f), None) => f.clone(),
                                _ => String::new(),
                            };
                            let r = ui.horizontal(|ui| {
                                ui.colored_label(color, icon);
                                let r = ui.selectable_label(false, &d.message);
                                ui.weak(loc);
                                if d.severity == Severity::Error
                                    && ui.small_button("Ask Chatbot").on_hover_text("Explain this error and how to fix it, with the lines around it").clicked()
                                {
                                    explain = Some(d.clone());
                                }
                                r
                            });
                            if r.inner.clicked()
                                && let Some(f) = &d.file {
                                    goto = Some((self.resolve_source(f), d.line));
                                }
                        }
                    });
                    if let Some((f, l)) = goto
                        && f.is_file() {
                            self.open_file(&f, l);
                        }
                    if let Some(d) = explain {
                        self.explain_diagnostic(ui.ctx(), &d);
                    }
                }
                BottomTab::Log => {
                    let row_h = ui.text_style_height(&egui::TextStyle::Monospace);
                    egui::ScrollArea::both().auto_shrink([false, false]).stick_to_bottom(true).show_rows(ui, row_h, self.compile_log.len(), |ui, range| {
                        for line in &self.compile_log[range] {
                            ui.label(RichText::new(line).monospace().size(11.5));
                        }
                    });
                }
            }
        });
    }
}
