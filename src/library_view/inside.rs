//! Searching inside the papers: the text of their PDFs, and the comments and
//! post-its on them. The matches take the place of the list of papers, and a
//! click on one shows it in the reader.

use super::*;
use crate::paper_search::{self, PaperIndex, Snippet};
use egui::text::{LayoutJob, TextFormat};
use std::collections::HashSet;

/// Matches shown for each paper until it is unfolded.
const FIRST_HITS: usize = 3;
/// Shorter queries match nearly everything.
const MIN_CHARS: usize = 2;
/// The page numbers' column.
const PAGE_WIDTH: f32 = 46.0;

#[derive(Default)]
pub struct InsideSearch {
    /// The search box looks inside the papers, not at their details.
    pub on: bool,
    index: PaperIndex,
    /// Papers showing all their matches, for `query`.
    unfolded: HashSet<u64>,
    query: String,
    /// The match clicked last.
    current: Option<(u64, Place)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Place {
    Text { page: usize, nth: usize },
    Annotation { id: u64, page: usize, y: f32 },
}

/// One line of the results.
struct Row {
    place: Place,
    snippet: Snippet,
    /// The annotation's, or none for the text.
    color: Option<Color32>,
}

/// What was clicked.
enum Click {
    Paper,
    Row(Place),
    Unfold,
}

/// The matches in one paper.
struct Group {
    id: u64,
    rows: Vec<Row>,
    /// Including the ones past those kept.
    total: usize,
}

impl InsideSearch {
    /// Whether matches take the place of the list of papers.
    fn active(&self, query: &str) -> bool {
        self.on && query.trim().chars().count() >= MIN_CHARS
    }
}

impl WsState {
    /// The switch below the search box.
    pub(super) fn search_mode(&mut self, ui: &mut egui::Ui) {
        let inside = &mut self.lib_ui.inside;
        ui.horizontal(|ui| {
            ui.weak("Search");
            ui.selectable_value(&mut inside.on, false, "Details").on_hover_text("Title, author, year, venue, key, tags and notes");
            if ui.selectable_value(&mut inside.on, true, "Inside papers").on_hover_text("The text of the PDFs, and your comments and post-its on them").clicked() {
                inside.index.refresh();
            }
        });
    }

    /// The matches inside the papers. Returns false when there is no search
    /// to show, and the list of papers goes there.
    pub(super) fn inside_results(&mut self, ui: &mut egui::Ui, ids: &[u64]) -> bool {
        let query = self.lib_ui.query.trim().to_string();
        if self.lib_ui.inside.on {
            let cache = paper_search::cache_file(&crate::config::active_path(ui.ctx()), &self.ws.root);
            let pdfs = self.library.papers.iter().filter_map(|p| p.pdf.clone()).collect();
            self.lib_ui.inside.index.poll(ui.ctx(), &self.ws.root, &cache, pdfs);
        }
        if !self.lib_ui.inside.active(&query) {
            return false;
        }
        let inside = &mut self.lib_ui.inside;
        if inside.query != query {
            inside.query = query.clone();
            inside.unfolded.clear();
            inside.current = None;
        }
        let papers: Vec<&Paper> = ids.iter().filter_map(|id| self.library.get(*id)).collect();
        let searched = inside.index.search(&query, papers.iter().filter_map(|p| p.pdf.as_deref()));
        if !searched {
            ui.ctx().request_repaint();
        }
        let groups: Vec<Group> = papers.iter().filter_map(|p| inside.group(p, &query)).collect();
        inside.summary(ui, &papers, &groups, searched);
        let clicked = self.result_list(ui, &groups);
        if let Some((id, click)) = clicked {
            self.open_result(id, click, &query);
        }
        true
    }

