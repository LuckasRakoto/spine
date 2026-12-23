//! The "add / edit paper" form: fields follow the chosen BibTeX entry type,
//! the citation key is generated automatically (but editable), and an
//! existing BibTeX snippet can be pasted to fill everything in.

use crate::bibtex::{self, BibEntry, COMMON_EXTRA_FIELDS, ENTRY_TYPES};
use crate::library::{Library, Paper};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormMode {
    New,
    Edit(u64),
}

pub enum FormResult {
    Open,
    Cancel,
    Save,
}

pub struct BibForm {
    pub mode: FormMode,
    pub entry: BibEntry,
    pub auto_key: bool,
    pub tags_text: String,
    /// PDF to copy into the papers folder on save.
    pub pdf_source: Option<PathBuf>,
    /// Saving puts a paper kept only for reading in the .bib.
    pub to_bib: bool,
    paste: String,
    paste_message: Option<String>,
    new_field: String,
    error: Option<String>,
    first_frame: bool,
}

pub fn field_hint(field: &str) -> &'static str {
    match field {
        "author" | "editor" => "Last, First and Last, First",
        "year" => "2024",
        "pages" => "12--34",
        "doi" => "10.1000/xyz123",
        "url" => "https://…",
        "month" => "jan / January",
        "keywords" => "comma, separated",
        _ => "",
    }
}

impl BibForm {
    pub fn new_paper() -> Self {
        Self {
            mode: FormMode::New,
            entry: BibEntry::default(),
            auto_key: true,
            tags_text: String::new(),
            pdf_source: None,
            to_bib: false,
            paste: String::new(),
            paste_message: None,
            new_field: String::new(),
            error: None,
            first_frame: true,
        }
    }

    /// A paper kept only for reading, to fill in as a reference: saving puts
    /// it in the .bib. Its key follows the details until edited by hand.
    pub fn to_bib(paper: &Paper) -> Self {
        Self { to_bib: true, auto_key: true, ..Self::edit(paper) }
    }

    /// New paper pre-filled with a key (e.g. a citation missing from the library).
    pub fn with_key(key: &str) -> Self {
        let mut f = Self::new_paper();
        f.entry.key = key.to_string();
        f.auto_key = false;
        f
    }

    pub fn edit(paper: &Paper) -> Self {
        Self {
            mode: FormMode::Edit(paper.id),
            entry: paper.entry.clone(),
            auto_key: false,
            tags_text: paper.tags.join(", "),
            ..Self::new_paper()
        }
    }

    pub fn tags(&self) -> Vec<String> {
        parse_tags(&self.tags_text)
    }

    fn editing_id(&self) -> Option<u64> {
        match self.mode {
            FormMode::Edit(id) => Some(id),
            FormMode::New => None,
        }
    }

    fn refresh_key(&mut self, lib: &Library) {
        if self.auto_key {
            let base = bibtex::generate_key(&self.entry);
            let id = self.editing_id();
            self.entry.key = bibtex::unique_key(&base, |k| lib.key_taken_by_other(k, id));
        }
    }

    /// Fill the form from pasted BibTeX (first entry).
    pub fn apply_paste(&mut self, lib: &Library) -> Result<(), String> {
        let parsed = bibtex::parse_bibtex(&self.paste);
        let Some(e) = parsed.entries.into_iter().next() else {
            return Err(parsed.errors.first().cloned().unwrap_or_else(|| "No BibTeX entry found".into()));
        };
        let key = e.key.clone();
        self.entry = e;
        if lib.key_taken_by_other(&key, self.editing_id()) {
            self.auto_key = true;
            self.refresh_key(lib);
        } else {
            self.auto_key = false;
        }
        Ok(())
    }

