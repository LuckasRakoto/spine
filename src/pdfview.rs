//! PDF viewer widget, rendering with the pure-Rust `hayro` rasterizer on a
//! background thread. Only visible pages are rendered and kept as textures,
//! so long documents stay light on memory. Optionally draws and edits paper
//! annotations (highlighter, pen, post-it notes, eraser).

use crate::icons::{self, Icon};
use crate::library::{self, AnnotationKind, Paper, ANNOTATION_COLORS, STICKY_SIZE};
use egui::{Color32, ColorImage, Pos2, Rect, Sense, Stroke, TextureHandle, TextureOptions, Vec2, vec2};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Instant;

mod comments;
mod copy;
mod entry;
mod find;
mod links;
mod quote;
mod select;
mod show;
mod todo;
mod worker;

pub(crate) use find::{fold, next_match, normalize, page_texts};
#[cfg(test)]
pub use comments::commented_pdf;
#[cfg(test)]
pub use find::tests::tiny_pdf;
#[cfg(test)]
pub use links::linked_pdf;

pub use comments::{Comment, comments_in, show_remark};
pub use quote::highlighted_text;
pub use todo::TodoDraft;
use worker::{Cmd, Msg, spawn_worker};

const PAGE_GAP: f32 = 12.0;
const MAX_TEXTURE_SIDE: f32 = 8192.0;
/// Textures further than this many pages from the visible range are freed.
const KEEP_MARGIN: usize = 2;

// ---------------------------------------------------------------------------
// Layout helpers (pure, unit tested)
// ---------------------------------------------------------------------------

/// Top offset of each page and total height, for pages stacked vertically.
pub fn page_tops(sizes: &[Vec2], zoom: f32) -> (Vec<f32>, f32) {
    let mut tops = Vec::with_capacity(sizes.len());
    let mut y = PAGE_GAP;
    for s in sizes {
        tops.push(y);
        y += s.y * zoom + PAGE_GAP;
    }
    (tops, y)
}

/// Pages intersecting the vertical range `[y0, y1]`.
pub fn visible_pages(tops: &[f32], sizes: &[Vec2], zoom: f32, y0: f32, y1: f32) -> Option<(usize, usize)> {
    let mut first = None;
    let mut last = None;
    for (i, (top, s)) in tops.iter().zip(sizes).enumerate() {
        let bottom = top + s.y * zoom;
        if bottom >= y0 && *top <= y1 {
            first.get_or_insert(i);
            last = Some(i);
        }
    }
    Some((first?, last?))
}

/// Render scale rounded so tiny zoom changes don't trigger re-renders, and
/// clamped so textures stay within GPU limits.
pub fn quantize_scale(scale: f32, page_size: Vec2) -> f32 {
    let q = (scale * 8.0).round() / 8.0;
    let max = MAX_TEXTURE_SIDE / page_size.x.max(page_size.y).max(1.0);
    q.clamp(0.25, max.max(0.25))
}

