//! Undo and redo in the library: annotations, notes, ideas, tags, status and
//! rating, and deleting a paper. Each paper has its own steps, so ⌘Z never
//! edits a paper that isn't on screen; a deleted paper comes back whatever is
//! on screen. The paper is compared with how it was the frame before, so
//! whatever changes it is recorded without having to say so. Its BibTeX
//! details and attaching a PDF are not covered.

use super::PaperTab;
use super::delete::Deleted;
use crate::app::WsState;
use crate::library::{Annotation, Paper, ReadStatus};
use egui::text::{CCursor, CCursorRange};
use std::sync::Arc;

/// Typing in the same field with shorter pauses than this (in seconds) is one step.
const GROUP_WINDOW: f64 = 1.2;
/// Keep at most this many steps, all papers together.
const MAX_STEPS: usize = 500;

/// A text field of the paper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    Notes,
    Ideas,
    /// The text of the annotation with this id.
    Comment(u64),
}

/// The parts of a paper that can be undone.
#[derive(Debug, Clone, PartialEq)]
struct Content {
    notes: String,
    ideas: String,
    tags: Vec<String>,
    status: ReadStatus,
    rating: u8,
    annotations: Vec<Annotation>,
}

impl Content {
    fn of(p: &Paper) -> Self {
        Content { notes: p.notes.clone(), ideas: p.ideas.clone(), tags: p.tags.clone(), status: p.status, rating: p.rating, annotations: p.annotations.clone() }
    }

