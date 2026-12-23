//! The search panel beside the editor (a tab next to Files): search and replace across the project's
//! files, with every match listed and a tick on those to replace.

use crate::app::{LeftTab, View, WsState};
use crate::editor::line_start_byte;
use crate::file_edits::{self, FileEdit};
use crate::job::Job;
use crate::search::{FileHits, Hit, LeftOut, Query, Results, Source};
use crate::theme;
use crate::workspace::FileNode;
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontId, RichText, Sense, Stroke, pos2, vec2};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Instant;

/// Replacements that can be undone, newest last.
const MAX_UNDO: usize = 20;
const ROW: f32 = 22.0;
/// How much of a line shows before the match, in characters.
const BEFORE: usize = 9;

/// What the files looked like when they were searched: when the list of
/// files was refreshed, the last edit, how many files are open.
type Stamp = (Instant, Option<Instant>, usize);

#[derive(Default)]
pub struct SearchUi {
    pub query: Query,
    pub replacement: String,
    pub results: Option<Results>,
    left_out: LeftOut,
    /// Files whose matches are hidden (relative paths).
    folded: BTreeSet<String>,
    job: Option<(Job<Results>, Stamp)>,
    /// What was searched last.
    searched: Option<(Query, Stamp)>,
    undo: Vec<Replaced>,
    focus: bool,
}

/// A replacement that was made.
struct Replaced {
    summary: String,
    query: Query,
    edits: Vec<FileEdit>,
    left_out: LeftOut,
}

impl SearchUi {
    /// The matches shown are those of what is typed now.
    pub fn is_current(&self) -> bool {
        self.results.as_ref().is_some_and(|r| r.query == self.query)
    }

    fn chosen(&self, file: &FileHits) -> usize {
        self.left_out.chosen(file).count()
    }
}

#[derive(Clone, Copy)]
enum Row {
    File(usize),
    Hit(usize, usize),
}

enum Action {
    Fold(usize),
    Open(usize, usize),
    /// Leave out (or take back) one match, or all of a file's.
    LeaveOut(usize, Option<usize>, bool),
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// At most `max` characters of `s`, for a label.
fn short(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_string() } else { s.chars().take(max).chain(['…']).collect() }
}

impl WsState {
    /// Show the Search tab with the keyboard in it. Text selected in the
    /// editor, while typing there, becomes what is searched.
    pub fn open_search(&mut self, ctx: &egui::Context) {
        if self.view == View::Write
            && let Some(doc) = self.editor.active_doc()
            && ctx.memory(|m| m.has_focus(doc.id()))
            && let Some(s) = doc.text.get(doc.selection.clone())
            && !s.trim().is_empty()
            && !s.contains('\n')
        {
            self.search.query.text = s.to_string();
            self.search.left_out.clear();
        }
        self.view = View::Write;
        self.show_files = true;
        self.left_tab = LeftTab::Search;
        self.search.focus = true;
    }

    pub(crate) fn search_tab(&mut self, ui: &mut egui::Ui) {
        self.search_fields(ui);
        self.run_search(ui.ctx());
        self.search_buttons(ui);
        ui.add_space(4.0);
        self.search_results(ui);
    }

    /// Search again when the query or the files changed, in the background.
    fn run_search(&mut self, ctx: &egui::Context) {
        let s = &mut self.search;
        if let Some((job, stamp)) = &s.job
            && let Some(result) = job.poll()
        {
            let stamp = *stamp;
            s.job = None;
            match result {
                Ok(r) if r.query == s.query => {
                    s.left_out.follow(&r);
                    s.searched = Some((r.query.clone(), stamp));
                    s.results = Some(r);
                }
                Ok(_) => {} // typed on since: searched again below
                Err(e) => {
                    s.searched = Some((s.query.clone(), stamp));
                    self.toasts.error(format!("The search failed: {e}"));
                }
            }
        }
        if s.query.text.is_empty() {
            s.results = None;
            s.searched = None;
            return;
        }
        let edited = self.editor.docs.iter().filter_map(|d| d.last_edit).max();
        let stamp = (self.last_tree_refresh, edited, self.editor.docs.len());
        if s.job.is_some() || s.searched.as_ref().is_some_and(|(q, at)| *q == s.query && *at == stamp) {
            return;
        }
        let mut sources = Vec::new();
        let mut folders = vec![self.file_tree.iter()];
        // The files in the order of the Files tab.
        while let Some(nodes) = folders.last_mut() {
            match nodes.next() {
                None => {
                    folders.pop();
                }
                Some(FileNode { is_dir: true, children, .. }) => folders.push(children.iter()),
                Some(n) => {
                    let path = self.ws.root.join(&n.rel);
                    let open = self.editor.text_of(&path).map(String::from);
                    sources.push(Source { path, rel: n.rel.clone(), open });
                }
            }
        }
        let query = s.query.clone();
        s.job = Some((Job::spawn(ctx, move || Ok(crate::search::run(query, sources))), stamp));
    }