/// Drop points closer than `min_dist` to the previous kept point (keeps the last).
pub fn simplify_stroke(points: &[[f32; 2]], min_dist: f32) -> Vec<[f32; 2]> {
    let mut out: Vec<[f32; 2]> = Vec::with_capacity(points.len());
    for (i, p) in points.iter().enumerate() {
        let keep = match out.last() {
            None => true,
            Some(q) => ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt() >= min_dist || i == points.len() - 1,
        };
        if keep {
            out.push(*p);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Widget
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Browse,
    Select,
    Highlight,
    Pen,
    Sticky,
    Eraser,
    /// In the thesis preview: click to write a TODO in the source.
    Todo,
}

impl Tool {
    pub const ALL: [Tool; 6] = [Tool::Browse, Tool::Select, Tool::Highlight, Tool::Pen, Tool::Sticky, Tool::Eraser];
    /// The tool's glyph. The mouse has none: the fonts only have a plain arrow.
    fn glyph(self) -> &'static str {
        match self {
            Tool::Browse => "✋",
            Tool::Select => "",
            Tool::Highlight => "🖊",
            Tool::Pen => "✏",
            Tool::Sticky => "📌",
            Tool::Eraser => "🗙",
            Tool::Todo => "+ TODO",
        }
    }
    /// The tool's button in the toolbar, highlighted while `selected`.
    fn button(self, ui: &mut egui::Ui, selected: bool) -> egui::Response {
        if self != Tool::Select {
            return ui.selectable_label(selected, self.glyph());
        }
        let size = 15.0;
        let width = size + 2.0 * ui.spacing().button_padding.x;
        let r = ui.add(egui::Button::selectable(selected, "").min_size(vec2(width, 0.0)));
        let color = ui.style().interact_selectable(&r, selected).text_color();
        icons::paint(ui.painter(), Rect::from_center_size(r.rect.center(), Vec2::splat(size)), Icon::Pointer, color);
        r.accessible_name("Mouse")
    }
    fn hint(self) -> &'static str {
        match self {
            Tool::Browse => "Browse: scroll, drag to pan, click an annotation to edit it",
            Tool::Select => "Mouse: drag over text to select it, then copy it (double-click for a word, triple-click for a line). Click a highlight or note, then press Delete to remove it",
            Tool::Highlight => "Highlighter: drag over text to select it, or anywhere else to draw a box",
            Tool::Pen => "Pen: draw freehand",
            Tool::Sticky => "Post-it: click to place a note",
            Tool::Eraser => "Eraser: click or drag over annotations to delete them",
            Tool::Todo => "Add a TODO: click a place in the PDF, and it goes in the source as a % TODO comment, above the line that made it",
        }
    }
}

struct PageTexture {
    texture: TextureHandle,
    generation: u64,
    scale: f32,
}

enum Drag {
    Highlight { page: usize, start: Pos2, current: Pos2 },
    /// Highlighting text, between two carets of the page's text.
    Text { page: usize, anchor: usize, current: usize },
    Ink { page: usize, points: Vec<[f32; 2]> },
}

#[derive(Default)]
pub struct PdfResponse {
    /// Cmd/Ctrl-click on a page, or a double-click in the thesis preview:
    /// (page, x, y) in PDF points.
    pub sync_click: Option<(usize, f32, f32)>,
    /// The annotations of the paper were changed.
    pub annotations_changed: bool,
    /// A document finished loading: its page count.
    pub loaded_pages: Option<usize>,
    /// "Send to editor" was clicked for this highlight.
    pub quote: Option<u64>,
    /// A place clicked to write a TODO there: (page, x, y) in PDF points.
    pub todo_click: Option<(usize, f32, f32)>,
    /// The TODO to add to the source.
    pub todo: Option<TodoDraft>,
}

pub struct PdfViewer {
    id: egui::Id,
    tx: Sender<Cmd>,
    rx: Receiver<Msg>,
    generation: u64,
    path: Option<PathBuf>,
    sizes: Vec<Vec2>,
    textures: HashMap<usize, PageTexture>,
    requested: HashSet<(u64, usize, u32)>,
    pub zoom: f32,
    fit_width: bool,
    pub current_page: usize,
    pending_scroll: Option<(usize, f32)>,
    flash: Option<(usize, f32, Instant)>,
    /// The links on each page.
    links: Vec<Vec<links::Link>>,
    /// The comments saved in the PDF, and which one's window is open.
    comments: Vec<Comment>,
    reading: Option<usize>,
    /// What the last followed link points to, highlighted: page and box.
    mark: Option<(usize, Rect)>,
    /// Where on the page a followed link goes, to scroll sideways to it.
    pending_x: Option<f32>,
    /// The last click followed a link.
    followed_link: bool,
    error: Option<String>,
    loading: bool,
    last_retain: Option<(usize, usize)>,
    pub tool: Tool,
    pub color: [u8; 3],
    drag: Option<Drag>,
    selected: copy::TextSelection,
    /// Annotation whose popup editor is open.
    editing: Option<u64>,
    /// The TODO being written, in the thesis preview.
    pub todo: Option<TodoDraft>,
    focus_editor: bool,
    last_offset: Vec2,
    find: find::PdfFind,
    /// The last click was in this viewer: ⌘F searches the PDF.
    pub active: bool,
}