    pub fn show(&mut self, ctx: &egui::Context, lib: &Library) -> FormResult {
        let mut result = FormResult::Open;
        let title = match self.mode {
            _ if self.to_bib => "Add to the .bib",
            FormMode::New => "Add paper",
            FormMode::Edit(_) => "Edit reference",
        };
        let modal = egui::Modal::new(egui::Id::unique("bib-form")).show(ctx, |ui| {
            ui.set_width(640.0);
            ui.heading(title);
            if self.to_bib {
                ui.weak("Fill in what LaTeX needs to cite it (authors, year, venue…), or paste its BibTeX. Saving puts it in the .bib.");
            }
            ui.add_space(4.0);
            let max_h = ctx.content_rect().height() * 0.75;
            egui::ScrollArea::vertical().max_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
                self.body(ui, lib);
            });
            ui.separator();
            let missing = self.entry.missing_required();
            if !missing.is_empty() {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("Missing for @{}: {} (you can still save)", self.entry.entry_type, missing.join(", ").replace('|', " or ")),
                );
            }
            if let Some(err) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, err);
            }
            ui.horizontal(|ui| {
                let save = ui.button(egui::RichText::new("💾 Save").strong()).on_hover_text("⌘Enter");
                if ui.button("Cancel").clicked() {
                    result = FormResult::Cancel;
                }
                let shortcut = ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter));
                if save.clicked() || shortcut {
                    match validate(&self.entry, lib, self.editing_id()) {
                        Ok(()) => result = FormResult::Save,
                        Err(e) => self.error = Some(e),
                    }
                }
            });
        });
        if modal.should_close() && matches!(result, FormResult::Open) {
            result = FormResult::Cancel;
        }
        self.first_frame = false;
        result
    }

    fn body(&mut self, ui: &mut egui::Ui, lib: &Library) {
        egui::CollapsingHeader::new("📋 Paste BibTeX to fill the form")
            .default_open(self.mode == FormMode::New && self.entry.fields.is_empty())
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut self.paste)
                        .font(egui::TextStyle::Monospace)
                        .hint_text("@article{key,\n  author = {…},\n  title = {…},\n}")
                        .desired_rows(4)
                        .desired_width(f32::INFINITY),
                );
                ui.horizontal(|ui| {
                    if ui.button("Fill form").clicked() {
                        self.paste_message = Some(match self.apply_paste(lib) {
                            Ok(()) => "Form filled from BibTeX.".into(),
                            Err(e) => e,
                        });
                    }
                    if let Some(m) = &self.paste_message {
                        ui.weak(m);
                    }
                });
            });
        ui.add_space(6.0);

        let mut changed = false;
        egui::Grid::new("bib-head").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label("Type");
            let current = bibtex::entry_spec(&self.entry.entry_type).map(|s| s.label).unwrap_or("Custom");
            egui::ComboBox::from_id_salt("entry-type")
                .selected_text(format!("{current}  (@{})", self.entry.entry_type))
                .width(300.0)
                .show_ui(ui, |ui| {
                    for spec in ENTRY_TYPES {
                        if ui.selectable_label(self.entry.entry_type == spec.name, format!("{}  (@{})", spec.label, spec.name)).clicked() {
                            self.entry.entry_type = spec.name.to_string();
                        }
                    }
                });
            ui.end_row();

            ui.label("Citation key");
            ui.horizontal(|ui| {
                let r = ui.add_enabled(!self.auto_key, egui::TextEdit::singleline(&mut self.entry.key).desired_width(240.0).font(egui::TextStyle::Monospace));
                if r.changed() {
                    self.error = None;
                }
                if ui.checkbox(&mut self.auto_key, "auto").on_hover_text("Generate from author, year and title").changed() {
                    changed = true;
                }
                if !self.entry.key.is_empty() {
                    ui.weak(format!("\\cite{{{}}}", self.entry.key));
                }
            });
            ui.end_row();
        });
        ui.add_space(6.0);

        let spec = bibtex::entry_spec(&self.entry.entry_type);
        let mut shown: Vec<String> = Vec::new();
        if let Some(spec) = spec {
            if !spec.required.is_empty() {
                ui.strong("Required");
                egui::Grid::new("bib-req").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    for group in spec.required {
                        let alts: Vec<&str> = group.split('|').collect();
                        for (i, f) in alts.iter().enumerate() {
                            let label = if alts.len() > 1 {
                                if i == 0 { format!("{f} *") } else { format!("or {f}") }
                            } else {
                                format!("{f} *")
                            };
                            changed |= field_row(ui, &mut self.entry, f, &label, self.first_frame && shown.is_empty());
                            shown.push(f.to_string());
                        }
                    }
                });
                ui.add_space(6.0);
            }
            egui::CollapsingHeader::new(egui::RichText::new("Optional").strong()).default_open(true).show(ui, |ui| {
                egui::Grid::new("bib-opt").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    for f in spec.optional {
                        changed |= field_row(ui, &mut self.entry, f, f, false);
                        shown.push(f.to_string());
                    }
                });
            });
        }

        // Abstract / keywords and any other fields present on the entry.
        let extra: Vec<String> = COMMON_EXTRA_FIELDS
            .iter()
            .map(|s| s.to_string())
            .chain(self.entry.fields.keys().cloned())
            .filter(|f| !shown.contains(f))
            .fold(Vec::new(), |mut v, f| {
                if !v.contains(&f) {
                    v.push(f);
                }
                v
            });
        egui::CollapsingHeader::new(egui::RichText::new("More fields").strong())
            .default_open(self.entry.fields.keys().any(|k| !shown.contains(k) && !COMMON_EXTRA_FIELDS.contains(&k.as_str())))
            .show(ui, |ui| {
                let mut remove = None;
                egui::Grid::new("bib-extra").num_columns(3).spacing([10.0, 6.0]).show(ui, |ui| {
                    for f in &extra {
                        ui.label(f);
                        let mut v = self.entry.get(f).to_string();
                        let multiline = f == "abstract";
                        let te = if multiline {
                            egui::TextEdit::multiline(&mut v).desired_rows(3).desired_width(440.0)
                        } else {
                            egui::TextEdit::singleline(&mut v).desired_width(440.0).hint_text(field_hint(f))
                        };
                        if ui.add(te).changed() {
                            self.entry.set(f, &v);
                            changed = true;
                        }
                        if !COMMON_EXTRA_FIELDS.contains(&f.as_str()) && ui.small_button("🗑").on_hover_text("Remove field").clicked() {
                            remove = Some(f.clone());
                        }
                        ui.end_row();
                    }
                });
                if let Some(f) = remove {
                    self.entry.fields.remove(&f);
                    changed = true;
                }
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.new_field).hint_text("custom field name").desired_width(160.0));
                    let name = self.new_field.trim().to_ascii_lowercase();
                    let valid = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
                    if ui.add_enabled(valid, egui::Button::new("+ Add field")).clicked() {
                        self.entry.fields.insert(name, " ".into());
                        self.new_field.clear();
                    }
                });
            });
        ui.add_space(6.0);

        egui::Grid::new("bib-meta").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label("Tags");
            ui.add(egui::TextEdit::singleline(&mut self.tags_text).hint_text("comma, separated, tags").desired_width(440.0));
            ui.end_row();
            ui.label("PDF");
            ui.horizontal(|ui| {
                match &self.pdf_source {
                    Some(p) => {
                        ui.label(p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
                        if ui.small_button("✖").clicked() {
                            self.pdf_source = None;
                        }
                    }
                    None => {
                        ui.weak(if self.mode == FormMode::New { "none" } else { "keep current" });
                    }
                }
                if ui.button("📎 Choose PDF…").clicked()
                    && let Some(p) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).pick_file() {
                        self.pdf_source = Some(p);
                    }
            });
            ui.end_row();
        });

        if changed {
            self.error = None;
            self.refresh_key(lib);
        }

        ui.add_space(6.0);
        egui::CollapsingHeader::new("Preview").default_open(false).show(ui, |ui| {
            let mut preview = self.entry.to_bibtex();
            ui.add(egui::TextEdit::multiline(&mut preview).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY).interactive(false));
        });
    }
}

