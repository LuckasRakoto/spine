//! "New thesis" dialog: where to create it, title and author, and whether
//! to start from the thesis template or an empty project; or a clone of
//! an existing thesis from a git repository.

use crate::icons::{self, Icon};
use crate::theme;
use crate::workspace::{Template, Workspace, folder_name_for};
use egui::{RichText, Sense, vec2};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    New,
    Clone,
}

pub struct NewThesisDialog {
    pub mode: Mode,
    /// Folder the new thesis folder is created in.
    pub parent: PathBuf,
    /// Name of the new folder; follows the title until edited.
    pub name: String,
    name_edited: bool,
    pub title: String,
    pub author: String,
    pub template: Template,
    /// Clone from git: the repository, and the folder (follows the URL until edited).
    pub url: String,
    pub clone_name: String,
    clone_name_edited: bool,
    cloning: Option<CloneJob>,
    clone_error: Option<String>,
}

/// A clone running in the background.
struct CloneJob {
    root: PathBuf,
    cancel: Arc<AtomicBool>,
    rx: std::sync::mpsc::Receiver<Result<(), String>>,
}

pub enum DialogResult {
    Open,
    Cancel,
    Create { root: PathBuf, title: String, author: String, template: Template },
    /// Cloned into this folder: open it.
    Cloned(PathBuf),
}

/// Where a clone would go, or why not: git needs a new or empty folder.
pub fn clone_target(parent: &Path, name: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the folder a name".into());
    }
    if name.contains(['/', '\\']) || name == "." || name == ".." || name.starts_with('.') {
        return Err("The folder name can't contain slashes or start with a dot".into());
    }
    if !parent.is_dir() {
        return Err(format!("{} does not exist", parent.display()));
    }
    let root = parent.join(name);
    if root.exists() && std::fs::read_dir(&root).map_or(true, |mut d| d.next().is_some()) {
        return Err(format!("{} already exists. Choose another folder name.", pretty_path(&root)));
    }
    Ok(root)
}

/// The folder a new thesis would be created in, or why not.
pub fn target_folder(parent: &Path, name: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the folder a name".into());
    }
    if name.contains(['/', '\\']) || name == "." || name == ".." || name.starts_with('.') {
        return Err("The folder name can't contain slashes or start with a dot".into());
    }
    if !parent.is_dir() {
        return Err(format!("{} does not exist", parent.display()));
    }
    let root = parent.join(name);
    match Workspace::check_new_location(&root) {
        Some(e) => Err(e),
        None => Ok(root),
    }
}

/// `/Users/me/Documents/x` → `~/Documents/x`.
pub fn pretty_path(p: &Path) -> String {
    if let Some(home) = dirs::home_dir()
        && let Ok(rest) = p.strip_prefix(&home)
    {
        return if rest.as_os_str().is_empty() { "~".into() } else { format!("~/{}", rest.display()) };
    }
    p.display().to_string()
}

impl NewThesisDialog {
    /// Start next to the most recent thesis, else in Documents.
    pub fn new(recent: &[PathBuf]) -> Self {
        let parent = recent
            .iter()
            .filter_map(|p| p.parent())
            .find(|p| p.is_dir())
            .map(Path::to_path_buf)
            .or_else(dirs::document_dir)
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        NewThesisDialog {
            mode: Mode::New,
            parent,
            name: "my-project".into(),
            name_edited: false,
            title: String::new(),
            author: String::new(),
            template: Template::Thesis,
            url: String::new(),
            clone_name: String::new(),
            clone_name_edited: false,
            cloning: None,
            clone_error: None,
        }
    }

    fn start_clone(&mut self, ctx: &egui::Context, root: PathBuf) {
        let Some(bin) = crate::git::find_git() else {
            self.clone_error = Some("Git isn't installed.".into());
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let (url, dest, stop, ctx) = (self.url.trim().to_string(), root.clone(), cancel.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(crate::git::Git::clone_repo(&bin, &url, &dest, &stop));
            ctx.request_repaint();
        });
        self.clone_error = None;
        self.cloning = Some(CloneJob { root, cancel, rx });
    }