    /// Same as `of(p) == *self`, without copying anything.
    fn is(&self, p: &Paper) -> bool {
        self.status == p.status && self.rating == p.rating && self.tags == p.tags && self.notes == p.notes && self.ideas == p.ideas && self.annotations == p.annotations
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Change<T> {
    before: T,
    after: T,
}

impl<T: Clone + PartialEq> Change<T> {
    fn between(before: &T, after: &T) -> Option<Self> {
        (before != after).then(|| Change { before: before.clone(), after: after.clone() })
    }

    fn side(&self, undo: bool) -> &T {
        if undo { &self.before } else { &self.after }
    }
}

/// An annotation and its place in the paper's list (`None`: not there).
type Placed = Option<(usize, Annotation)>;

#[derive(Clone, Default)]
struct Step {
    paper: u64,
    /// The paper was deleted, and nothing else.
    deleted: Option<Arc<Deleted>>,
    notes: Option<Change<String>>,
    ideas: Option<Change<String>>,
    tags: Option<Change<Vec<String>>>,
    status: Option<Change<ReadStatus>>,
    rating: Option<Change<u8>>,
    annotations: Vec<Change<Placed>>,
    /// When it was last added to.
    time: f64,
    /// The mouse press it was made in, if the button was still down.
    press: Option<f64>,
}

impl Step {
    fn between(paper: u64, before: &Content, after: &Content) -> Self {
        let place = |c: &Content, id: u64| c.annotations.iter().position(|a| a.id == id).map(|i| (i, c.annotations[i].clone()));
        let mut annotations: Vec<Change<Placed>> = Vec::new();
        for (i, a) in before.annotations.iter().enumerate() {
            let now = place(after, a.id);
            if now.as_ref().map(|(_, n)| n) != Some(a) {
                annotations.push(Change { before: Some((i, a.clone())), after: now });
            }
        }
        for (i, a) in after.annotations.iter().enumerate() {
            if !before.annotations.iter().any(|b| b.id == a.id) {
                annotations.push(Change { before: None, after: Some((i, a.clone())) });
            }
        }
        Step {
            paper,
            notes: Change::between(&before.notes, &after.notes),
            ideas: Change::between(&before.ideas, &after.ideas),
            tags: Change::between(&before.tags, &after.tags),
            status: Change::between(&before.status, &after.status),
            rating: Change::between(&before.rating, &after.rating),
            annotations,
            ..Default::default()
        }
    }

    /// The field typed in, when that is all this step did.
    fn typed_in(&self) -> Option<Field> {
        if self.tags.is_some() || self.status.is_some() || self.rating.is_some() {
            return None;
        }
        match (&self.notes, &self.ideas, self.annotations.as_slice()) {
            (Some(_), None, []) => Some(Field::Notes),
            (None, Some(_), []) => Some(Field::Ideas),
            (None, None, [Change { before: Some((_, a)), after: Some((_, b)) }]) => {
                let only_text = a.text != b.text && a.color == b.color && a.kind == b.kind && a.page == b.page;
                only_text.then_some(Field::Comment(a.id))
            }
            _ => None,
        }
    }

    fn texts(&self, field: Field) -> Option<(&str, &str)> {
        match field {
            Field::Notes => self.notes.as_ref().map(|c| (c.before.as_str(), c.after.as_str())),
            Field::Ideas => self.ideas.as_ref().map(|c| (c.before.as_str(), c.after.as_str())),
            Field::Comment(id) => self.annotations.iter().find_map(|c| match (&c.before, &c.after) {
                (Some((_, a)), Some((_, b))) if a.id == id => Some((a.text.as_str(), b.text.as_str())),
                _ => None,
            }),
        }
    }

    fn apply(&self, p: &mut Paper, undo: bool) {
        if let Some(c) = &self.notes {
            p.notes = c.side(undo).clone();
        }
        if let Some(c) = &self.ideas {
            p.ideas = c.side(undo).clone();
        }
        if let Some(c) = &self.tags {
            p.tags = c.side(undo).clone();
        }
        if let Some(c) = &self.status {
            p.status = *c.side(undo);
        }
        if let Some(c) = &self.rating {
            p.rating = *c.side(undo);
        }
        // Take the changed ones out, then put them back from the lowest place
        // up, so that each lands where it was (what overlaps what depends on it).
        p.annotations.retain(|a| !self.annotations.iter().any(|c| c.side(!undo).as_ref().is_some_and(|(_, x)| x.id == a.id)));
        let mut back: Vec<&(usize, Annotation)> = self.annotations.iter().filter_map(|c| c.side(undo).as_ref()).collect();
        back.sort_by_key(|(i, _)| *i);
        for (i, a) in back {
            p.annotations.insert((*i).min(p.annotations.len()), a.clone());
        }
        p.touch();
    }
}

/// Where the caret goes, in characters, when `from` becomes `to`: the end of
/// what changed.
fn caret_after(from: &str, to: &str) -> usize {
    let (from, to): (Vec<char>, Vec<char>) = (from.chars().collect(), to.chars().collect());
    let most = from.len().min(to.len());
    let prefix = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let suffix = from.iter().rev().zip(to.iter().rev()).take(most - prefix).take_while(|(a, b)| a == b).count();
    to.len() - suffix
}

#[derive(Default)]
pub struct LibraryHistory {
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// The paper on screen as of the last frame.
    seen: Option<(u64, Content)>,
}

impl LibraryHistory {
    /// Take the paper as it is now, without recording how it got there.
    fn look(&mut self, p: &Paper) {
        if !self.seen.as_ref().is_some_and(|(id, c)| *id == p.id && c.is(p)) {
            self.seen = Some((p.id, Content::of(p)));
        }
    }

    /// Record what changed in the paper since the last look, if anything.
    /// `press` is when the mouse button, if down, was pressed.
    fn record(&mut self, p: &Paper, time: f64, press: Option<f64>) {
        let Some((_, before)) = self.seen.as_ref().filter(|(id, c)| *id == p.id && !c.is(p)) else { return };
        let after = Content::of(p);
        let step = Step { time, press, ..Step::between(p.id, before, &after) };
        let last = self.undo.last_mut().filter(|l| l.paper == p.id);
        let had_redo = self.redo.iter().any(|s| s.paper == p.id);
        self.redo.retain(|s| s.paper != p.id);
        match last {
            Some(last) if !had_redo && last.typed_in().is_some() && last.typed_in() == step.typed_in() && time - last.time < GROUP_WINDOW => {
                for (old, new) in [(&mut last.notes, step.notes), (&mut last.ideas, step.ideas)] {
                    if let (Some(old), Some(new)) = (old, new) {
                        old.after = new.after;
                    }
                }
                for (old, new) in last.annotations.iter_mut().zip(step.annotations) {
                    old.after = new.after;
                }
                last.time = time;
            }
            // One sweep of the eraser is one step.
            Some(last) if !had_redo && press.is_some() && last.press == press => {
                let mut start = p.clone();
                before.clone_into_paper(&mut start);
                last.apply(&mut start, true);
                *last = Step { time, press, ..Step::between(p.id, &Content::of(&start), &after) };
            }
            _ => self.push(step),
        }
        self.seen = Some((p.id, after));
    }

    fn push(&mut self, step: Step) {
        self.undo.push(step);
        if self.undo.len() > MAX_STEPS {
            self.undo.remove(0);
        }
    }

    /// Record that a paper was deleted.
    pub(super) fn record_deleted(&mut self, d: Deleted) {
        let paper = d.paper.id;
        self.redo.retain(|s| s.paper != paper);
        self.push(Step { paper, deleted: Some(Arc::new(d)), ..Default::default() });
    }

    /// The deletion that undo (or redo) comes to next, if it is one. Undo
    /// brings back any paper; redo deletes only the one on screen.
    fn take_deleted(&mut self, on_screen: Option<u64>, undo: bool) -> Option<Arc<Deleted>> {
        let steps = if undo { &mut self.undo } else { &mut self.redo };
        let i = steps.iter().rposition(|s| Some(s.paper) == on_screen || (undo && s.deleted.is_some()))?;
        steps[i].deleted.is_some().then(|| steps.remove(i).deleted).flatten()
    }

    /// Undo (or redo) the paper's last step. Returns the step.
    fn travel(&mut self, p: &mut Paper, undo: bool) -> Option<Step> {
        let (from, to) = if undo { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        let step = from.remove(from.iter().rposition(|s| s.paper == p.id)?);
        step.apply(p, undo);
        // Typing or erasing after this starts a step of its own.
        to.push(Step { time: f64::NEG_INFINITY, press: None, ..step.clone() });
        self.look(p);
        Some(step)
    }
}

impl Content {
    fn clone_into_paper(&self, p: &mut Paper) {
        let c = self.clone();
        (p.notes, p.ideas, p.tags, p.status, p.rating, p.annotations) = (c.notes, c.ideas, c.tags, c.status, c.rating, c.annotations);
    }
}

fn typing_id() -> egui::Id {
    egui::Id::unique("library-undo-typing")
}

/// Call for each text field of a paper, so ⌘Z in it is the library's undo.
/// Other fields (search, a new tag) keep their own.
pub(crate) fn text_field(r: &egui::Response, field: Field) {
    if r.has_focus() {
        r.ctx.data_mut(|d| d.insert_temp(typing_id(), (r.id, field)));
    }
}

impl WsState {
    /// ⌘Z and ⇧⌘Z in the library, before the paper is drawn.
    pub(super) fn library_undo_keys(&mut self, ctx: &egui::Context) {
        let on_screen = self.lib_ui.selected.filter(|id| self.library.get(*id).is_some());
        if let Some(p) = on_screen.and_then(|id| self.library.get(id)) {
            self.lib_ui.history.look(p);
        }
        let typing: Option<(egui::Id, Field)> = ctx.data(|d| d.get_temp(typing_id())).filter(|(id, _)| ctx.memory(|m| m.has_focus(*id)));
        let elsewhere = typing.is_none() && ctx.text_edit_focused();
        // Not in the middle of a stroke, nor behind a dialog.
        if elsewhere || self.form.is_some() || self.lib_ui.confirm_delete.is_some() || ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        use crate::keymap::{Command, pressed};
        let (redo, undo) = (pressed(ctx, Command::Redo), pressed(ctx, Command::Undo));
        if !(undo || redo) {
            return;
        }
        if let Some(d) = self.lib_ui.history.take_deleted(on_screen, undo) {
            if undo {
                self.restore_paper(&d);
                self.lib_ui.history.redo.push(Step { paper: d.paper.id, deleted: Some(d), ..Default::default() });
            } else if let Some(again) = self.remove_paper(d.paper.id) {
                self.lib_ui.history.record_deleted(again);
            }
            return;
        }
        let Some(p) = on_screen.and_then(|id| self.library.get_mut(id)) else { return };
        let Some(step) = self.lib_ui.history.travel(p, undo) else { return };
        if let Some((id, field)) = typing
            && let Some((before, after)) = step.texts(field)
            && let Some(mut state) = egui::text_edit::TextEditState::load(ctx, id)
        {
            let caret = if undo { caret_after(after, before) } else { caret_after(before, after) };
            state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(caret))));
            state.store(ctx, id);
        }
        if self.lib_ui.tab == PaperTab::Reader {
            self.show_undone(&step, undo);
        }
        self.mark_library_dirty();
    }