    fn search_fields(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.search;
        let before = s.query.clone();
        let r = ui.add(egui::TextEdit::singleline(&mut s.query.text).hint_text("Search all files").desired_width(f32::INFINITY));
        if std::mem::take(&mut s.focus) {
            r.request_focus();
            let mut state = egui::text_edit::TextEditState::load(ui.ctx(), r.id).unwrap_or_default();
            let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(s.query.text.chars().count()));
            state.cursor.set_char_range(Some(all));
            state.store(ui.ctx(), r.id);
        }
        let _ = r.accessible_name("Search all files");
        let r = ui.add(egui::TextEdit::singleline(&mut s.replacement).hint_text("Replace with").desired_width(f32::INFINITY));
        let _ = r.accessible_name("Replace with");
        ui.horizontal_wrapped(|ui| {
            ui.toggle_value(&mut s.query.case_sensitive, "Aa").on_hover_text("Match case");
            ui.toggle_value(&mut s.query.whole_word, "Whole word").on_hover_text("Only whole words: “art” doesn't match “part”");
        });
        if s.query != before {
            s.left_out.clear();
        }
    }

    /// Replace, and undo the last replacement.
    fn search_buttons(&mut self, ui: &mut egui::Ui) {
        let s = &self.search;
        let mut replace = false;
        if let Some(r) = s.results.as_ref().filter(|r| !r.files.is_empty()) {
            let counts: Vec<usize> = r.files.iter().map(|f| s.chosen(f)).filter(|&n| n > 0).collect();
            let verb = if s.replacement.is_empty() { "Remove" } else { "Replace" };
            let label = format!("{verb} {} in {}", counts.iter().sum::<usize>(), plural(counts.len(), "file", "files"));
            let hint = "The ticked matches. Open files change in their tab, the others on disk. You can undo it here.";
            replace = ui.add_enabled(s.is_current() && !counts.is_empty(), egui::Button::new(label)).on_hover_text(hint).clicked();
        }
        let mut undo = false;
        if let Some(last) = s.undo.last() {
            ui.horizontal_wrapped(|ui| {
                undo = ui.button("Undo").on_hover_text("Undo this replacement in every file. Files changed since are left as they are.").clicked();
                ui.weak(&last.summary);
            });
        }
        if replace {
            self.replace_in_project();
        }
        if undo {
            self.undo_replace_in_project();
        }
    }

    fn replace_in_project(&mut self) {
        let s = &mut self.search;
        let Some(results) = s.results.take() else { return };
        let left_out = s.left_out.clone();
        let mut edits = Vec::new();
        for f in &results.files {
            if s.chosen(f) > 0 {
                let after = s.left_out.replace(f, &s.replacement);
                edits.push(FileEdit { path: f.path.clone(), before: f.text.clone(), after });
            }
        }
        let out = file_edits::apply(&mut self.editor, edits);
        s.searched = None;
        let count: usize = results.files.iter().filter(|f| out.done.iter().any(|e| e.path == f.path)).map(|f| left_out.chosen(f).count()).sum();
        if !out.done.is_empty() {
            let what = short(&results.query.text, 24);
            let places = format!("{count} in {}", plural(out.done.len(), "file", "files"));
            let summary = if s.replacement.is_empty() {
                format!("Removed “{what}”: {places}")
            } else {
                format!("“{what}” is now “{}”: {places}", short(&s.replacement, 24))
            };
            s.undo.push(Replaced { summary, query: results.query, edits: out.done, left_out });
            if s.undo.len() > MAX_UNDO {
                s.undo.remove(0);
            }
        }
        self.after_file_edits(out.failed);
    }

    fn undo_replace_in_project(&mut self) {
        let s = &mut self.search;
        let Some(last) = s.undo.pop() else { return };
        let out = file_edits::undo(&mut self.editor, &last.edits);
        if last.query == s.query {
            s.left_out = last.left_out;
        }
        s.results = None;
        s.searched = None;
        self.after_file_edits(out.failed);
    }

    fn after_file_edits(&mut self, failed: Vec<String>) {
        // A search under way may have read the files before the change.
        self.search.job = None;
        for e in failed {
            self.toasts.error(e);
        }
        self.request_scan();
    }

    fn search_results(&mut self, ui: &mut egui::Ui) {
        let s = &self.search;
        if s.query.text.is_empty() {
            ui.weak("Finds text in every file of the project, also those that aren't open. Compiled files and the papers' PDFs are left out.");
            return;
        }
        let Some(r) = &s.results else {
            ui.weak("Searching…");
            return;
        };
        let total: usize = r.files.iter().map(|f| f.hits.len()).sum();
        ui.horizontal_wrapped(|ui| {
            ui.weak(if total == 0 { "No matches".to_string() } else { format!("{} in {}", plural(total, "match", "matches"), plural(r.files.len(), "file", "files")) });
            if !r.skipped.is_empty() {
                let p = theme::current(ui);
                ui.label(RichText::new(format!("{} not searched", plural(r.skipped.len(), "file", "files"))).color(p.warning)).on_hover_text(r.skipped.join("\n"));
            }
        });
        let mut rows = Vec::new();
        for (i, f) in r.files.iter().enumerate() {
            rows.push(Row::File(i));
            if !s.folded.contains(&f.rel) {
                rows.extend((0..f.hits.len()).map(|j| Row::Hit(i, j)));
            }
        }
        let mut action = None;
        ui.spacing_mut().item_spacing.y = 1.0;
        egui::ScrollArea::vertical().id_salt("search-results").auto_shrink([false, false]).show_rows(ui, ROW, rows.len(), |ui, range| {
            for row in &rows[range] {
                let a = match *row {
                    Row::File(i) => s.file_row(ui, i, &r.files[i]),
                    Row::Hit(i, j) => s.hit_row(ui, (i, j), &r.files[i], &r.files[i].hits[j]),
                };
                action = a.or(action.take());
            }
        });
        if let Some(a) = action {
            self.search_action(a);
        }
    }

    fn search_action(&mut self, action: Action) {
        let s = &mut self.search;
        let Some(r) = &s.results else { return };
        match action {
            Action::Fold(i) => {
                let rel = &r.files[i].rel;
                if !s.folded.remove(rel) {
                    s.folded.insert(rel.clone());
                }
            }
            Action::LeaveOut(i, hit, out) => {
                let f = &r.files[i];
                let hits = hit.map_or(&f.hits[..], |j| &f.hits[j..=j]);
                s.left_out.set(f, hits, out);
            }
            Action::Open(i, j) => {
                let (f, h) = (&r.files[i], &r.files[i].hits[j]);
                let (path, line, column, found) = (f.path.clone(), h.line, h.range.start - h.line_start, f.text[h.range.clone()].to_string());
                self.show_match(path, line, column, &found);
            }
        }
    }

    /// Open the file with the match selected, or on its line when the match
    /// isn't there any more.
    fn show_match(&mut self, path: PathBuf, line: usize, column: usize, found: &str) {
        self.open_file(&path, None);
        let Some(doc) = self.editor.find_doc(&path).map(|i| &mut self.editor.docs[i]) else { return };
        // By line and column: the editor's line ends may be shorter.
        let start = line_start_byte(&doc.text, line) + column;
        let range = start..start + found.len();
        if doc.text.get(range.clone()) == Some(found) {
            doc.select(range);
        } else {
            doc.goto_line(line);
        }
    }
}

