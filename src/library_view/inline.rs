//! Editing one detail of a paper in place: click its title, authors, year…
//! and just that one turns into an input. Enter or a click elsewhere saves
//! it, Esc leaves it as it was. The form (Edit BibTeX) still has everything.

use super::*;
use crate::bibtex::{self, BibEntry, COMMON_EXTRA_FIELDS};
use egui::text::{CCursor, CCursorRange};
use egui::text_edit::TextEditState;

/// The citation key, where a field's name goes. No field can have this name.
pub(super) const KEY: &str = "@key";

/// The detail being edited.
pub struct InlineEdit {
    paper: u64,
    field: String,
    text: String,
    /// The value when it was clicked.
    before: String,
    /// Why it can't be saved as it is.
    error: Option<String>,
    /// Put the keyboard in it the next time it is drawn.
    focus: bool,
    /// Drawn since the last look: it is saved once it goes off screen.
    drawn: bool,
}

impl InlineEdit {
    pub(super) fn is(&self, paper: u64, field: &str) -> bool {
        self.paper == paper && self.field == field
    }
}

/// What a click or a key in the details asks for.
pub(super) enum Act {
    Open(String),
    /// Enter (true), or a click elsewhere.
    Done(bool),
    Cancel,
    SetType(&'static str),
}

/// A field's name as the details show it.
pub(super) fn field_label(field: &str) -> String {
    match field {
        "doi" | "url" | "isbn" | "issn" => field.to_uppercase(),
        "booktitle" => "Book title".into(),
        "howpublished" => "How published".into(),
        "archiveprefix" => "Archive prefix".into(),
        _ => {
            let mut c = field.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
        }
    }
}

/// Shown apart from the other details: above them, or under its own header.
fn shown_apart(field: &str) -> bool {
    matches!(field, "title" | "author" | "abstract")
}

/// The fields to list: those filled in, the required ones that aren't, and
/// the one being edited.
fn detail_fields(entry: &BibEntry, editing: Option<&str>) -> Vec<String> {
    let there = |f: &str| !entry.get(f).trim().is_empty() || editing == Some(f);
    let mut out: Vec<&str> = Vec::new();
    if let Some(spec) = bibtex::entry_spec(&entry.entry_type) {
        for group in spec.required {
            let before = out.len();
            out.extend(group.split('|').filter(|f| there(f)));
            if out.len() == before {
                out.extend(group.split('|').next());
            }
        }
        out.extend(spec.optional.iter().filter(|f| there(f)));
    }
    let rest: Vec<&str> = entry.fields.keys().map(String::as_str).chain(editing).filter(|f| *f != KEY && there(f) && !out.contains(f)).collect();
    out.extend(rest);
    let mut seen = std::collections::HashSet::new();
    out.retain(|f| !shown_apart(f) && seen.insert(*f));
    out.into_iter().map(String::from).collect()
}

/// The fields of the entry's type that aren't on screen, to add.
fn addable_fields(entry: &BibEntry, listed: &[String]) -> Vec<&'static str> {
    let spec = bibtex::entry_spec(&entry.entry_type);
    let of_type = spec.into_iter().flat_map(|s| s.required.iter().flat_map(|g| g.split('|')).chain(s.optional.iter().copied()));
    let mut out: Vec<&'static str> = Vec::new();
    for f in of_type.chain(COMMON_EXTRA_FIELDS.iter().copied()) {
        let above = f == "title" || (f == "author" && shows_author(entry));
        if !above && entry.get(f).trim().is_empty() && !listed.iter().any(|l| l == f) && !out.contains(&f) {
            out.push(f);
        }
    }
    out
}

/// Whether the authors' line shows under the title: not for a book that has
/// editors instead.
fn shows_author(entry: &BibEntry) -> bool {
    !entry.get("author").trim().is_empty() || entry.get("editor").trim().is_empty()
}

/// Text that turns into an input when clicked.
fn clickable(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    let r = ui.add(egui::Label::new(text).wrap().selectable(false).sense(egui::Sense::click()));
    if r.hovered() || r.has_focus() {
        let stroke = egui::Stroke::new(1.0, crate::theme::current(ui).accent);
        ui.painter().rect_stroke(r.rect.expand2(egui::vec2(4.0, 1.0)), 4.0, stroke, egui::StrokeKind::Outside);
    }
    r.on_hover_cursor(egui::CursorIcon::Text)
}