    fn result_list(&self, ui: &mut egui::Ui, groups: &[Group]) -> Option<(u64, Click)> {
        let inside = &self.lib_ui.inside;
        let mut clicked = None;
        egui::ScrollArea::vertical().id_salt("inside-results").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for g in groups {
                let Some(p) = self.library.get(g.id) else { continue };
                let mut click = |c: Click| clicked = Some((g.id, c));
                if paper_row(ui, p, g.total, self.lib_ui.selected == Some(g.id)) {
                    click(Click::Paper);
                }
                let unfolded = inside.unfolded.contains(&g.id);
                let shown = if unfolded { g.rows.len() } else { g.rows.len().min(FIRST_HITS) };
                for (i, row) in g.rows[..shown].iter().enumerate() {
                    if hit_row(ui, (g.id, i), row, inside.current == Some((g.id, row.place))) {
                        click(Click::Row(row.place));
                    }
                }
                let label = match g.rows.len() - shown {
                    _ if unfolded && g.total > shown => Some(format!("Show fewer (the first {shown} of {} are listed)", g.total)),
                    _ if unfolded => Some("Show fewer".into()),
                    0 => None,
                    more => Some(format!("Show {more} more")),
                };
                if let Some(label) = label {
                    ui.horizontal(|ui| {
                        ui.add_space(PAGE_WIDTH);
                        if ui.link(RichText::new(label).small()).clicked() {
                            click(Click::Unfold);
                        }
                    });
                }
                ui.add_space(8.0);
            }
        });
        clicked
    }

    fn open_result(&mut self, id: u64, click: Click, query: &str) {
        let place = match click {
            Click::Unfold => {
                if !self.lib_ui.inside.unfolded.remove(&id) {
                    self.lib_ui.inside.unfolded.insert(id);
                }
                return;
            }
            Click::Paper => None,
            Click::Row(place) => Some(place),
        };
        self.lib_ui.selected = Some(id);
        let Some(place) = place else { return };
        self.lib_ui.inside.current = Some((id, place));
        if self.library.get(id).is_none_or(|p| p.pdf.is_none()) {
            // Its PDF was detached: the annotations are in the overview.
            self.lib_ui.tab = PaperTab::Overview;
            return;
        }
        self.lib_ui.tab = PaperTab::Reader;
        self.ensure_reader_loaded(id);
        match place {
            Place::Text { page, nth } => self.reader.open_match(query, page, nth),
            Place::Annotation { id, page, y } => self.reader.open_annotation(page, id, y),
        }
    }
}

impl InsideSearch {
    /// The matches in a paper: the annotations, then the text.
    fn group(&self, p: &Paper, query: &str) -> Option<Group> {
        let mut rows: Vec<Row> = p
            .annotations_in_reading_order()
            .into_iter()
            .filter_map(|a| {
                let snippet = paper_search::find_in_note(&a.text, query)?;
                Some(Row { place: Place::Annotation { id: a.id, page: a.page, y: a.bounds()[1] }, snippet, color: Some(rgb(a.color)) })
            })
            .collect();
        let mut total = rows.len();
        if let Some(hits) = p.pdf.as_deref().and_then(|pdf| self.index.hits(pdf)) {
            total += hits.total;
            rows.extend(hits.list.iter().map(|h| Row { place: Place::Text { page: h.page, nth: h.nth }, snippet: h.snippet.clone(), color: None }));
        }
        (total > 0).then_some(Group { id: p.id, rows, total })
    }

    /// How many matches there are, and what couldn't be searched.
    fn summary(&self, ui: &mut egui::Ui, papers: &[&Paper], groups: &[Group], searched: bool) {
        let reading = self.index.reading();
        ui.horizontal_wrapped(|ui| {
            let total: usize = groups.iter().map(|g| g.total).sum();
            let s = |n: usize, one: &str, more: &str| format!("{n} {}", if n == 1 { one } else { more });
            if total > 0 {
                ui.weak(format!("{} in {}", s(total, "match", "matches"), s(groups.len(), "paper", "papers")));
            } else if searched && reading.is_none() {
                ui.weak("No matches inside the papers");
            }
            if let Some((done, all)) = reading {
                ui.spinner();
                ui.weak(format!("Reading the PDFs: {done} of {all}")).on_hover_text("Only the first time: their text is kept for later searches.");
            }
            let silent: Vec<&str> = papers.iter().filter(|p| p.pdf.as_deref().is_some_and(|f| self.index.has_no_text(f))).map(|p| p.entry.key.as_str()).collect();
            if !silent.is_empty() {
                ui.weak(format!("· {} without text", s(silent.len(), "PDF", "PDFs")))
                    .on_hover_text(format!("Scanned pages have no text to search, and a missing or broken PDF can't be read: {}", silent.join(", ")));
            }
        });
    }
}

/// `text` with a dot for each character the app's fonts can't draw: a
/// paper's mathematics would show as a row of boxes.
fn drawable(ui: &egui::Ui, text: &str, font: &egui::FontId) -> String {
    if text.is_ascii() {
        return text.into();
    }
    ui.fonts_mut(|f| text.chars().map(|c| if f.has_glyph(font, c) { c } else { '·' }).collect())
}