impl SearchUi {
    fn file_row(&self, ui: &mut egui::Ui, i: usize, f: &FileHits) -> Option<Action> {
        let p = theme::current(ui);
        let chosen = self.chosen(f);
        let mut on = chosen > 0;
        let (name, folder) = f.rel.rsplit_once('/').map_or((f.rel.as_str(), ""), |(d, n)| (n, d));
        let font = FontId::proportional(13.5);
        let mut job = LayoutJob::default();
        job.append(name, 0.0, TextFormat::simple(font, p.text));
        let small = FontId::proportional(11.5);
        job.append(&format!("{}", f.hits.len()), 6.0, TextFormat::simple(small.clone(), p.accent));
        job.append(if f.generated { "from the library" } else { folder }, 6.0, TextFormat::simple(small, p.muted));
        let hint = if f.generated {
            format!("{}\nMade from the library, so nothing is replaced here. Change the paper in the library instead.", f.rel)
        } else {
            f.rel.clone()
        };
        let mut action = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if f.generated {
                ui.add_space(4.0);
            } else {
                let tick = egui::Checkbox::without_text(&mut on).indeterminate(chosen > 0 && chosen < f.hits.len());
                let r = ui.add(tick).on_hover_text("Replace in this file");
                if r.changed() {
                    // From partly ticked, a click ticks everything.
                    action = Some(Action::LeaveOut(i, None, chosen == f.hits.len()));
                }
                let _ = r.accessible_name(format!("Replace in {}", f.rel));
            }
            if text_row(ui, job, &format!("{} ({})", f.rel, f.hits.len()), &hint) {
                action = Some(Action::Fold(i));
            }
        });
        action
    }

    fn hit_row(&self, ui: &mut egui::Ui, (i, j): (usize, usize), f: &FileHits, h: &Hit) -> Option<Action> {
        let p = theme::current(ui);
        let mut on = !f.generated && !self.left_out.contains(f, h);
        let replacing = on && !self.replacement.is_empty();
        let rest = &f.text[h.range.end..];
        let line_end = h.range.end + rest.find('\n').unwrap_or(rest.len());
        let line = f.text[h.line_start..line_end].trim();
        let before = f.text[h.line_start..h.range.start].trim_start();
        let after = f.text[h.range.end..line_end].trim_end();
        let cut = before.char_indices().rev().nth(BEFORE).map(|(at, _)| at);
        let before = cut.map_or(before.to_string(), |at| format!("…{}", &before[at..]));

        let font = FontId::proportional(13.0);
        let plain = TextFormat::simple(font.clone(), if on { p.text } else { p.muted });
        let mut job = LayoutJob::default();
        job.append(&before, 0.0, plain.clone());
        let found = &f.text[h.range.clone()];
        if replacing {
            job.append(found, 0.0, TextFormat { strikethrough: Stroke::new(1.0, p.error), ..TextFormat::simple(font.clone(), p.error) });
            job.append(&self.replacement, 0.0, TextFormat::simple(font, p.success));
        } else {
            let background = if on { ui.visuals().selection.bg_fill } else { Color32::TRANSPARENT };
            job.append(found, 0.0, TextFormat { background, ..plain.clone() });
        }
        job.append(&after.chars().take(200).collect::<String>(), 0.0, plain);

        let mut action = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(14.0);
            if !f.generated {
                let r = ui.add(egui::Checkbox::without_text(&mut on)).on_hover_text("Replace this one");
                if r.changed() {
                    action = Some(Action::LeaveOut(i, Some(j), !on));
                }
                let _ = r.accessible_name(format!("Replace {}:{} #{}", f.rel, h.line, j + 1));
            }
            let hint = format!("{}:{}\n{}", f.rel, h.line, short(line, 300));
            if text_row(ui, job, &format!("{}:{}: {}", f.rel, h.line, short(line, 300)), &hint) {
                action = Some(Action::Open(i, j));
            }
        });
        action
    }
}

/// A clickable line of text over the rest of the row, cut off with … where
/// it doesn't fit. True when clicked.
fn text_row(ui: &mut egui::Ui, mut job: LayoutJob, name: &str, hint: &str) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ListItem, true, name));
    if ui.is_rect_visible(rect) {
        if r.hovered() {
            ui.painter().rect_filled(rect, 4.0, ui.visuals().widgets.hovered.weak_bg_fill);
        }
        job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 6.0);
        let galley = ui.painter().layout_job(job);
        ui.painter().galley(pos2(rect.left() + 3.0, rect.center().y - galley.size().y / 2.0), galley, ui.visuals().text_color());
    }
    r.on_hover_text(hint).clicked()
}
