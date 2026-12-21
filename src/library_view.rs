//! The "Library" view: list of papers with search and filters, a per-paper
//! overview (metadata, reading stats, notes, ideas, annotations, where it is
//! cited) and a PDF reader with annotation tools and side notes.

use crate::app::{View, WsState};
use crate::bibform::BibForm;
use crate::library::{self, Library, Paper, ReadStatus};
use egui::{Color32, RichText};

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
        egui::Panel::left("paper-list").resizable(true).default_size(360.0).min_size(240.0).show(ui, |ui| {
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

    fn paper_list(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let add = crate::icons::accent_button(ui, crate::icons::Icon::Plus, "Add paper").on_hover_text(crate::keymap::label(ui.ctx(), crate::keymap::Command::AddPaper));
            self.anchor(crate::tour::Anchor::AddPaper, add.rect);
            if add.clicked() {
                self.form = Some(BibForm::new_paper());
            }
            if ui
                .button("Add PDFs…")
                .on_hover_text("Add PDFs to read, without making them references: they stay out of the .bib until you add them there or cite them. You can also drop PDFs onto the window.")
                .clicked()
                && let Some(files) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).pick_files()
            {
                self.add_pdfs(&files);
            }
            if ui.button("Import .bib…").clicked()
                && let Some(p) = rfd::FileDialog::new().add_filter("BibTeX", &["bib"]).pick_file() {
                    self.import_bib_file(&p);
                }
        });
        ui.add(egui::TextEdit::singleline(&mut self.lib_ui.query).hint_text("🔍 Search title, author, notes, tags…").desired_width(f32::INFINITY));
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("status-filter")
                .selected_text(self.lib_ui.status.map(|s| s.label()).unwrap_or("Any status"))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.lib_ui.status, None, "Any status");
                    for s in ReadStatus::ALL {
                        ui.selectable_value(&mut self.lib_ui.status, Some(s), s.label());
                    }
                });
            let tags = self.library.all_tags();
            egui::ComboBox::from_id_salt("tag-filter")
                .selected_text(self.lib_ui.tag.clone().map(|t| format!("#{t}")).unwrap_or_else(|| "Any tag".into()))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.lib_ui.tag, None, "Any tag");
                    for t in tags {
                        ui.selectable_value(&mut self.lib_ui.tag, Some(t.clone()), format!("#{t}"));
                    }
                });
            egui::ComboBox::from_id_salt("cite-filter").selected_text(self.lib_ui.cite_filter.label()).show_ui(ui, |ui| {
                for f in CiteFilter::ALL {
                    ui.selectable_value(&mut self.lib_ui.cite_filter, f, f.label());
                }
            });
            egui::ComboBox::from_id_salt("sort")
                .selected_text(format!("↕ {}", self.lib_ui.sort.label()))
                .show_ui(ui, |ui| {
                    for s in SortBy::ALL {
                        ui.selectable_value(&mut self.lib_ui.sort, s, s.label());
                    }
                });
        });

        let missing = self.missing_keys();
        if !missing.is_empty() {
            let mut add = None;
            let mut add_all = false;
            egui::CollapsingHeader::new(RichText::new(format!("⚠ {} cited key(s) not in the library", missing.len())).color(ui.visuals().warn_fg_color))
                .default_open(false)
                .show(ui, |ui| {
                    if ui
                        .button(format!("➕ Add all ({})", missing.len()))
                        .on_hover_text("Add every key, with its entry from the project's .bib files when one has it. Keys found nowhere get an empty entry to fill in.")
                        .clicked()
                    {
                        add_all = true;
                    }
                    for k in &missing {
                        ui.horizontal(|ui| {
                            ui.monospace(k);
                            if let Some(u) = self.scan.citations.get(k).and_then(|v| v.first()) {
                                ui.weak(format!("{}:{}", self.ws.rel(&u.file), u.line));
                            }
                            if ui.small_button("➕ add").clicked() {
                                add = Some(k.clone());
                            }
                        });
                    }
                });
            if let Some(k) = add {
                self.form = Some(BibForm::with_key(&k));
            }
            if add_all {
                self.add_missing_keys(&missing);
            }
        }
        ui.separator();

        let ids = filter_papers(&self.library, &self.lib_ui, &|k| self.cite_count(k));
        ui.weak(format!("{} of {} papers", ids.len(), self.library.papers.len()));
        // Size rows from the actual text so the three lines always fit inside
        // their box, whatever the theme's fonts and spacing are.
        let (pad, line_gap, row_gap) = (egui::vec2(6.0, 4.0), 2.0, 4.0);
        let body_h = ui.text_style_height(&egui::TextStyle::Body);
        let small_h = ui.text_style_height(&egui::TextStyle::Small);
        let row_h = (pad.y * 2.0 + body_h + small_h * 2.0 + line_gap * 2.0 + row_gap).ceil();
        let mut select = None;
        // Until the first scan, nothing is known to be cited.
        let scanned = !self.scan.files.is_empty();

        // Swipe left on a paper (two fingers on a trackpad) for its Delete button.
        let line_points = ui.ctx().options(|o| o.input_options.line_scroll_speed);
        let (wheel, pointer, now, pressed_at) = ui.input(|i| {
            let wheel: Vec<Wheel> = i
                .events
                .iter()
                .filter_map(|e| match *e {
                    egui::Event::MouseWheel { unit, delta, phase, source, .. } => Some(Wheel::new(delta, unit, phase, source, line_points)),
                    _ => None,
                })
                .collect();
            (wheel, i.pointer.latest_pos(), i.time, i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten())
        });
        let swipe = &mut self.lib_ui.swipe;
        swipe.input(&wheel, pointer, now);
        if swipe.holds_scroll() {
            ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
        }
        if swipe.waiting() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(160));
        }
        // Esc or a click anywhere else hides the Delete button.
        if let Some(open) = swipe.open {
            let open_rect = swipe.rows.iter().find(|(id, _)| *id == open).map(|(_, r)| *r);
            let elsewhere = pressed_at.is_some_and(|p| !open_rect.is_some_and(|r| r.contains(p)));
            if elsewhere || ui.input(|i| i.key_pressed(egui::Key::Escape)) || !ids.contains(&open) {
                swipe.open = None;
            }
        }
        let open = swipe.open;
        let dragging: Option<(u64, f32)> = ids.iter().find_map(|id| swipe.dragging(*id).map(|d| (*id, d)));
        let mut rows = Vec::new();
        let mut delete = None;
        let mut close = false;
        let anim_time = ui.style().animation_time;

        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, row_h, ids.len(), |ui, range| {
            for id in &ids[range] {
                let Some(p) = self.library.get(*id) else { continue };
                let selected = self.lib_ui.selected == Some(*id);
                let cites = self.cite_count(&p.entry.key);
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), row_h - row_gap), egui::Sense::click());
                let clip = rect.intersect(ui.clip_rect());
                rows.push((*id, clip));
                // Follows the fingers while swiping, then settles.
                let anim = egui::Id::unique(("paper-swipe", *id));
                let offset = match dragging {
                    Some((d_id, d)) if d_id == *id => ui.ctx().animate_value_with_time(anim, d, 0.0),
                    _ => ui.ctx().animate_value_with_time(anim, if open == Some(*id) { -SWIPE_REVEAL } else { 0.0 }, anim_time),
                };
                if offset < -0.5 {
                    let button = egui::Rect::from_min_max(egui::pos2(rect.right() + offset, rect.top()), rect.max);
                    let r = ui.interact(button, egui::Id::unique(("paper-swipe-delete", *id)), egui::Sense::click());
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Delete paper"));
                    let painter = ui.painter().with_clip_rect(clip);
                    // A deep red in both themes, for white text (Mail's).
                    let red = Color32::from_rgb(214, 48, 49);
                    painter.rect_filled(button, 4.0, if r.hovered() { Color32::from_rgb(190, 36, 38) } else { red });
                    if button.width() > 40.0 {
                        painter.text(button.center(), egui::Align2::CENTER_CENTER, "Delete", egui::TextStyle::Button.resolve(ui.style()), Color32::WHITE);
                    }
                    if r.clicked() {
                        delete = Some(*id);
                    }
                }
                let rect = rect.translate(egui::vec2(offset, 0.0));
                let painter = ui.painter().with_clip_rect(clip);
                if selected {
                    painter.rect_filled(rect, 4.0, ui.visuals().selection.bg_fill);
                } else if resp.hovered() {
                    painter.rect_filled(rect, 4.0, ui.visuals().widgets.hovered.weak_bg_fill);
                }
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(pad)));
                // Lines are plain labels: drop the theme's tall widget height so
                // each line is only as tall as its text, and never paint outside the box.
                child.spacing_mut().interact_size.y = 0.0;
                child.spacing_mut().item_spacing.y = line_gap;
                child.set_clip_rect(clip);
                child.horizontal(|ui| {
                    ui.colored_label(status_color(p.status), "⚫").on_hover_text(p.status.label());
                    let title: String = p.entry.display_title().chars().take(70).collect();
                    ui.add(egui::Label::new(RichText::new(title).strong()).truncate());
                });
                child.horizontal(|ui| {
                    let mut meta = format!("{} {}", p.entry.display_authors(), p.entry.get("year"));
                    let venue = p.entry.display_venue();
                    if !venue.is_empty() {
                        meta.push_str(&format!(" · {venue}"));
                    }
                    ui.add(egui::Label::new(RichText::new(meta).weak().small()).truncate());
                });
                child.horizontal(|ui| {
                    ui.label(RichText::new(&p.entry.key).monospace().small());
                    if p.pdf.is_some() {
                        ui.small("📄");
                    }
                    if !p.annotations.is_empty() {
                        ui.small(format!("🖊{}", p.annotations.len()));
                    }
                    if !p.notes.trim().is_empty() {
                        ui.small("📝");
                    }
                    if p.floating {
                        ui.small(RichText::new("not in .bib").italics().weak()).on_hover_text("Only in the library, for reading. Add it to the .bib, or cite it, to use it as a reference.");
                    } else if cites > 0 {
                        ui.small(RichText::new(format!("cited ×{cites}")).color(Color32::from_rgb(90, 170, 240)));
                    } else if scanned {
                        ui.small(RichText::new("unused").color(ui.visuals().warn_fg_color))
                            .on_hover_text("In the library but not cited anywhere in the project yet");
                    }
                });
                // A click on a paper showing its Delete button only hides it.
                if resp.clicked() {
                    if open == Some(*id) {
                        close = true;
                    } else {
                        select = Some(*id);
                    }
                }
                resp.context_menu(|ui| {
                    if ui.button("Delete…").clicked() {
                        delete = Some(*id);
                        ui.close();
                    }
                });
            }
        });
        let swipe = &mut self.lib_ui.swipe;
        swipe.rows = rows;
        if close {
            swipe.open = None;
        }
        if let Some(id) = delete {
            swipe.open = None;
            self.lib_ui.confirm_delete = Some(id);
        }
        if let Some(id) = select {
            self.lib_ui.selected = Some(id);
        }
    }

    fn paper_header(&mut self, ui: &mut egui::Ui, id: u64) {
        let Some(p) = self.library.get(id) else { return };
        let key = p.entry.key.clone();
        let has_pdf = p.pdf.is_some();
        let floating = p.floating;
        // Until the first scan, nothing is known to be cited.
        let uncited = !self.scan.files.is_empty() && self.cite_count(&key) == 0;
        ui.heading(p.entry.display_title());
        ui.label(crate::bibtex::latex_to_plain(&p.entry.get("author").replace(" and ", "; ")));
        let mut edit = false;
        let mut insert = false;
        let mut to_bib = false;
        let mut out_of_bib = false;
        if floating {
            ui.horizontal(|ui| {
                ui.weak("Only in the library, for reading: not in the .bib.");
                if crate::icons::accent_button(ui, crate::icons::Icon::Plus, "Add to .bib")
                    .on_hover_text("Fill in its details and make it a reference you can cite. Citing it in the project adds it too.")
                    .clicked()
                {
                    to_bib = true;
                }
            });
        }
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.lib_ui.tab, PaperTab::Overview, "ℹ Overview");
            if ui.add_enabled(has_pdf, egui::Button::selectable(self.lib_ui.tab == PaperTab::Reader, "📖 Read PDF")).on_disabled_hover_text("Attach a PDF first").clicked() {
                self.lib_ui.tab = PaperTab::Reader;
            }
            ui.separator();
            ui.monospace(&key);
            if ui.small_button("🗐 \\cite").on_hover_text("Copy \\cite{key}").clicked() {
                ui.ctx().copy_text(format!("\\cite{{{key}}}"));
                self.toasts.info("Copied to clipboard");
            }
            if ui.small_button("✏ Insert").on_hover_text("Insert \\cite{key} at the editor cursor").clicked() {
                insert = true;
            }
            if ui.small_button("✏ Edit BibTeX").clicked() {
                edit = true;
            }
            if !floating
                && ui
                    .add_enabled(uncited, egui::Button::new("Out of .bib").small())
                    .on_hover_text("Keep it in the library, for reading, but leave it out of the .bib")
                    .on_disabled_hover_text("It's cited in the project, so it stays in the .bib")
                    .clicked()
            {
                out_of_bib = true;
            }
            if ui.small_button("🗑").on_hover_text("Delete paper").clicked() {
                self.lib_ui.confirm_delete = Some(id);
            }
        });
        if edit
            && let Some(p) = self.library.get(id) {
                self.form = Some(BibForm::edit(p));
            }
        if to_bib && let Some(p) = self.library.get(id) {
            self.form = Some(BibForm::to_bib(p));
        }
        if out_of_bib && let Some(p) = self.library.get_mut(id) {
            p.floating = true;
            p.touch();
            self.mark_library_dirty();
            self.toasts.info(format!("{key} is out of the .bib, still in the library"));
        }
        if insert {
            self.editor.insert_at_cursor(&format!("\\cite{{{key}}}"));
            self.view = View::Write;
        }
    }

    fn paper_overview(&mut self, ui: &mut egui::Ui, id: u64) {
        let mut changed = false;
        let mut goto: Option<(std::path::PathBuf, usize)> = None;
        let mut open_annotation: Option<(usize, u64, f32)> = None;
        let mut attach = false;
        let mut detach = false;
        let mut open_reader = false;
        let mut start_ai = false;
        let ai_busy_with = self.ai_overview_job.as_ref().map(|(i, _)| *i);
        let ai_model = self.ai.key().map(|_| self.ai.model().to_string());
        let palette = crate::theme::current(ui);
        let root = self.ws.root.clone();
        let uses = self.library.get(id).and_then(|p| self.scan.citations.get(&p.entry.key)).cloned().unwrap_or_default();
        let rel = |p: &std::path::Path| crate::fsutil::relative_to(p, &root).unwrap_or_else(|| p.display().to_string());
        let Some(p) = self.library.get_mut(id) else { return };

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.columns(2, |cols| {
                // ----- left column: metadata & reading info -----
                let ui = &mut cols[0];
                ui.strong("Details");
                egui::Grid::new("paper-meta").num_columns(2).spacing([12.0, 4.0]).striped(true).show(ui, |ui| {
                    let row = |ui: &mut egui::Ui, k: &str, v: String| {
                        if !v.is_empty() {
                            ui.weak(k);
                            ui.add(egui::Label::new(v).wrap());
                            ui.end_row();
                        }
                    };
                    let spec = crate::bibtex::entry_spec(&p.entry.entry_type).map(|s| s.label.to_string()).unwrap_or_else(|| p.entry.entry_type.clone());
                    row(ui, "Type", spec);
                    row(ui, "Year", p.entry.get("year").to_string());
                    row(ui, "Venue", p.entry.display_venue());
                    for f in ["volume", "number", "pages", "publisher", "doi"] {
                        row(ui, f, p.entry.get(f).to_string());
                    }
                    let url = p.entry.get("url").to_string();
                    if !url.is_empty() {
                        ui.weak("url");
                        ui.hyperlink(url);
                        ui.end_row();
                    }
                    row(ui, "Added", library::format_date(p.added));
                    row(ui, "Last opened", date_or_never(p.last_opened));
                    row(ui, "Times opened", p.open_count.to_string());
                    if p.modified > 0 {
                        row(ui, "Last edited", library::format_date(p.modified));
                    }
                    if let Some(n) = p.page_count {
                        row(ui, "Pages", n.to_string());
                    }
                    row(ui, "Annotations", format!("{} ({} notes)", p.annotations.len(), p.annotations.iter().filter(|a| !a.text.is_empty()).count()));
                });
                if let Some(progress) = p.progress() {
                    ui.add(egui::ProgressBar::new(progress).text(format!("Read up to page {} of {}", p.last_page + 1, p.page_count.unwrap_or(0))));
                }
                ui.add_space(8.0);

                ui.horizontal(|ui| {
                    ui.weak("Status");
                    for s in ReadStatus::ALL {
                        if ui.selectable_label(p.status == s, RichText::new(s.label()).color(status_color(s))).clicked() {
                            p.status = s;
                            changed = true;
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.weak("Rating");
                    for star in 1..=5u8 {
                        let filled = p.rating >= star;
                        if ui.add(egui::Button::new(if filled { "★" } else { "☆" }).frame(false)).clicked() {
                            p.rating = if p.rating == star { 0 } else { star };
                            changed = true;
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.weak("Tags");
                    let mut remove = None;
                    for (i, t) in p.tags.iter().enumerate() {
                        if ui.small_button(format!("#{t} ✖")).on_hover_text("Remove tag").clicked() {
                            remove = Some(i);
                        }
                    }
                    if let Some(i) = remove {
                        p.tags.remove(i);
                        changed = true;
                    }
                    let r = ui.add(egui::TextEdit::singleline(&mut self.lib_ui.new_tag).hint_text("+ tag").desired_width(80.0));
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        let t = self.lib_ui.new_tag.trim().trim_start_matches('#').to_string();
                        if !t.is_empty() && !p.tags.contains(&t) {
                            p.tags.push(t);
                            changed = true;
                        }
                        self.lib_ui.new_tag.clear();
                    }
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.weak("PDF");
                    match &p.pdf {
                        Some(path) => {
                            ui.monospace(path);
                            if ui.small_button("📖 Read").clicked() {
                                open_reader = true;
                            }
                            if ui.small_button("↗").on_hover_text("Open in the system PDF viewer").clicked() {
                                let _ = crate::fsutil::open_external(&root.join(path));
                            }
                            if ui.small_button("Replace…").clicked() {
                                attach = true;
                            }
                            if ui.small_button("Detach").on_hover_text("Unlink the PDF (the file stays in papers/)").clicked() {
                                detach = true;
                            }
                        }
                        None => {
                            if ui.button("📎 Attach PDF…").clicked() {
                                attach = true;
                            }
                        }
                    }
                });
                ui.add_space(8.0);
                ui.strong(format!("Cited in the project ({})", uses.len()));
                if uses.is_empty() {
                    ui.weak("Not cited yet.");
                }
                for u in &uses {
                    if ui.link(format!("{}:{}", rel(&u.file), u.line)).clicked() {
                        goto = Some((u.file.clone(), u.line));
                    }
                }
                let abs = p.entry.get("abstract").to_string();
                if !abs.is_empty() {
                    ui.add_space(8.0);
                    egui::CollapsingHeader::new("Abstract").default_open(false).show(ui, |ui| {
                        ui.label(crate::bibtex::latex_to_plain(&abs));
                    });
                }

                // ----- right column: notes, ideas, annotations -----
                let ui = &mut cols[1];
                ui.horizontal(|ui| {
                    ui.strong("✨ AI overview");
                    let why_not = if p.ai_overview.is_some() {
                        Some("Already written for this paper: it's saved below, so the paper isn't sent twice.")
                    } else if p.pdf.is_none() {
                        Some("Attach a PDF first: the overview is written from the paper's text.")
                    } else if ai_model.is_none() {
                        Some("Add an OpenRouter API key in Settings > AI first.")
                    } else if ai_busy_with.is_some() {
                        Some("An overview is being written. One at a time, to spare the free requests.")
                    } else {
                        None
                    };
                    let button = egui::Button::new("Write with AI").small();
                    let r = ui.add_enabled(why_not.is_none(), button).on_disabled_hover_text(why_not.unwrap_or_default());
                    if r.on_hover_text(format!(
                        "Sends the PDF's text to {} through OpenRouter and saves a short overview here. Uses one request.",
                        ai_model.as_deref().unwrap_or_default()
                    ))
                    .clicked()
                    {
                        start_ai = true;
                    }
                });
                if ai_busy_with == Some(id) {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.weak("Reading the paper and writing an overview…");
                    });
                } else if let Some(ov) = &p.ai_overview {
                    egui::Frame::new().fill(palette.surface).stroke(egui::Stroke::new(1.0, palette.border)).corner_radius(6.0).inner_margin(8).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(egui::Label::new(&ov.text).selectable(true).wrap());
                    });
                    ui.label(RichText::new(format!("Written by {} on {}. AI can be wrong: check against the paper.", ov.model, library::format_date(ov.created))).small().color(palette.muted));
                } else if p.pdf.is_some() {
                    ui.weak("A five-line overview (gist, contribution, method, findings, limitations), written once and saved.");
                }
                ui.add_space(6.0);
                ui.strong("📝 Summary & notes");
                let r = ui.add(
                    egui::TextEdit::multiline(&mut p.notes)
                        .hint_text("Main contributions, methods, results, critique…")
                        .desired_rows(10)
                        .desired_width(f32::INFINITY),
                );
                changed |= r.changed();
                ui.add_space(6.0);
                ui.strong("💡 Ideas for the project");
                let r = ui.add(
                    egui::TextEdit::multiline(&mut p.ideas)
                        .hint_text("How does this relate to my work? Where could I cite it? Follow-ups…")
                        .desired_rows(6)
                        .desired_width(f32::INFINITY),
                );
                changed |= r.changed();
                ui.add_space(6.0);
                ui.strong(format!("🖊 Highlights & post-its ({})", p.annotations.len()));
                if p.annotations.is_empty() {
                    ui.weak("Open the PDF reader to highlight, draw or stick notes on pages.");
                }
                let mut delete = None;
                let order: Vec<u64> = p.annotations_in_reading_order().iter().map(|a| a.id).collect();
                for aid in order {
                    let Some(a) = p.annotation_mut(aid) else { continue };
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 18.0), egui::Sense::hover());
                        ui.painter().rect_filled(rect, 2.0, rgb(a.color));
                        if ui.link(format!("p. {}", a.page + 1)).on_hover_text("Show in the reader").clicked() {
                            open_annotation = Some((a.page, a.id, a.bounds()[1]));
                        }
                        ui.weak(a.kind_label());
                        // The button first, from the right; the comment in what is
                        // left, so the row is never wider than the panel.
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("🗑").clicked() {
                                delete = Some(aid);
                            }
                            let r = ui.add(egui::TextEdit::singleline(&mut a.text).hint_text("comment").desired_width(f32::INFINITY));
                            if r.changed() {
                                changed = true;
                            }
                        });
                    });
                }
                if let Some(aid) = delete {
                    p.remove_annotation(aid);
                    changed = true;
                }
            });
        });

        if changed {
            if let Some(p) = self.library.get_mut(id) {
                p.touch();
            }
            self.mark_library_dirty();
        }
        if detach {
            if let Some(p) = self.library.get_mut(id) {
                p.pdf = None;
            }
            self.mark_library_dirty();
        }
        if attach
            && let Some(src) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).pick_file() {
                let key = self.library.get(id).map(|p| p.entry.key.clone()).unwrap_or_default();
                match library::import_pdf(&self.ws.root, &self.ws.papers_dir(), &key, &src) {
                    Ok(rel) => {
                        if let Some(p) = self.library.get_mut(id) {
                            p.pdf = Some(rel);
                            p.page_count = None;
                            p.last_page = 0;
                        }
                        self.mark_library_dirty();
                    }
                    Err(e) => self.toasts.error(e),
                }
            }
        if start_ai {
            self.start_ai_overview(ui.ctx(), id);
        }
        if open_reader {
            self.lib_ui.tab = PaperTab::Reader;
        }
        if let Some((page, aid, y)) = open_annotation {
            self.lib_ui.tab = PaperTab::Reader;
            self.ensure_reader_loaded(id);
            self.reader.open_annotation(page, aid, y);
        }
        if let Some((f, l)) = goto {
            self.open_file(&f, Some(l));
        }
    }

    fn ensure_reader_loaded(&mut self, id: u64) {
        let Some(p) = self.library.get(id) else { return };
        let Some(pdf) = p.pdf.clone() else { return };
        if self.lib_ui.reader_loaded.as_ref() != Some(&(id, pdf.clone())) {
            let abs = self.ws.root.join(&pdf);
            self.reader.load(&abs);
            self.reader.scroll_to(p.last_page, 0.0, false);
            self.lib_ui.reader_loaded = Some((id, pdf));
        }
    }

    fn paper_reader(&mut self, ui: &mut egui::Ui, id: u64) {
        self.ensure_reader_loaded(id);
        let notes = egui::Panel::right("reader-notes").resizable(true).default_size(280.0).min_size(180.0);
        crate::theme::slide(notes, ui, !self.lib_ui.hide_reader_notes, |ui| {
            let mut changed = false;
            if let Some(p) = self.library.get_mut(id) {
                ui.horizontal(|ui| {
                    ui.strong("📝 Notes");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("⏵").on_hover_text("Hide notes").clicked() {
                            self.lib_ui.hide_reader_notes = true;
                        }
                    });
                });
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    changed |= ui.add(egui::TextEdit::multiline(&mut p.notes).hint_text("Summary & notes").desired_rows(14).desired_width(f32::INFINITY)).changed();
                    ui.strong("💡 Ideas");
                    changed |= ui.add(egui::TextEdit::multiline(&mut p.ideas).hint_text("Ideas for the project").desired_rows(8).desired_width(f32::INFINITY)).changed();
                });
            }
            if changed {
                if let Some(p) = self.library.get_mut(id) {
                    p.touch();
                }
                self.mark_library_dirty();
            }
        });
        egui::CentralPanel::default().show(ui, |ui| {
            if self.lib_ui.hide_reader_notes
                && ui.small_button("⏴ Show notes").clicked() {
                    self.lib_ui.hide_reader_notes = false;
                }
            let r = self.reader.show(ui, self.library.get_mut(id));
            let mut dirty = r.annotations_changed;
            if let Some(p) = self.library.get_mut(id) {
                if let Some(n) = r.loaded_pages {
                    p.record_open(n);
                    dirty = true;
                }
                if p.page_count.is_some() && p.last_page != self.reader.current_page && self.reader.page_count() > 0 {
                    p.last_page = self.reader.current_page;
                    dirty = true;
                }
            }
            if dirty {
                self.mark_library_dirty();
            }
        });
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
mod tests {
    use super::*;
    use crate::bibtex::BibEntry;

