//! The "Library" view: list of papers with search and filters, a per-paper
//! overview (metadata, reading stats, notes, ideas, annotations, where it is
//! cited) and a PDF reader with annotation tools and side notes.

use crate::app::{View, WsState};
use crate::bibform::BibForm;
use crate::library::{self, Library, Paper, ReadStatus};
use egui::{Color32, RichText};

mod list;
mod paper;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CiteFilter {
    #[default]
    All,
    Cited,
    Uncited,
    /// Kept only for reading, not in the .bib.
    NotInBib,
}

impl CiteFilter {
    const ALL: [CiteFilter; 4] = [CiteFilter::All, CiteFilter::Cited, CiteFilter::Uncited, CiteFilter::NotInBib];
    fn label(self) -> &'static str {
        match self {
            CiteFilter::All => "Cited or not",
            CiteFilter::Cited => "Cited in project",
            CiteFilter::Uncited => "Not cited yet",
            CiteFilter::NotInBib => "Not in the .bib",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortBy {
    #[default]
    RecentlyAdded,
    RecentlyOpened,
    Title,
    Author,
    Year,
    Key,
}

impl SortBy {
    const ALL: [SortBy; 6] = [SortBy::RecentlyAdded, SortBy::RecentlyOpened, SortBy::Title, SortBy::Author, SortBy::Year, SortBy::Key];
    fn label(self) -> &'static str {
        match self {
            SortBy::RecentlyAdded => "Recently added",
            SortBy::RecentlyOpened => "Recently opened",
            SortBy::Title => "Title",
            SortBy::Author => "Author",
            SortBy::Year => "Year (newest)",
            SortBy::Key => "Citation key",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaperTab {
    #[default]
    Overview,
    Reader,
}

#[derive(Default)]
pub struct LibraryUi {
    pub query: String,
    pub status: Option<ReadStatus>,
    pub tag: Option<String>,
    pub cite_filter: CiteFilter,
    pub sort: SortBy,
    pub selected: Option<u64>,
    pub tab: PaperTab,
    pub confirm_delete: Option<u64>,
    pub new_tag: String,
    pub hide_reader_notes: bool,
    reader_loaded: Option<(u64, String)>,
    pub swipe: RowSwipe,
}

/// How far a paper slides left to show its Delete button.
pub const SWIPE_REVEAL: f32 = 84.0;

/// Swiping left on a paper with two fingers on a trackpad shows its Delete
/// button, as in Mail; swiping right, scrolling the list, Esc or a click
/// elsewhere hides it again. The row follows the fingers and, when they
/// lift, settles open (past 40% of the button) or closed.
#[derive(Default)]
pub struct RowSwipe {
    /// The paper whose Delete button shows.
    pub open: Option<u64>,
    gesture: Option<Gesture>,
    /// A sideways swipe just ended: its momentum mustn't scroll the list,
    /// until the momentum ends, something else scrolls, or this time.
    swallow_momentum_until: Option<f64>,
    now: f64,
    /// Where each paper was drawn last frame, to find the one under the fingers.
    rows: Vec<(u64, egui::Rect)>,
}

struct Gesture {
    row: Option<u64>,
    moved: egui::Vec2,
    /// Decided after a few points: sideways swipes slide the row, the rest
    /// scroll the list.
    sideways: Option<bool>,
    from_open: bool,
    /// Started with a Start phase, so it ends with an End; without phases
    /// (some touchpads) it ends when the events stop.
    phased: bool,
    last: f64,
}

/// One scroll event, as the swipe needs it.
#[derive(Clone, Copy)]
pub struct Wheel {
    /// In points, whatever the unit was.
    pub delta: egui::Vec2,
    pub phase: egui::TouchPhase,
    pub source: egui::MouseWheelSource,
    pub unit: egui::MouseWheelUnit,
    /// Whole lines only, as a mouse wheel's notches give.
    pub notched: bool,
}

impl Wheel {
    /// From egui's event, with lines turned into points at `line_points` each.
    pub fn new(delta: egui::Vec2, unit: egui::MouseWheelUnit, phase: egui::TouchPhase, source: egui::MouseWheelSource, line_points: f32) -> Self {
        let lines = unit == egui::MouseWheelUnit::Line;
        let notched = lines && delta.x.fract() == 0.0 && delta.y.fract() == 0.0;
        Wheel { delta: if lines { delta * line_points } else { delta }, phase, source, unit, notched }
    }
}

impl RowSwipe {
    fn drag(g: &Gesture) -> f32 {
        let base = if g.from_open { -SWIPE_REVEAL } else { 0.0 };
        (base + g.moved.x).clamp(-SWIPE_REVEAL - 40.0, 0.0)
    }

    /// How far `row` is slid left while the fingers are on it.
    pub fn dragging(&self, row: u64) -> Option<f32> {
        let g = self.gesture.as_ref()?;
        (g.row == Some(row) && g.sideways == Some(true)).then(|| Self::drag(g))
    }

    /// Whether the list mustn't scroll this frame.
    pub fn holds_scroll(&self) -> bool {
        self.swallow_momentum_until.is_some_and(|t| self.now < t) || self.gesture.as_ref().is_some_and(|g| g.sideways == Some(true))
    }

    /// This frame's scroll events, with the pointer where it is.
    pub fn input(&mut self, events: &[Wheel], pointer: Option<egui::Pos2>, now: f64) {
        use egui::{MouseWheelSource as Source, TouchPhase as Phase};
        self.now = now;
        for e in events {
            match e.source {
                Source::Momentum => {
                    if e.phase == Phase::End {
                        self.swallow_momentum_until = None;
                    }
                    continue;
                }
                Source::Wheel => {
                    self.swallow_momentum_until = None;
                    continue;
                }
                Source::Trackpad => {}
                // Windows (and X11) give a touchpad's scrolling in fractions
                // of a line, without phases, and a mouse wheel's in whole
                // lines: those, outside a touchpad swipe, are a wheel.
                Source::Unknown if e.unit == egui::MouseWheelUnit::Page => continue,
                Source::Unknown if e.notched && !self.gesture.as_ref().is_some_and(|g| !g.phased) => continue,
                Source::Unknown => {}
            }
            if e.phase == Phase::Start || self.gesture.is_none() {
                self.end();
                let row = pointer.and_then(|p| self.rows.iter().find(|(_, r)| r.contains(p)).map(|(id, _)| *id));
                self.swallow_momentum_until = None;
                self.gesture = Some(Gesture { row, moved: egui::Vec2::ZERO, sideways: None, from_open: row.is_some() && row == self.open, phased: e.phase == Phase::Start, last: now });
            }
            let Some(g) = self.gesture.as_mut() else { continue };
            g.last = now;
            g.moved += e.delta;
            if g.sideways.is_none() && g.moved.length() > 6.0 {
                let sideways = g.row.is_some() && g.moved.x.abs() > g.moved.y.abs() * 1.5;
                g.sideways = Some(sideways);
                // Scrolling the list, or swiping another paper, closes the open one.
                if !sideways || self.open != g.row {
                    self.open = None;
                }
            }
            if matches!(e.phase, Phase::End | Phase::Cancel) {
                self.end();
            }
        }
        if self.gesture.as_ref().is_some_and(|g| !g.phased && now - g.last > 0.15) {
            self.end();
        }
    }

    /// A swipe without phases is still under way (to check again soon).
    pub fn waiting(&self) -> bool {
        self.gesture.as_ref().is_some_and(|g| !g.phased)
    }

    fn end(&mut self) {
        if let Some(g) = self.gesture.take()
            && g.sideways == Some(true)
        {
            self.open = if Self::drag(&g) < -SWIPE_REVEAL * 0.4 { g.row } else { None };
            self.swallow_momentum_until = g.phased.then_some(self.now + 1.5);
        }
    }
}

/// Filter and sort papers; returns ids in display order.
pub fn filter_papers(lib: &Library, ui: &LibraryUi, cite_count: &dyn Fn(&str) -> usize) -> Vec<u64> {
    let mut v: Vec<&Paper> = lib
        .papers
        .iter()
        .filter(|p| p.matches(&ui.query))
        .filter(|p| ui.status.is_none_or(|s| p.status == s))
        .filter(|p| ui.tag.as_ref().is_none_or(|t| p.tags.iter().any(|x| x == t)))
        .filter(|p| match ui.cite_filter {
            CiteFilter::All => true,
            CiteFilter::Cited => cite_count(&p.entry.key) > 0,
            CiteFilter::Uncited => cite_count(&p.entry.key) == 0,
            CiteFilter::NotInBib => p.floating,
        })
        .collect();
    let lower = |s: String| s.to_lowercase();
    match ui.sort {
        SortBy::RecentlyAdded => v.sort_by(|a, b| b.added.cmp(&a.added).then(b.id.cmp(&a.id))),
        SortBy::RecentlyOpened => v.sort_by(|a, b| b.last_opened.cmp(&a.last_opened).then(b.id.cmp(&a.id))),
        SortBy::Title => v.sort_by_cached_key(|p| lower(p.entry.display_title())),
        SortBy::Author => v.sort_by_cached_key(|p| lower(p.entry.display_authors())),
        SortBy::Year => v.sort_by(|a, b| b.entry.get("year").cmp(a.entry.get("year"))),
        SortBy::Key => v.sort_by_cached_key(|p| lower(p.entry.key.clone())),
    }
    v.into_iter().map(|p| p.id).collect()
}

fn status_color(s: ReadStatus) -> Color32 {
    match s {
        ReadStatus::ToRead => Color32::from_rgb(150, 150, 150),
        ReadStatus::Reading => Color32::from_rgb(240, 180, 40),
        ReadStatus::Read => Color32::from_rgb(80, 190, 100),
    }
}

fn date_or_never(t: Option<u64>) -> String {
    t.map(library::format_date).unwrap_or_else(|| "never".into())
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

impl WsState {
    fn cite_count(&self, key: &str) -> usize {
        if self.scan.nocite_all {
            return self.scan.citations.get(key).map_or(1, |v| v.len().max(1));
        }
        self.scan.citations.get(key).map_or(0, |v| v.len())
    }

    fn missing_keys(&self) -> Vec<String> {
        self.scan.citations.keys().filter(|k| !self.library.key_exists(k)).cloned().collect()
    }

    /// Add all `keys` to the library, from the project's BibTeX where it can.
    fn add_missing_keys(&mut self, keys: &[String]) {
        let mut sources: Vec<String> = Vec::new();
        // The backup of a hand-written bibliography the library replaced.
        let mut backup = self.ws.bib_path().into_os_string();
        backup.push(".bak");
        sources.extend(std::fs::read_to_string(backup).ok());
        fn bib_files(nodes: &[crate::workspace::FileNode], out: &mut Vec<String>) {
            for n in nodes {
                if n.is_dir {
                    bib_files(&n.children, out);
                } else if n.rel.to_ascii_lowercase().ends_with(".bib") {
                    out.push(n.rel.clone());
                }
            }
        }
        let mut files = Vec::new();
        bib_files(&self.ws.file_tree(), &mut files);
        sources.extend(files.iter().filter_map(|rel| std::fs::read_to_string(self.ws.root.join(rel)).ok()));
        let (from_bib, empty) = self.library.add_keys(keys, &sources);
        if from_bib + empty == 0 {
            return;
        }
        self.mark_library_dirty();
        self.toasts.info(match (from_bib, empty) {
            (n, 0) => format!("Added {n} paper(s) from the project's .bib files"),
            (0, m) => format!("Added {m} paper(s) with only their key: fill them in with Edit BibTeX"),
            (n, m) => format!("Added {} paper(s): {n} from the project's .bib files, {m} with only their key to fill in", n + m),
        });
    }

    pub fn library_view(&mut self, ui: &mut egui::Ui) {
        let share = crate::theme::Share::left("paper-list", 0.25);
        share.show(share.panel().min_size(240.0), ui, |ui| {
            self.paper_list(ui);
        });
        let central = egui::CentralPanel::default().show(ui, |ui| {
            let Some(id) = self.lib_ui.selected.filter(|id| self.library.get(*id).is_some()) else {
                ui.centered_and_justified(|ui| {
                    ui.weak(crate::keymap::fill(ui.ctx(), "Select a paper, or add one with “Add paper” ({key:add-paper}).\nDrop PDFs onto the window to add them just for reading (not in the .bib), or a .bib file to import it."));
                });
                return;
            };
            self.paper_header(ui, id);
            ui.separator();
            match self.lib_ui.tab {
                PaperTab::Overview => self.paper_overview(ui, id),
                PaperTab::Reader => self.paper_reader(ui, id),
            }
        });
        self.anchor(crate::tour::Anchor::PaperDetails, central.response.rect);
        self.delete_dialog(ui.ctx());
    }

    fn delete_dialog(&mut self, ctx: &egui::Context) {
        let Some(id) = self.lib_ui.confirm_delete else { return };
        let Some(p) = self.library.get(id) else {
            self.lib_ui.confirm_delete = None;
            return;
        };
        let title = p.entry.display_title();
        let notes = !p.notes.trim().is_empty() || !p.annotations.is_empty();
        egui::Modal::new(egui::Id::unique("delete-paper")).show(ctx, |ui| {
            ui.label(format!("Delete “{title}” from the library?"));
            if notes {
                ui.colored_label(ui.visuals().warn_fg_color, "Its notes and annotations will be lost.");
            }
            ui.weak("The PDF file stays in the papers folder.");
            ui.horizontal(|ui| {
                if ui.button("Delete").clicked() {
                    self.library.remove(id);
                    if self.lib_ui.selected == Some(id) {
                        self.lib_ui.selected = None;
                    }
                    if self.lib_ui.reader_loaded.as_ref().is_some_and(|(r, _)| *r == id) {
                        self.reader.close();
                        self.lib_ui.reader_loaded = None;
                    }
                    self.lib_ui.confirm_delete = None;
                    self.mark_library_dirty();
                }
                if ui.button("Cancel").clicked() {
                    self.lib_ui.confirm_delete = None;
                }
            });
        });
    }
}

#[cfg(test)]
mod tests;