/// A detail of the paper: its value, or the input while it is being edited.
pub(super) fn detail(ui: &mut egui::Ui, edit: &mut Option<InlineEdit>, p: &Paper, field: &str, style: egui::TextStyle) -> Option<Act> {
    if let Some(e) = edit.as_mut().filter(|e| e.is(p.id, field)) {
        return input(ui, e, style);
    }
    let value = if field == KEY { &p.entry.key } else { p.entry.get(field) };
    let shown = match field {
        // As they are: a ~ or \_ in an address isn't LaTeX.
        KEY | "url" | "doi" | "eprint" => value.to_string(),
        "author" | "editor" => bibtex::latex_to_plain(&value.replace(" and ", "; ")),
        _ => bibtex::latex_to_plain(value),
    };
    let text = if shown.trim().is_empty() {
        RichText::new(format!("Add {}", if field == KEY { "a citation key".into() } else { field_label(field).to_lowercase() })).color(crate::theme::current(ui).muted)
    } else {
        RichText::new(shown)
    };
    clickable(ui, text.text_style(style)).on_hover_text("Click to edit").clicked().then(|| Act::Open(field.into()))
}

fn input(ui: &mut egui::Ui, e: &mut InlineEdit, style: egui::TextStyle) -> Option<Act> {
    e.drawn = true;
    let long = e.field == "abstract";
    let id = egui::Id::unique(("library-inline", e.paper, &e.field));
    if e.focus {
        // A fresh state: the caret at the end, and no undo into an older edit.
        let mut state = TextEditState::default();
        state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(e.text.chars().count()))));
        state.store(ui.ctx(), id);
    }
    let mut act = None;
    ui.vertical(|ui| {
        // Several lines, so a long title wraps; Enter saves all the same,
        // except in the abstract, which can have paragraphs.
        let mut te = egui::TextEdit::multiline(&mut e.text).id(id).font(style).hint_text(crate::bibform::field_hint(&e.field)).desired_rows(if long { 6 } else { 1 });
        te = te.desired_width(if e.field == KEY { 240.0 } else { ui.available_width() });
        if !long {
            te = te.return_key(None);
        }
        let r = ui.add(te);
        if e.focus {
            r.request_focus();
            r.scroll_to_me(None);
            e.focus = false;
        }
        if r.changed() {
            e.error = None;
        }
        let (enter, esc) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        if r.lost_focus() && esc {
            act = Some(Act::Cancel);
        } else if !long && enter && (r.has_focus() || r.lost_focus()) {
            act = Some(Act::Done(true));
        } else if r.lost_focus() {
            act = Some(Act::Done(false));
        }
        if let Some(err) = &e.error {
            ui.colored_label(ui.visuals().error_fg_color, format!("{err} Esc cancels."));
        } else if long {
            ui.small("Click elsewhere to save, Esc to cancel");
        }
    });
    act
}

/// The rows of the details that come from the BibTeX entry.
pub(super) fn entry_rows(ui: &mut egui::Ui, edit: &mut Option<InlineEdit>, p: &Paper) -> Option<Act> {
    let mut act = None;
    ui.weak("Type");
    let label = bibtex::entry_spec(&p.entry.entry_type).map(|s| s.label).unwrap_or(&p.entry.entry_type);
    let r = clickable(ui, label).on_hover_text("Click to change");
    egui::Popup::menu(&r).show(|ui| {
        for spec in bibtex::ENTRY_TYPES {
            if ui.selectable_label(p.entry.entry_type == spec.name, spec.label).clicked() {
                act = Some(Act::SetType(spec.name));
            }
        }
    });
    ui.end_row();

    let editing = edit.as_ref().filter(|e| e.paper == p.id).map(|e| e.field.clone());
    let fields = detail_fields(&p.entry, editing.as_deref());
    for f in &fields {
        ui.weak(field_label(f));
        let open = editing.as_ref() == Some(f);
        if f == "url" && !open && !p.entry.get(f).trim().is_empty() {
            ui.horizontal_top(|ui| {
                if ui.small_button("↗").on_hover_text("Open in the browser").clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(p.entry.get(f).trim()));
                }
                act = detail(ui, edit, p, f, egui::TextStyle::Body).or(act.take());
            });
        } else {
            act = detail(ui, edit, p, f, egui::TextStyle::Body).or(act.take());
        }
        ui.end_row();
    }
    let more = addable_fields(&p.entry, &fields);
    if !more.is_empty() {
        ui.weak("");
        ui.menu_button("+ Add field", |ui| {
            for f in more {
                if ui.button(field_label(f)).clicked() {
                    act = Some(Act::Open(f.into()));
                }
            }
        });
        ui.end_row();
    }
    act
}