    /// In the reader, go to what was undone, or say it if the reader doesn't show it.
    fn show_undone(&mut self, step: &Step, undo: bool) {
        let places: Vec<(usize, f32)> = step.annotations.iter().filter_map(|c| c.before.as_ref().or(c.after.as_ref())).map(|(_, a)| (a.page, a.bounds()[1])).collect();
        if let Some(&(page, y)) = places.first()
            && !places.iter().any(|(p, _)| *p == self.reader.current_page)
        {
            self.reader.scroll_to(page, y, false);
        }
        let hidden = self.lib_ui.hide_reader_notes;
        let what = [
            (step.tags.is_some(), "tags"),
            (step.status.is_some(), "reading status"),
            (step.rating.is_some(), "rating"),
            (hidden && step.notes.is_some(), "notes"),
            (hidden && step.ideas.is_some(), "ideas"),
        ];
        if let Some((_, what)) = what.iter().find(|(changed, _)| *changed) {
            self.toasts.info(format!("{} the change to the paper's {what}", if undo { "Undid" } else { "Redid" }));
        }
    }

    /// Record what this frame changed in the paper on screen.
    pub(super) fn record_library_changes(&mut self, ctx: &egui::Context) {
        if let Some(p) = self.lib_ui.selected.and_then(|id| self.library.get(id)) {
            let (time, press) = ctx.input(|i| (i.time, i.pointer.press_start_time().filter(|_| i.pointer.any_down())));
            self.lib_ui.history.record(p, time, press);
        }
    }
}

#[cfg(test)]
#[path = "undo_tests.rs"]
mod tests;