impl PdfViewer {
    pub fn new(ctx: &egui::Context, id: &str) -> Self {
        let (tx, rx) = spawn_worker(ctx.clone());
        Self {
            id: egui::Id::unique(id),
            tx,
            rx,
            generation: 0,
            path: None,
            sizes: Vec::new(),
            textures: HashMap::new(),
            requested: HashSet::new(),
            zoom: 1.0,
            fit_width: true,
            current_page: 0,
            pending_scroll: None,
            flash: None,
            links: Vec::new(),
            comments: Vec::new(),
            reading: None,
            mark: None,
            pending_x: None,
            followed_link: false,
            error: None,
            loading: false,
            last_retain: None,
            tool: Tool::Browse,
            color: ANNOTATION_COLORS[0].1,
            drag: None,
            selected: copy::TextSelection::default(),
            editing: None,
            todo: None,
            focus_editor: false,
            last_offset: Vec2::ZERO,
            find: find::PdfFind::default(),
            active: false,
        }
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn page_count(&self) -> usize {
        self.sizes.len()
    }

    /// Load (or reload) a PDF. Textures of the previous version stay visible
    /// until the new pages are rendered, so reloading after a compile doesn't flash.
    pub fn load(&mut self, path: &Path) {
        if self.path.as_deref() != Some(path) {
            self.current_page = 0;
            self.textures.clear();
            self.sizes.clear();
            self.editing = None;
            self.drag = None;
            self.find.forget_text();
            self.links.clear();
            self.comments.clear();
            self.reading = None;
            self.fit_width = true;
        }
        self.generation += 1;
        self.mark = None;
        self.selected.clear();
        self.path = Some(path.to_path_buf());
        self.loading = true;
        self.error = None;
        self.requested.clear();
        self.last_retain = None;
        let _ = self.tx.send(Cmd::Load { generation: self.generation, path: path.to_path_buf() });
    }

    pub fn close(&mut self) {
        self.path = None;
        self.sizes.clear();
        self.textures.clear();
        self.links.clear();
        self.comments.clear();
        self.reading = None;
        self.mark = None;
        self.generation += 1;
        self.editing = None;
    }

    /// Scroll so that `y` (PDF points from page top) on `page` is centred.
    pub fn scroll_to(&mut self, page: usize, y: f32, flash: bool) {
        self.pending_scroll = Some((page, y));
        if flash {
            self.flash = Some((page, y, Instant::now()));
        }
    }

    /// The forward-search marker being shown: (page, y).
    #[cfg(test)]
    pub fn flash(&self) -> Option<(usize, f32)> {
        self.flash.map(|(page, y, _)| (page, y))
    }

    /// How far the document is scrolled, in points.
    #[cfg(test)]
    pub fn scroll_offset(&self) -> Vec2 {
        self.last_offset
    }

    /// The annotation whose popup editor is open.
    #[cfg(test)]
    pub fn open_editor(&self) -> Option<u64> {
        self.editing
    }

    /// ⌘F: open the find bar (or focus it again).
    pub fn open_find(&mut self) {
        self.find.open();
    }

    #[cfg(test)]
    pub fn find_is_open(&self) -> bool {
        self.find.open
    }

    /// ⌘G / ⌘⇧G: the next or previous match.
    pub fn find_next(&mut self, backwards: bool) {
        if !self.find.open {
            return self.find.open();
        }
        if let Some(target) = self.find.step(backwards) {
            self.pending_scroll = Some(target);
        }
    }

    /// Show a match of a search inside the library's papers: the `nth` one
    /// on `page`, in the find bar.
    pub fn open_match(&mut self, query: &str, page: usize, nth: usize) {
        self.scroll_to(page, 0.0, false);
        (self.editing, self.reading) = (None, None);
        self.find.go_to(query, page, nth);
    }

    /// The find bar's current match, as (page, y).
    #[cfg(test)]
    pub fn found(&self) -> Option<(usize, f32)> {
        self.find.target()
    }

    pub fn open_annotation(&mut self, page: usize, id: u64, y: f32) {
        self.scroll_to(page, y, false);
        (self.editing, self.reading) = (Some(id), None);
        self.focus_editor = true;
    }

    fn poll(&mut self, ctx: &egui::Context, resp: &mut PdfResponse) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Loaded { generation, sizes } if generation == self.generation => {
                    self.loading = false;
                    let n = sizes.len();
                    self.textures.retain(|p, _| *p < n);
                    self.sizes = sizes;
                    self.current_page = self.current_page.min(n.saturating_sub(1));
                    resp.loaded_pages = Some(n);
                }
                Msg::Links { generation, pages } if generation == self.generation => self.links = pages,
                Msg::Comments { generation, comments } if generation == self.generation => self.comments = comments,
                Msg::Located { generation, page, rect } if generation == self.generation => self.mark = Some((page, rect)),
                Msg::Failed { generation, error } if generation == self.generation => {
                    self.loading = false;
                    self.error = Some(error);
                }
                Msg::Rendered { generation, page, scale, image } => {
                    self.requested.remove(&(generation, page, scale.to_bits()));
                    if generation == self.generation {
                        let texture = ctx.load_texture(format!("{:?}-p{page}", self.id), image, TextureOptions::LINEAR);
                        self.textures.insert(page, PageTexture { texture, generation, scale });
                    }
                }
                _ => {}
            }
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, annotations: bool, viewport_width: f32) {
        // A second row when the pane is narrow: cut off, it would widen the page.
        ui.horizontal_wrapped(|ui| {
            if ui.button("−").on_hover_text("Zoom out").clicked() {
                self.zoom = (self.zoom / 1.2).max(0.2);
                self.fit_width = false;
            }
            ui.label(format!("{:.0}%", self.zoom * 100.0));
            if ui.button("+").on_hover_text("Zoom in").clicked() {
                self.zoom = (self.zoom * 1.2).min(6.0);
                self.fit_width = false;
            }
            if ui.selectable_label(self.fit_width, "↔ Fit").on_hover_text("Fit page width").clicked() {
                self.fit_width = !self.fit_width;
            }
            ui.separator();
            let n = self.sizes.len();
            if n > 0 {
                if ui.small_button("⏶").on_hover_text("Previous page").clicked() && self.current_page > 0 {
                    self.pending_scroll = Some((self.current_page - 1, 0.0));
                }
                ui.label(format!("{} / {n}", self.current_page + 1));
                if ui.small_button("⏷").on_hover_text("Next page").clicked() && self.current_page + 1 < n {
                    self.pending_scroll = Some((self.current_page + 1, 0.0));
                }
            }
            if self.loading {
                ui.spinner();
            }
            if annotations {
                ui.separator();
                for t in Tool::ALL {
                    if t.button(ui, self.tool == t).on_hover_text(t.hint()).clicked() {
                        self.tool = t;
                    }
                }
                for (name, c) in ANNOTATION_COLORS {
                    let selected = self.color == c;
                    let (rect, r) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::click());
                    ui.painter().circle_filled(rect.center(), 7.0, rgb(c));
                    if selected {
                        ui.painter().circle_stroke(rect.center(), 8.0, Stroke::new(2.0, ui.visuals().strong_text_color()));
                    }
                    if r.on_hover_text(name).clicked() {
                        self.color = c;
                    }
                }
            }
            if !annotations && n > 0 {
                self.todo_button(ui);
            }
            if ui.small_button("🔍").on_hover_text(crate::keymap::hint(ui.ctx(), "Find in the PDF", crate::keymap::Command::Find)).clicked() {
                self.find.open();
            }
            if let Some(path) = &self.path
                && ui.small_button("↗").on_hover_text("Open in the system PDF viewer").clicked() {
                    let _ = crate::fsutil::open_external(path);
                }
        });
        let _ = viewport_width;
    }
}

/// How far from the text, in page points, it can still be selected.
const TEXT_TOLERANCE: f32 = 1.0;

/// A box in page points, on the page drawn at `r`.
fn on_screen(b: &[f32; 4], r: Rect, zoom: f32) -> Rect {
    Rect::from_min_max(r.min + vec2(b[0], b[1]) * zoom, r.min + vec2(b[2], b[3]) * zoom)
}

/// The forward-search marker: a band across the page that fades out.
fn paint_flash(painter: &egui::Painter, page: Rect, y: f32, age: f32) {
    let yy = page.min.y + y;
    let band = Rect::from_min_max(Pos2::new(page.min.x, yy - 8.0), Pos2::new(page.max.x, yy + 8.0));
    painter.rect_filled(band, 0.0, Color32::from_rgba_unmultiplied(255, 80, 80, ((1.5 - age) / 1.5 * 160.0) as u8));
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn highlight_fill(c: [u8; 3]) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], 90)
}

#[cfg(test)]
mod tests;