/// The title and the authors, above the details.
pub(super) fn heading(ui: &mut egui::Ui, edit: &mut Option<InlineEdit>, p: &Paper) -> Option<Act> {
    let mut act = detail(ui, edit, p, "title", egui::TextStyle::Heading);
    if shows_author(&p.entry) || edit.as_ref().is_some_and(|e| e.is(p.id, "author")) {
        act = detail(ui, edit, p, "author", egui::TextStyle::Body).or(act);
    }
    act
}

/// The abstract, folded until opened.
pub(super) fn abstract_text(ui: &mut egui::Ui, edit: &mut Option<InlineEdit>, p: &Paper) -> Option<Act> {
    const FIELD: &str = "abstract";
    if edit.as_ref().is_some_and(|e| e.is(p.id, FIELD)) {
        ui.add_space(8.0);
        ui.strong("Abstract");
    } else if p.entry.get(FIELD).is_empty() {
        return None;
    } else {
        ui.add_space(8.0);
        let folded = egui::CollapsingHeader::new("Abstract").default_open(false);
        return folded.show(ui, |ui| detail(ui, edit, p, FIELD, egui::TextStyle::Body)).body_returned.flatten();
    }
    detail(ui, edit, p, FIELD, egui::TextStyle::Body)
}

impl WsState {
    pub(super) fn inline_act(&mut self, id: u64, act: Option<Act>) {
        match act {
            None => {}
            Some(Act::Cancel) => self.lib_ui.inline = None,
            Some(Act::Done(enter)) => {
                if !self.finish_inline_edit()
                    && let Some(e) = &mut self.lib_ui.inline
                {
                    e.focus = enter;
                }
            }
            Some(Act::Open(field)) => {
                if !self.finish_inline_edit() {
                    return;
                }
                let Some(p) = self.library.get(id) else { return };
                let before = if field == KEY { p.entry.key.clone() } else { p.entry.get(&field).to_string() };
                self.lib_ui.inline = Some(InlineEdit { paper: id, field, text: before.clone(), before, error: None, focus: true, drawn: true });
            }
            Some(Act::SetType(name)) => {
                if self.finish_inline_edit()
                    && let Some(p) = self.library.get_mut(id)
                    && p.entry.entry_type != name
                {
                    p.entry.entry_type = name.into();
                    p.touch();
                    self.mark_library_dirty();
                }
            }
        }
    }

    /// Save the detail being edited, if any, and close its input. When it
    /// can't be saved the input stays, saying why, and this is false.
    pub(super) fn finish_inline_edit(&mut self) -> bool {
        let Some(e) = &mut self.lib_ui.inline else { return true };
        if e.text != e.before && self.library.get(e.paper).is_some() {
            let text = if e.field == "abstract" { e.text.trim().to_string() } else { e.text.split_whitespace().collect::<Vec<_>>().join(" ") };
            let checked = if e.field == KEY {
                crate::bibform::validate(&BibEntry { key: text.clone(), ..Default::default() }, &self.library, Some(e.paper))
            } else if bibtex::braces_balanced(&text) {
                Ok(())
            } else {
                Err("The braces { } don't match.".into())
            };
            if let Err(err) = checked {
                e.error = Some(err);
                return false;
            }
            let new_key = (e.field == KEY).then(|| (e.before.clone(), text.clone()));
            if let Some(p) = self.library.get_mut(e.paper) {
                if e.field == KEY {
                    p.entry.key = text;
                } else {
                    p.entry.set(&e.field, &text);
                }
                p.touch();
            }
            self.lib_ui.inline = None;
            self.mark_library_dirty();
            if let Some((old, new)) = new_key.filter(|(old, new)| old != new) {
                self.rename_everywhere(crate::texscan::names::NameKind::Cite, &old, &new);
            }
        }
        self.lib_ui.inline = None;
        true
    }

    /// Close the input whatever is in it: saved if it can be, or else said.
    pub(crate) fn settle_inline_edit(&mut self) {
        if !self.finish_inline_edit()
            && let Some(e) = self.lib_ui.inline.take()
        {
            let what = if e.field == KEY { "citation key".into() } else { field_label(&e.field).to_lowercase() };
            self.toasts.error(format!("The {what} wasn't changed. {}", e.error.unwrap_or_default()));
        }
    }

    /// Every frame: an input that went off screen (another paper, another
    /// view) is done.
    pub(crate) fn settle_hidden_inline_edit(&mut self) {
        if self.lib_ui.inline.as_mut().is_some_and(|e| !std::mem::take(&mut e.drawn)) {
            self.settle_inline_edit();
        }
    }
}

#[cfg(test)]
#[path = "inline_tests.rs"]
mod tests;