/// Text on at most `rows` lines of `width`, cut with "…".
fn galley(ui: &egui::Ui, parts: &[(&str, TextFormat)], width: f32, rows: usize) -> std::sync::Arc<egui::Galley> {
    let mut job = LayoutJob::default();
    for (text, format) in parts {
        job.append(&drawable(ui, text, &format.font_id), 0.0, format.clone());
    }
    job.wrap = egui::text::TextWrapping { max_width: width, max_rows: rows, ..Default::default() };
    ui.painter().layout_job(job)
}

fn format(ui: &egui::Ui, style: egui::TextStyle, color: Color32) -> TextFormat {
    TextFormat { font_id: style.resolve(ui.style()), color, ..Default::default() }
}

/// A clickable row with the list's hover and selection colours.
fn row(ui: &mut egui::Ui, height: f32, selected: bool, label: impl Fn() -> String) -> (egui::Rect, egui::Response) {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label()));
        if selected {
            ui.painter().rect_filled(rect, 4.0, ui.visuals().selection.bg_fill);
        } else if r.hovered() {
            ui.painter().rect_filled(rect, 4.0, ui.visuals().widgets.hovered.weak_bg_fill);
        }
    }
    (rect, r)
}

/// The paper above its matches.
fn paper_row(ui: &mut egui::Ui, p: &Paper, total: usize, selected: bool) -> bool {
    let (body, small) = (ui.text_style_height(&egui::TextStyle::Body), ui.text_style_height(&egui::TextStyle::Small));
    let (rect, r) = row(ui, body + small + 8.0, selected, || p.entry.display_title().to_string());
    if ui.is_rect_visible(rect) {
        let inner = rect.shrink2(egui::vec2(6.0, 3.0));
        let muted = format(ui, egui::TextStyle::Small, ui.visuals().weak_text_color());
        let count = galley(ui, &[(&total.to_string(), muted.clone())], f32::INFINITY, 1);
        let strong = ui.visuals().strong_text_color();
        let title = galley(ui, &[(&p.entry.display_title(), format(ui, egui::TextStyle::Body, strong))], inner.width() - count.size().x - 8.0, 1);
        let meta = galley(ui, &[(&format!("{} {}", p.entry.display_authors(), p.entry.get("year")), muted)], inner.width(), 1);
        let painter = ui.painter();
        painter.galley(egui::pos2(inner.right() - count.size().x, inner.top() + (body - small) / 2.0), count, strong);
        painter.galley(inner.min, title, strong);
        painter.galley(inner.min + egui::vec2(0.0, body + 2.0), meta, strong);
    }
    r.clicked()
}

/// One match: its page, and the words around it.
fn hit_row(ui: &mut egui::Ui, id: (u64, usize), hit: &Row, selected: bool) -> bool {
    let page = match hit.place {
        Place::Text { page, .. } | Place::Annotation { page, .. } => page + 1,
    };
    let Snippet { before, found, after } = &hit.snippet;
    let line = ui.text_style_height(&egui::TextStyle::Small);
    let (rect, r) = ui.push_id(id, |ui| row(ui, line * 2.0 + 6.0, selected, || format!("Page {page}: {before}{found}{after}"))).inner;
    if ui.is_rect_visible(rect) {
        let inner = rect.shrink2(egui::vec2(6.0, 3.0));
        let palette = crate::theme::current(ui);
        let normal = format(ui, egui::TextStyle::Small, palette.text);
        let marked = TextFormat { background: Color32::from_rgba_unmultiplied(255, 200, 0, 90), color: ui.visuals().strong_text_color(), ..normal.clone() };
        let number = galley(ui, &[(&format!("p. {page}"), format(ui, egui::TextStyle::Small, palette.muted))], PAGE_WIDTH, 1);
        let text = galley(ui, &[(before, normal.clone()), (found, marked), (after, normal)], inner.width() - PAGE_WIDTH, 2);
        let painter = ui.painter();
        painter.galley(inner.min, number, palette.text);
        if let Some(color) = hit.color {
            let bar = egui::Rect::from_min_size(inner.min + egui::vec2(PAGE_WIDTH - 9.0, 1.0), egui::vec2(4.0, inner.height() - 2.0));
            painter.rect_filled(bar, 2.0, color);
        }
        painter.galley(inner.min + egui::vec2(PAGE_WIDTH, 0.0), text, palette.text);
    }
    let kind = if hit.color.is_some() { "Your note, " } else { "" };
    r.on_hover_text(format!("{kind}page {page}: show it in the reader")).clicked()
}