    mod swipe {
        use super::super::{RowSwipe, SWIPE_REVEAL, Wheel};
        use egui::{MouseWheelSource as Source, MouseWheelUnit as Unit, TouchPhase as Phase, pos2, vec2};

        /// Two papers, 1 and 2, one above the other.
        fn list() -> RowSwipe {
            RowSwipe {
                rows: vec![(1, egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 60.0))), (2, egui::Rect::from_min_size(pos2(0.0, 60.0), vec2(300.0, 60.0)))],
                ..Default::default()
            }
        }

        fn ev(phase: Phase, dx: f32, dy: f32, source: Source) -> Wheel {
            Wheel::new(vec2(dx, dy), Unit::Point, phase, source, 40.0)
        }

        /// Fingers on paper `row` move by `dx` in three steps, then lift.
        fn swipe(s: &mut RowSwipe, row: u64, dx: f32, t: f64) {
            let at = Some(pos2(150.0, row as f32 * 60.0 - 30.0));
            s.input(&[ev(Phase::Start, 0.0, 0.0, Source::Trackpad)], at, t);
            for i in 0..3 {
                s.input(&[ev(Phase::Move, dx / 3.0, 0.0, Source::Trackpad)], at, t + 0.01 * (i + 1) as f64);
                if dx.abs() > 18.0 {
                    assert!(s.dragging(row).is_some() || i == 0, "follows the fingers");
                }
            }
            s.input(&[ev(Phase::End, 0.0, 0.0, Source::Trackpad)], at, t + 0.05);
        }

        #[test]
        fn a_swipe_left_shows_delete_and_right_hides_it() {
            let mut s = list();
            let at = Some(pos2(150.0, 30.0));
            s.input(&[ev(Phase::Start, 0.0, 0.0, Source::Trackpad)], at, 0.0);
            s.input(&[ev(Phase::Move, -50.0, 2.0, Source::Trackpad)], at, 0.01);
            assert_eq!(s.dragging(1), Some(-50.0));
            assert_eq!(s.dragging(2), None);
            assert!(s.holds_scroll(), "the list doesn't scroll meanwhile");
            s.input(&[ev(Phase::Move, -500.0, 0.0, Source::Trackpad)], at, 0.02);
            assert_eq!(s.dragging(1), Some(-SWIPE_REVEAL - 40.0), "only so far");
            s.input(&[ev(Phase::End, 0.0, 0.0, Source::Trackpad)], at, 0.03);
            assert_eq!(s.open, Some(1));
            assert_eq!(s.dragging(1), None);
            // Its momentum doesn't scroll the list, until it ends.
            s.input(&[ev(Phase::Start, -20.0, 0.0, Source::Momentum)], at, 0.04);
            assert!(s.holds_scroll());
            assert_eq!(s.open, Some(1), "momentum doesn't move the row");
            s.input(&[ev(Phase::End, 0.0, 0.0, Source::Momentum)], at, 0.2);
            assert!(!s.holds_scroll());

            swipe(&mut s, 1, 60.0, 1.0);
            assert_eq!(s.open, None, "swiped back");
        }

        #[test]
        fn a_short_swipe_settles_closed() {
            let mut s = list();
            swipe(&mut s, 1, -30.0, 0.0);
            assert_eq!(s.open, None, "less than 40% of the button");
            swipe(&mut s, 1, -40.0, 1.0);
            assert_eq!(s.open, Some(1));
            // A small swipe left on the open paper keeps it open.
            swipe(&mut s, 1, -10.0, 2.0);
            assert_eq!(s.open, Some(1));
        }

        #[test]
        fn scrolling_the_list_isnt_a_swipe_and_hides_delete() {
            let mut s = list();
            swipe(&mut s, 1, -90.0, 0.0);
            assert_eq!(s.open, Some(1));
            let at = Some(pos2(150.0, 90.0));
            s.input(&[ev(Phase::Start, 0.0, 0.0, Source::Trackpad)], at, 1.0);
            s.input(&[ev(Phase::Move, 3.0, -40.0, Source::Trackpad)], at, 1.01);
            assert_eq!(s.dragging(2), None);
            assert!(!s.holds_scroll(), "the list scrolls");
            assert_eq!(s.open, None);
            s.input(&[ev(Phase::End, 0.0, 0.0, Source::Trackpad)], at, 1.02);
            assert!(!s.holds_scroll(), "and its momentum too");
            // Swiping another paper hides the first one's button.
            swipe(&mut s, 1, -90.0, 2.0);
            swipe(&mut s, 2, -90.0, 3.0);
            assert_eq!(s.open, Some(2));
            // Not over a paper: nothing to swipe.
            let below = Some(pos2(150.0, 500.0));
            s.input(&[ev(Phase::Start, 0.0, 0.0, Source::Trackpad), ev(Phase::Move, -90.0, 0.0, Source::Trackpad)], below, 4.0);
            assert!(!s.holds_scroll());
        }

        #[test]
        fn wheels_dont_swipe_and_touchpads_without_phases_do() {
            let mut s = list();
            let at = Some(pos2(150.0, 30.0));
            for t in 0..3 {
                s.input(&[Wheel::new(vec2(-1.0, 0.0), Unit::Line, Phase::Move, Source::Wheel, 40.0)], at, t as f64 * 0.01);
            }
            assert_eq!(s.dragging(1), None);
            assert_eq!(s.open, None);
            // No phases (some touchpads): it ends when the events stop.
            for t in 0..3 {
                s.input(&[ev(Phase::Move, -30.0, 0.0, Source::Unknown)], at, 1.0 + t as f64 * 0.01);
            }
            assert_eq!(s.dragging(1), Some(-90.0));
            assert!(s.waiting());
            s.input(&[], at, 1.1);
            assert!(s.dragging(1).is_some(), "still under way");
            s.input(&[], at, 1.3);
            assert_eq!(s.open, Some(1));
            assert!(!s.holds_scroll(), "no momentum to hold back");
            // A sticky hold never outlives a slow release: it times out.
            swipe(&mut s, 2, -90.0, 2.0);
            assert!(s.holds_scroll());
            s.input(&[], at, 4.0);
            assert!(!s.holds_scroll());
        }

        /// Windows and X11: no source, no phases, and lines, not points.
        #[test]
        fn touchpads_in_lines_swipe_and_notched_wheels_dont() {
            let mut s = list();
            let at = Some(pos2(150.0, 30.0));
            let line = |dx: f32, dy: f32| Wheel::new(vec2(dx, dy), Unit::Line, Phase::Move, Source::Unknown, 40.0);
            // A mouse wheel, tilted or with Shift: whole lines.
            for t in 0..3 {
                s.input(&[line(-1.0, 0.0)], at, t as f64 * 0.01);
            }
            assert_eq!(s.dragging(1), None);
            assert!(!s.waiting());
            s.input(&[], at, 1.0);
            assert_eq!(s.open, None);
            // A touchpad: fractions of a line, and a whole one once under way.
            s.input(&[line(-0.25, 0.0)], at, 2.0);
            s.input(&[line(-1.0, 0.0)], at, 2.01);
            s.input(&[line(-0.75, 0.05)], at, 2.02);
            assert_eq!(s.dragging(1), Some(-80.0), "in points");
            assert!(s.holds_scroll());
            s.input(&[], at, 2.3);
            assert_eq!(s.open, Some(1));
        }
    }

    fn lib() -> Library {
        let mut lib = Library::default();
        for (key, title, year, author) in [
            ("b2019", "Beta paper", "2019", "Zed, A."),
            ("a2021", "Alpha paper", "2021", "Young, B."),
            ("c2020", "Gamma paper", "2020", "Adams, C."),
        ] {
            let mut e = BibEntry { key: key.into(), ..Default::default() };
            e.set("title", title);
            e.set("year", year);
            e.set("author", author);
            lib.add(e);
        }
        lib.papers[0].status = ReadStatus::Read;
        lib.papers[0].tags = vec!["ml".into()];
        lib.papers[1].last_opened = Some(100);
        lib.papers[2].last_opened = Some(200);
        lib
    }

    fn keys(lib: &Library, ids: &[u64]) -> Vec<String> {
        ids.iter().map(|id| lib.get(*id).unwrap().entry.key.clone()).collect()
    }

    #[test]
    fn sorting() {
        let lib = lib();
        let mut ui = LibraryUi::default();
        let none = |_: &str| 0;
        ui.sort = SortBy::Title;
        assert_eq!(keys(&lib, &filter_papers(&lib, &ui, &none)), vec!["a2021", "b2019", "c2020"]);
        ui.sort = SortBy::Year;
        assert_eq!(keys(&lib, &filter_papers(&lib, &ui, &none)), vec!["a2021", "c2020", "b2019"]);
        ui.sort = SortBy::Author;
        assert_eq!(keys(&lib, &filter_papers(&lib, &ui, &none)), vec!["c2020", "a2021", "b2019"]);
        ui.sort = SortBy::RecentlyOpened;
        assert_eq!(keys(&lib, &filter_papers(&lib, &ui, &none)), vec!["c2020", "a2021", "b2019"]);
        ui.sort = SortBy::RecentlyAdded;
        // same timestamp: newest id first
        assert_eq!(keys(&lib, &filter_papers(&lib, &ui, &none))[0], "c2020");
    }

    #[test]
    fn filtering() {
        let lib = lib();
        let mut ui = LibraryUi { status: Some(ReadStatus::Read), ..Default::default() };
        let none = |_: &str| 0;
        assert_eq!(keys(&lib, &filter_papers(&lib, &ui, &none)), vec!["b2019"]);
        ui.status = None;
        ui.tag = Some("ml".into());
        assert_eq!(keys(&lib, &filter_papers(&lib, &ui, &none)), vec!["b2019"]);
        ui.tag = None;
        ui.query = "gamma".into();
        assert_eq!(keys(&lib, &filter_papers(&lib, &ui, &none)), vec!["c2020"]);
        ui.query.clear();
        ui.cite_filter = CiteFilter::Cited;
        let cited = |k: &str| usize::from(k == "a2021");
        assert_eq!(keys(&lib, &filter_papers(&lib, &ui, &cited)), vec!["a2021"]);
        ui.cite_filter = CiteFilter::Uncited;
        assert_eq!(filter_papers(&lib, &ui, &cited).len(), 2);
    }
}