    /// Stop a clone in progress (it cleans up after itself).
    fn cancel_clone(&mut self) {
        if let Some(job) = self.cloning.take() {
            job.cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn show(&mut self, ctx: &egui::Context) -> DialogResult {
        let mut result = DialogResult::Open;
        if let Some(job) = &self.cloning
            && let Ok(r) = job.rx.try_recv()
        {
            let root = job.root.clone();
            self.cloning = None;
            match r {
                Ok(()) => return DialogResult::Cloned(root),
                Err(e) => self.clone_error = Some(e),
            }
        }
        let modal = egui::Modal::new(egui::Id::unique("new-thesis")).show(ctx, |ui| {
            ui.set_width(560.0);
            let p = theme::current(ui);
            ui.label(RichText::new("New project").size(20.0).strong());
            ui.add_space(8.0);
            ui.add_enabled_ui(self.cloning.is_none(), |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.mode, Mode::New, "Start a new project");
                    ui.selectable_value(&mut self.mode, Mode::Clone, "Clone from git");
                });
            });
            ui.add_space(10.0);
            if self.mode == Mode::Clone {
                self.clone_ui(ui, &mut result);
                return;
            }

            egui::Grid::new("new-thesis-fields").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                ui.label("Title");
                let r = ui.add(egui::TextEdit::singleline(&mut self.title).hint_text("My Project").desired_width(400.0)).accessible_name("Project title");
                if r.changed() && !self.name_edited {
                    self.name = folder_name_for(&self.title);
                }
                ui.end_row();
                ui.label("Author");
                let _ = ui.add(egui::TextEdit::singleline(&mut self.author).hint_text("Your Name").desired_width(400.0)).accessible_name("Project author");
                ui.end_row();
                ui.label("Folder name");
                if ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(400.0)).accessible_name("Folder name").changed() {
                    self.name_edited = true;
                }
                ui.end_row();
                ui.label("Create in");
                ui.horizontal(|ui| {
                    ui.add(egui::Label::new(RichText::new(pretty_path(&self.parent)).monospace()).truncate());
                    if ui.button("Choose…").clicked()
                        && let Some(d) = rfd::FileDialog::new().set_title("Where should the project folder go?").set_directory(&self.parent).pick_folder()
                    {
                        self.parent = d;
                    }
                });
                ui.end_row();
            });

            ui.add_space(12.0);
            ui.label(RichText::new("Do you want to start from the full template?").strong());
            ui.add_space(4.0);
            ui.columns(2, |cols| {
                template_card(
                    &mut cols[0],
                    &mut self.template,
                    Template::Thesis,
                    "Full template",
                    "Title page, abstract, table of contents, a file per chapter and a natbib bibliography. Recommended.",
                    &["main.tex", "chapters/  (5 chapter files)", "figures/", "references.bib"],
                );
                template_card(
                    &mut cols[1],
                    &mut self.template,
                    Template::Empty,
                    "Empty project",
                    "Only a minimal main.tex with the bibliography set up. Good if you'll paste your university's template.",
                    &["main.tex", "references.bib"],
                );
            });

            ui.add_space(10.0);
            let target = target_folder(&self.parent, &self.name);
            match &target {
                Ok(root) => ui.label(RichText::new(format!("Creates {}", pretty_path(root))).small().color(p.muted)),
                Err(e) => ui.label(RichText::new(e).small().color(p.error)),
            };
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    result = DialogResult::Cancel;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let ok = target.is_ok();
                    let r = ui.add_enabled_ui(ok, |ui| icons::accent_button(ui, Icon::Plus, "Create project")).inner;
                    let enter = ok && ui.input(|i| i.key_pressed(egui::Key::Enter) && i.modifiers.command);
                    if (r.clicked() || enter)
                        && let Ok(root) = target
                    {
                        result = DialogResult::Create { root, title: self.title.clone(), author: self.author.clone(), template: self.template };
                    }
                });
            });
        });
        if modal.should_close() && matches!(result, DialogResult::Open) {
            result = DialogResult::Cancel;
        }
        if matches!(result, DialogResult::Cancel) {
            self.cancel_clone();
        }
        result
    }

    /// Clone from git: the repository's address, the folder, and Clone.
    fn clone_ui(&mut self, ui: &mut egui::Ui, result: &mut DialogResult) {
        let p = theme::current(ui);
        let busy = self.cloning.is_some();
        ui.add_enabled_ui(!busy, |ui| {
            egui::Grid::new("clone-fields").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                ui.label("Repository");
                let r = ui
                    .add(egui::TextEdit::singleline(&mut self.url).hint_text("https://github.com/me/project.git or git@github.com:me/project.git").desired_width(400.0))
                    .accessible_name("Repository address");
                if r.changed() {
                    self.clone_error = None;
                    if !self.clone_name_edited {
                        self.clone_name = if self.url.trim().is_empty() { String::new() } else { crate::git::repo_folder_name(&self.url) };
                    }
                }
                ui.end_row();
                ui.label("Folder name");
                if ui.add(egui::TextEdit::singleline(&mut self.clone_name).desired_width(400.0)).accessible_name("Clone folder name").changed() {
                    self.clone_name_edited = true;
                }
                ui.end_row();
                ui.label("Create in");
                ui.horizontal(|ui| {
                    ui.add(egui::Label::new(RichText::new(pretty_path(&self.parent)).monospace()).truncate());
                    if ui.button("Choose…").clicked()
                        && let Some(d) = rfd::FileDialog::new().set_title("Where should the project folder go?").set_directory(&self.parent).pick_folder()
                    {
                        self.parent = d;
                    }
                });
                ui.end_row();
            });
        });
        ui.add_space(6.0);
        ui.label(RichText::new("Uses your git sign-in: your SSH key, or the password git has saved for that site.").small().color(p.muted));
        ui.add_space(10.0);
        let has_git = crate::git::find_git().is_some();
        let target = if !has_git {
            Err("Git isn't installed. Install it from git-scm.com, then try again.".to_string())
        } else if !crate::git::is_plausible_remote_url(&self.url) {
            Err(if self.url.trim().is_empty() { "Paste the repository's address.".into() } else { "That doesn't look like a repository address.".into() })
        } else {
            clone_target(&self.parent, &self.clone_name)
        };
        if busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Cloning…");
            });
        } else if let Some(e) = &self.clone_error {
            ui.label(RichText::new(e).small().color(p.error));
        } else {
            match &target {
                Ok(root) => ui.label(RichText::new(format!("Clones into {}", pretty_path(root))).small().color(p.muted)),
                Err(e) => ui.label(RichText::new(e).small().color(p.muted)),
            };
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("Cancel").clicked() {
                *result = DialogResult::Cancel;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let ok = target.is_ok() && !busy;
                let r = ui.add_enabled_ui(ok, |ui| icons::accent_button(ui, Icon::Download, "Clone")).inner;
                if r.clicked()
                    && let Ok(root) = target
                {
                    self.start_clone(ui.ctx(), root);
                }
            });
        });
    }
}