fn field_row(ui: &mut egui::Ui, entry: &mut BibEntry, field: &str, label: &str, focus: bool) -> bool {
    ui.label(label);
    let mut v = entry.get(field).to_string();
    let r = ui.add(egui::TextEdit::singleline(&mut v).hint_text(field_hint(field)).desired_width(440.0));
    if focus {
        r.request_focus();
    }
    ui.end_row();
    if r.changed() {
        entry.set(field, &v);
        true
    } else {
        false
    }
}

/// Split a comma separated tag list, trimming and de-duplicating.
pub fn parse_tags(s: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in s.split(',').map(|t| t.trim()).filter(|t| !t.is_empty()) {
        if !out.iter().any(|o| o.eq_ignore_ascii_case(t)) {
            out.push(t.to_string());
        }
    }
    out
}

/// Blocking problems: an invalid or duplicate citation key.
pub fn validate(entry: &BibEntry, lib: &Library, editing: Option<u64>) -> Result<(), String> {
    if entry.key.trim().is_empty() {
        return Err("The citation key is empty.".into());
    }
    if !bibtex::is_valid_key(&entry.key) {
        return Err("The citation key may not contain spaces or any of {}(),\"#%'=\\~".into());
    }
    if lib.key_taken_by_other(&entry.key, editing) {
        return Err(format!("Another paper already uses the key '{}'.", entry.key));
    }
    if entry.fields.values().any(|v| !bibtex::braces_balanced(v)) {
        return Err("A field has unbalanced braces { }.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lib_with(key: &str) -> (Library, u64) {
        let mut lib = Library::default();
        let id = lib.add(BibEntry { key: key.into(), ..Default::default() });
        (lib, id)
    }

    #[test]
    fn validation() {
        let (lib, id) = lib_with("taken");
        let mut e = BibEntry { key: "fresh".into(), ..Default::default() };
        assert!(validate(&e, &lib, None).is_ok());
        e.key = "taken".into();
        assert!(validate(&e, &lib, None).is_err());
        assert!(validate(&e, &lib, Some(id)).is_ok(), "editing keeps its own key");
        e.key = "has space".into();
        assert!(validate(&e, &lib, None).is_err());
        e.key = "  ".into();
        assert!(validate(&e, &lib, None).is_err());
        e.key = "ok".into();
        e.set("title", "bad { brace");
        assert!(validate(&e, &lib, None).is_err());
    }

    #[test]
    fn tag_parsing() {
        assert_eq!(parse_tags(" ml, NLP ,, ml , vision"), vec!["ml", "NLP", "vision"]);
        assert!(parse_tags("").is_empty());
    }

    #[test]
    fn paste_fills_form_and_avoids_duplicate_keys() {
        let (lib, _) = lib_with("smith2020");
        let mut f = BibForm::new_paper();
        f.paste = "@inproceedings{smith2020, author={Smith, A.}, title={Graph Things}, booktitle={ICML}, year={2020}}".into();
        f.apply_paste(&lib).unwrap();
        assert_eq!(f.entry.entry_type, "inproceedings");
        assert_eq!(f.entry.get("booktitle"), "ICML");
        assert_eq!(f.entry.key, "smith2020graph", "regenerated because the pasted key is taken");
        assert!(f.auto_key);

        let mut f = BibForm::new_paper();
        f.paste = "@misc{unique1, title={X}}".into();
        f.apply_paste(&Library::default()).unwrap();
        assert_eq!(f.entry.key, "unique1");
        assert!(!f.auto_key, "pasted key is kept");

        let mut f = BibForm::new_paper();
        f.paste = "nothing here".into();
        assert!(f.apply_paste(&lib).is_err());
    }

    #[test]
    fn auto_key_tracks_fields() {
        let lib = Library::default();
        let mut f = BibForm::new_paper();
        f.entry.set("author", "Doe, Jane");
        f.entry.set("year", "2023");
        f.entry.set("title", "A Survey of Things");
        f.refresh_key(&lib);
        assert_eq!(f.entry.key, "doe2023survey");
        f.auto_key = false;
        f.entry.set("year", "1999");
        f.refresh_key(&lib);
        assert_eq!(f.entry.key, "doe2023survey", "manual keys are left alone");
    }

    #[test]
    fn constructors() {
        let mut lib = Library::default();
        let id = lib.add_floating(std::path::Path::new("/x/attention_is-all.pdf"));
        let f = BibForm::to_bib(lib.get(id).unwrap());
        assert!(f.to_bib && f.auto_key && f.mode == FormMode::Edit(id));
        assert_eq!(f.entry.get("title"), "attention is all");
        let f = BibForm::with_key("missing2021");
        assert_eq!(f.entry.key, "missing2021");
        assert!(!f.auto_key);
    }
}
