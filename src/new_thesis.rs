//! "New thesis" dialog: where to create it, title and author, and whether
//! to start from the thesis template or an empty project.

use crate::icons::{self, Icon};
use crate::theme;
use crate::workspace::{Template, Workspace, folder_name_for};
use egui::{RichText, Sense, vec2};
use std::path::{Path, PathBuf};

pub struct NewThesisDialog {
    /// Folder the new thesis folder is created in.
    pub parent: PathBuf,
    /// Name of the new folder; follows the title until edited.
    pub name: String,
    name_edited: bool,
    pub title: String,
    pub author: String,
    pub template: Template,
}

pub enum DialogResult {
    Open,
    Cancel,
    Create { root: PathBuf, title: String, author: String, template: Template },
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
        NewThesisDialog { parent, name: "my-thesis".into(), name_edited: false, title: String::new(), author: String::new(), template: Template::Thesis }
    }

    pub fn show(&mut self, ctx: &egui::Context) -> DialogResult {
        let mut result = DialogResult::Open;
        let modal = egui::Modal::new(egui::Id::unique("new-thesis")).show(ctx, |ui| {
            ui.set_width(560.0);
            let p = theme::current(ui);
            ui.label(RichText::new("New thesis").size(20.0).strong());
            ui.add_space(8.0);

            egui::Grid::new("new-thesis-fields").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                ui.label("Title");
                let r = ui.add(egui::TextEdit::singleline(&mut self.title).hint_text("My Thesis").desired_width(400.0)).accessible_name("Thesis title");
                if r.changed() && !self.name_edited {
                    self.name = folder_name_for(&self.title);
                }
                ui.end_row();
                ui.label("Author");
                let _ = ui.add(egui::TextEdit::singleline(&mut self.author).hint_text("Your Name").desired_width(400.0)).accessible_name("Thesis author");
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
                        && let Some(d) = rfd::FileDialog::new().set_title("Where should the thesis folder go?").set_directory(&self.parent).pick_folder()
                    {
                        self.parent = d;
                    }
                });
                ui.end_row();
            });

            ui.add_space(12.0);
            ui.label(RichText::new("Do you want to start from the thesis template?").strong());
            ui.add_space(4.0);
            ui.columns(2, |cols| {
                template_card(
                    &mut cols[0],
                    &mut self.template,
                    Template::Thesis,
                    "Thesis template",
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
                    let r = ui.add_enabled_ui(ok, |ui| icons::accent_button(ui, Icon::Plus, "Create thesis")).inner;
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
        result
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
        let root = target_folder(dir.path(), " my-thesis ").unwrap();
        assert_eq!(root, dir.path().join("my-thesis"));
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