/// A selectable card describing a template, with the files it creates.
fn template_card(ui: &mut egui::Ui, current: &mut Template, value: Template, title: &str, body: &str, files: &[&str]) {
    let p = theme::current(ui);
    let selected = *current == value;
    let frame = egui::Frame::new()
        .fill(if selected { p.accent_soft } else { p.sunken })
        .stroke(egui::Stroke::new(if selected { 2.0 } else { 1.0 }, if selected { p.accent } else { p.border }))
        .corner_radius(10.0)
        .inner_margin(egui::Margin::same(12));
    let r = frame
        .show(ui, |ui| {
            ui.set_min_height(170.0);
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                // radio dot
                let (dot, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                ui.painter().circle_stroke(dot.center(), 6.0, egui::Stroke::new(1.5, if selected { p.accent } else { p.muted }));
                if selected {
                    ui.painter().circle_filled(dot.center(), 3.5, p.accent);
                }
                ui.label(RichText::new(title).strong().color(if selected { p.accent } else { p.text }));
            });
            ui.label(RichText::new(body).small().color(p.muted));
            ui.add_space(4.0);
            for f in files {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                    let icon = if f.contains('/') { Icon::Folder } else { Icon::File };
                    icons::paint(ui.painter(), r, icon, p.muted);
                    ui.label(RichText::new(*f).small().monospace());
                });
            }
        })
        .response;
    let r = ui.interact(r.rect, ui.scope_id().with(title), Sense::click()).accessible_name(format!("Choose {title}"));
    if r.clicked() {
        *current = value;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_folder_validation() {
        let dir = tempfile::tempdir().unwrap();
        let root = target_folder(dir.path(), " my-project ").unwrap();
        assert_eq!(root, dir.path().join("my-project"));
        assert!(target_folder(dir.path(), "").is_err());
        assert!(target_folder(dir.path(), "a/b").is_err());
        assert!(target_folder(dir.path(), "..").is_err());
        assert!(target_folder(dir.path(), ".hidden").is_err());
        assert!(target_folder(&dir.path().join("missing"), "x").is_err());
        std::fs::create_dir(dir.path().join("taken")).unwrap();
        std::fs::write(dir.path().join("taken/main.tex"), "").unwrap();
        assert!(target_folder(dir.path(), "taken").unwrap_err().contains("main.tex"));
        // an existing but empty folder is fine
        std::fs::create_dir(dir.path().join("empty")).unwrap();
        assert!(target_folder(dir.path(), "empty").is_ok());
    }

    #[test]
    fn clone_target_needs_a_new_or_empty_folder() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(clone_target(dir.path(), "thesis").unwrap(), dir.path().join("thesis"));
        std::fs::create_dir(dir.path().join("empty")).unwrap();
        assert!(clone_target(dir.path(), "empty").is_ok());
        std::fs::create_dir(dir.path().join("full")).unwrap();
        std::fs::write(dir.path().join("full/notes.txt"), "").unwrap();
        assert!(clone_target(dir.path(), "full").unwrap_err().contains("already exists"));
        assert!(clone_target(dir.path(), "").is_err());
        assert!(clone_target(dir.path(), "a/b").is_err());
        assert!(clone_target(&dir.path().join("missing"), "x").is_err());
    }

    #[test]
    fn pretty_paths_use_tilde() {
        if let Some(home) = dirs::home_dir() {
            assert_eq!(pretty_path(&home.join("Documents/x")), "~/Documents/x");
            assert_eq!(pretty_path(&home), "~");
        }
        assert_eq!(pretty_path(Path::new("/tmp/x")), "/tmp/x");
    }

    #[test]
    fn dialog_defaults_next_to_recent_thesis() {
        let dir = tempfile::tempdir().unwrap();
        let recent = vec![dir.path().join("gone/thesis"), dir.path().join("thesis")];
        let d = NewThesisDialog::new(&recent);
        assert_eq!(d.parent, dir.path());
        assert_eq!(d.template, Template::Thesis);
    }
}
