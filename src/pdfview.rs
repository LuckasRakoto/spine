//! PDF viewer widget, rendering with the pure-Rust `hayro` rasterizer on a
//! background thread. Only visible pages are rendered and kept as textures,
//! so long documents stay light on memory. Optionally draws and edits paper
//! annotations (highlighter, pen, post-it notes, eraser).

use crate::library::{self, AnnotationKind, Paper, ANNOTATION_COLORS, STICKY_SIZE};
use egui::{Color32, ColorImage, Pos2, Rect, Sense, Stroke, TextureHandle, TextureOptions, Vec2, vec2};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Instant;

const PAGE_GAP: f32 = 12.0;
const MAX_TEXTURE_SIDE: f32 = 8192.0;
/// Textures further than this many pages from the visible range are freed.
const KEEP_MARGIN: usize = 2;

// ---------------------------------------------------------------------------
// Render worker
// ---------------------------------------------------------------------------

enum Cmd {
    Load { generation: u64, path: PathBuf },
    Render { generation: u64, page: usize, scale: f32 },
    /// Drop queued renders outside this page range.
    Retain { generation: u64, first: usize, last: usize },
}

enum Msg {
    Loaded { generation: u64, sizes: Vec<Vec2> },
    Failed { generation: u64, error: String },
    Rendered { generation: u64, page: usize, scale: f32, image: ColorImage },
}

fn spawn_worker(ctx: egui::Context) -> (Sender<Cmd>, Receiver<Msg>) {
    let (cmd_tx, cmd_rx) = mpsc::channel::<Cmd>();
    let (msg_tx, msg_rx) = mpsc::channel::<Msg>();
    std::thread::Builder::new()
        .name("pdf-render".into())
        .spawn(move || worker_loop(cmd_rx, msg_tx, ctx))
        .expect("spawn pdf render thread");
    (cmd_tx, msg_rx)
}

fn worker_loop(rx: Receiver<Cmd>, tx: Sender<Msg>, ctx: egui::Context) {
    use hayro::hayro_interpret::InterpreterSettings;
    use hayro::hayro_syntax::Pdf;
    use hayro::vello_cpu::color::palette::css::WHITE;
    use hayro::{PixmapSettings, RenderCache, RenderSettings};

    let mut next_load: Option<(u64, PathBuf)> = None;
    loop {
        let (generation, path) = match next_load.take() {
            Some(l) => l,
            None => match rx.recv() {
                Ok(Cmd::Load { generation, path }) => (generation, path),
                Ok(_) => continue,
                Err(_) => return,
            },
        };
        let send = |m: Msg| {
            let _ = tx.send(m);
            ctx.request_repaint();
        };
        let data = match std::fs::read(&path) {
            Ok(d) => d,
            Err(e) => {
                log::warn!("could not read {}: {e}", path.display());
                send(Msg::Failed { generation, error: format!("{}: {e}", path.display()) });
                continue;
            }
        };
        let bytes = data.len();
        let pdf = match Pdf::new(data) {
            Ok(p) => p,
            Err(e) => {
                log::warn!("could not parse the PDF {}: {e:?}", path.display());
                send(Msg::Failed { generation, error: format!("Could not read PDF: {e:?}") });
                continue;
            }
        };
        let sizes: Vec<Vec2> = pdf.pages().iter().map(|p| {
            let (w, h) = p.render_dimensions();
            vec2(w, h)
        }).collect();
        log::debug!("PDF loaded: {} ({} pages, {bytes} bytes)", path.display(), sizes.len());
        send(Msg::Loaded { generation, sizes });

        let cache = RenderCache::new();
        let interp = InterpreterSettings::default();
        let render_settings = RenderSettings::default();
        let mut queue: Vec<(usize, f32)> = Vec::new();
        'doc: loop {
            let mut handle = |cmd: Cmd, queue: &mut Vec<(usize, f32)>| -> bool {
                match cmd {
                    Cmd::Load { generation, path } => {
                        next_load = Some((generation, path));
                        return false;
                    }
                    Cmd::Render { generation: g, page, scale } if g == generation => {
                        queue.retain(|(p, _)| *p != page);
                        queue.push((page, scale));
                    }
                    Cmd::Retain { generation: g, first, last } if g == generation => {
                        queue.retain(|(p, _)| *p + 1 >= first && *p <= last + 1);
                    }
                    _ => {}
                }
                true
            };
            if queue.is_empty() {
                match rx.recv() {
                    Ok(cmd) => {
                        if !handle(cmd, &mut queue) {
                            break 'doc;
                        }
                    }
                    Err(_) => return,
                }
            }
            while let Ok(cmd) = rx.try_recv() {
                if !handle(cmd, &mut queue) {
                    break 'doc;
                }
            }
            // Most recent request first: it is what the user is looking at.
            let Some((page_idx, scale)) = queue.pop() else { continue };
            let pages = pdf.pages();
            let Some(page) = pages.get(page_idx) else { continue };
            let pixmap = hayro::render(
                page,
                &cache,
                &interp,
                &render_settings,
                &PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE },
            );
            let size = [pixmap.width() as usize, pixmap.height() as usize];
            if size[0] == 0 || size[1] == 0 {
                log::warn!("page {} of {} rendered empty at scale {scale}", page_idx + 1, path.display());
                continue;
            }
            let image = ColorImage::from_rgba_premultiplied(size, pixmap.data_as_u8_slice());
            send(Msg::Rendered { generation, page: page_idx, scale, image });
        }
    }
}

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
    Highlight,
    Pen,
    Sticky,
    Eraser,
}

impl Tool {
    pub const ALL: [Tool; 5] = [Tool::Browse, Tool::Highlight, Tool::Pen, Tool::Sticky, Tool::Eraser];
    fn icon(self) -> &'static str {
        match self {
            Tool::Browse => "✋",
            Tool::Highlight => "🖊",
            Tool::Pen => "✏",
            Tool::Sticky => "📌",
            Tool::Eraser => "🗙",
        }
    }
    fn hint(self) -> &'static str {
        match self {
            Tool::Browse => "Browse: scroll, drag to pan, click an annotation to edit it",
            Tool::Highlight => "Highlighter: drag a box over text",
            Tool::Pen => "Pen: draw freehand",
            Tool::Sticky => "Post-it: click to place a note",
            Tool::Eraser => "Eraser: click or drag over annotations to delete them",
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
    Ink { page: usize, points: Vec<[f32; 2]> },
    Pan,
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
    error: Option<String>,
    loading: bool,
    last_retain: Option<(usize, usize)>,
    pub tool: Tool,
    pub color: [u8; 3],
    drag: Option<Drag>,
    /// Annotation whose popup editor is open.
    editing: Option<u64>,
    focus_editor: bool,
    last_offset: Vec2,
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
            error: None,
            loading: false,
            last_retain: None,
            tool: Tool::Browse,
            color: ANNOTATION_COLORS[0].1,
            drag: None,
            editing: None,
            focus_editor: false,
            last_offset: Vec2::ZERO,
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
            self.fit_width = true;
        }
        self.generation += 1;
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

    pub fn open_annotation(&mut self, page: usize, id: u64, y: f32) {
        self.scroll_to(page, y, false);
        self.editing = Some(id);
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
        ui.horizontal(|ui| {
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
                    if ui.selectable_label(self.tool == t, t.icon()).on_hover_text(t.hint()).clicked() {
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
            if let Some(path) = &self.path
                && ui.small_button("↗").on_hover_text("Open in the system PDF viewer").clicked() {
                    let _ = crate::fsutil::open_external(path);
                }
        });
        let _ = viewport_width;
    }

    /// Show the viewer. Pass the paper to enable annotation display and tools.
    pub fn show(&mut self, ui: &mut egui::Ui, mut paper: Option<&mut Paper>) -> PdfResponse {
        let mut resp = PdfResponse::default();
        self.poll(ui.ctx(), &mut resp);
        let annotating = paper.is_some();
        if !annotating {
            self.tool = Tool::Browse;
        }
        self.toolbar(ui, annotating, ui.available_width());
        ui.separator();

        if let Some(err) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, err);
            return resp;
        }
        if self.path.is_none() {
            ui.centered_and_justified(|ui| ui.weak("No PDF"));
            return resp;
        }
        if self.sizes.is_empty() {
            ui.centered_and_justified(|ui| ui.spinner());
            return resp;
        }

        let avail = ui.available_size();
        let max_w = self.sizes.iter().map(|s| s.x).fold(1.0, f32::max);
        if self.fit_width {
            self.zoom = ((avail.x - 2.0 * PAGE_GAP - 14.0) / max_w).clamp(0.2, 6.0);
        }

        // Ctrl/Cmd + scroll or pinch zoom while hovering.
        let hover = ui.rect_contains_pointer(Rect::from_min_size(ui.cursor().min, avail));
        let zoom_delta = if hover { ui.input(|i| i.zoom_delta()) } else { 1.0 };
        let old_zoom = self.zoom;
        if (zoom_delta - 1.0).abs() > 1e-3 {
            self.zoom = (self.zoom * zoom_delta).clamp(0.2, 6.0);
            self.fit_width = false;
        }

        let zoom = self.zoom;
        let (tops, total_h) = page_tops(&self.sizes, zoom);
        let content_w = max_w * zoom + 2.0 * PAGE_GAP;

        let mut area = egui::ScrollArea::both().id_salt(self.id).auto_shrink([false, false]);
        if self.tool != Tool::Browse || self.editing.is_some() {
            area = area.scroll_source(egui::scroll_area::ScrollSource { drag: egui::scroll_area::DragScroll::Never, ..Default::default() });
        }
        if let Some((page, y)) = self.pending_scroll.take() {
            if let Some(top) = tops.get(page) {
                area = area.vertical_scroll_offset((top + y * zoom - avail.y / 2.5).max(0.0));
            }
        } else if (zoom - old_zoom).abs() > 1e-4 && old_zoom > 0.0 {
            // Keep the same part of the document in view while zooming.
            area = area.scroll_offset(self.last_offset * (zoom / old_zoom));
        }

        let ppp = ui.ctx().pixels_per_point();
        let pdf_id = self.id;
        let out = area.show_viewport(ui, |ui, viewport| {
            let (rect, response) = ui.allocate_exact_size(vec2(content_w.max(viewport.width()), total_h), Sense::click_and_drag());
            let origin = rect.min;
            let painter = ui.painter_at(rect);
            let x_center = rect.width() / 2.0;
            let page_rect = |i: usize| -> Rect {
                let s = self.sizes[i] * zoom;
                Rect::from_min_size(origin + vec2(x_center - s.x / 2.0, tops[i]), s)
            };

            let Some((first, last)) = visible_pages(&tops, &self.sizes, zoom, viewport.min.y, viewport.max.y) else { return };
            // Current page = page at the viewport's upper third.
            let probe = viewport.min.y + viewport.height() / 3.0;
            self.current_page = tops.iter().rposition(|t| *t <= probe).unwrap_or(first);

            if self.last_retain != Some((first, last)) {
                let _ = self.tx.send(Cmd::Retain { generation: self.generation, first, last });
                self.last_retain = Some((first, last));
            }
            let lo = first.saturating_sub(KEEP_MARGIN);
            let hi = last + KEEP_MARGIN;
            self.textures.retain(|p, _| *p >= lo && *p <= hi);

            let render_lo = first.saturating_sub(1);
            let render_hi = (last + 1).min(self.sizes.len() - 1);
            for i in (render_lo..=render_hi).rev() {
                let scale = quantize_scale(zoom * ppp, self.sizes[i]);
                let fresh = self.textures.get(&i).is_some_and(|t| t.generation == self.generation && (t.scale - scale).abs() < 1e-3);
                let key = (self.generation, i, scale.to_bits());
                if !fresh && !self.requested.contains(&key) {
                    self.requested.insert(key);
                    let _ = self.tx.send(Cmd::Render { generation: self.generation, page: i, scale });
                }
            }

            for i in first..=last {
                let r = page_rect(i);
                painter.rect_filled(r.expand(1.0), 0.0, Color32::from_gray(120));
                match self.textures.get(&i) {
                    Some(t) => {
                        painter.image(t.texture.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    }
                    None => {
                        painter.rect_filled(r, 0.0, Color32::WHITE);
                        painter.text(r.center(), egui::Align2::CENTER_CENTER, format!("{}", i + 1), egui::FontId::proportional(24.0), Color32::LIGHT_GRAY);
                    }
                }
                if let Some(p) = paper.as_deref() {
                    draw_annotations(&painter, p, i, r, zoom, self.editing);
                }
            }

            // Forward-search flash marker.
            if let Some((page, y, t0)) = self.flash {
                let age = t0.elapsed().as_secs_f32();
                if age > 1.5 || page >= self.sizes.len() {
                    self.flash = None;
                } else {
                    let r = page_rect(page);
                    let yy = r.min.y + y * zoom;
                    let alpha = ((1.5 - age) / 1.5 * 160.0) as u8;
                    painter.rect_filled(
                        Rect::from_min_max(Pos2::new(r.min.x, yy - 8.0), Pos2::new(r.max.x, yy + 8.0)),
                        0.0,
                        Color32::from_rgba_unmultiplied(255, 80, 80, alpha),
                    );
                    ui.ctx().request_repaint();
                }
            }

            // ----- interaction -----
            let page_under = |pos: Pos2| -> Option<(usize, f32, f32)> {
                (first..=last).find_map(|i| {
                    let r = page_rect(i);
                    r.contains(pos).then(|| (i, (pos.x - r.min.x) / zoom, (pos.y - r.min.y) / zoom))
                })
            };
            let modifiers = ui.input(|i| i.modifiers);
            let pointer = response.interact_pointer_pos().or_else(|| response.hover_pos());
            let tol = 4.0 / zoom;

            if response.clicked()
                && let Some(pos) = pointer {
                    if let Some((page, x, y)) = page_under(pos) {
                        if modifiers.command || modifiers.ctrl {
                            resp.sync_click = Some((page, x, y));
                        } else if let Some(p) = paper.as_deref_mut() {
                            match self.tool {
                                Tool::Sticky => {
                                    let id = p.add_annotation(
                                        page,
                                        self.color,
                                        AnnotationKind::Sticky { pos: [x - STICKY_SIZE / 2.0, y - STICKY_SIZE / 2.0] },
                                        String::new(),
                                    );
                                    self.editing = Some(id);
                                    self.focus_editor = true;
                                    resp.annotations_changed = true;
                                }
                                Tool::Eraser => {
                                    if let Some(id) = p.annotation_at(page, x, y, tol) {
                                        p.remove_annotation(id);
                                        resp.annotations_changed = true;
                                    }
                                }
                                _ => {
                                    let hit = p.annotation_at(page, x, y, tol);
                                    self.editing = hit;
                                    self.focus_editor = hit.is_some();
                                }
                            }
                        }
                    } else {
                        self.editing = None;
                    }
                }
            // In the thesis preview (no paper to annotate), a double-click
            // jumps to the source, like Overleaf.
            if !annotating
                && response.double_clicked()
                && let Some(hit) = pointer.and_then(page_under)
            {
                resp.sync_click = Some(hit);
            }

            if response.drag_started()
                && let Some((page, x, y)) = pointer.and_then(page_under) {
                    self.drag = match self.tool {
                        Tool::Highlight if annotating => Some(Drag::Highlight { page, start: Pos2::new(x, y), current: Pos2::new(x, y) }),
                        Tool::Pen if annotating => Some(Drag::Ink { page, points: vec![[x, y]] }),
                        Tool::Browse => Some(Drag::Pan),
                        _ => None,
                    };
                }
            if response.dragged() {
                if let Some(pos) = pointer {
                    match &mut self.drag {
                        Some(Drag::Highlight { page, current, .. }) => {
                            let r = page_rect(*page);
                            *current = Pos2::new(((pos.x - r.min.x) / zoom).clamp(0.0, r.width() / zoom), ((pos.y - r.min.y) / zoom).clamp(0.0, r.height() / zoom));
                        }
                        Some(Drag::Ink { page, points }) => {
                            let r = page_rect(*page);
                            points.push([((pos.x - r.min.x) / zoom).clamp(0.0, r.width() / zoom), ((pos.y - r.min.y) / zoom).clamp(0.0, r.height() / zoom)]);
                        }
                        _ => {}
                    }
                }
                if self.tool == Tool::Eraser
                    && let (Some(p), Some((page, x, y))) = (paper.as_deref_mut(), pointer.and_then(page_under))
                        && let Some(id) = p.annotation_at(page, x, y, tol) {
                            p.remove_annotation(id);
                            resp.annotations_changed = true;
                        }
            }
            // Live preview of the stroke / box being drawn.
            match &self.drag {
                Some(Drag::Highlight { page, start, current }) => {
                    let r = page_rect(*page);
                    let a = r.min + start.to_vec2() * zoom;
                    let b = r.min + current.to_vec2() * zoom;
                    painter.rect_filled(Rect::from_two_pos(a, b), 0.0, highlight_fill(self.color));
                }
                Some(Drag::Ink { page, points }) => {
                    let r = page_rect(*page);
                    let pts: Vec<Pos2> = points.iter().map(|p| r.min + vec2(p[0], p[1]) * zoom).collect();
                    painter.add(egui::Shape::line(pts, Stroke::new(1.5 * zoom, rgb(self.color))));
                }
                _ => {}
            }
            if response.drag_stopped() {
                if let (Some(drag), Some(p)) = (self.drag.take(), paper.as_deref_mut()) {
                    match drag {
                        Drag::Highlight { page, start, current } => {
                            let rect = library::normalize_rect([start.x, start.y, current.x, current.y]);
                            if rect[2] - rect[0] > 2.0 && rect[3] - rect[1] > 2.0 {
                                p.add_annotation(page, self.color, AnnotationKind::Highlight { rect }, String::new());
                                resp.annotations_changed = true;
                            }
                        }
                        Drag::Ink { page, points } => {
                            let points = simplify_stroke(&points, 0.75);
                            if points.len() >= 2 {
                                p.add_annotation(page, self.color, AnnotationKind::Ink { points, width: 1.5 }, String::new());
                                resp.annotations_changed = true;
                            }
                        }
                        Drag::Pan => {}
                    }
                }
                self.drag = None;
            }

            // Hover tooltips for notes / commented highlights.
            let mut tooltip: Option<String> = None;
            if let (Some(p), Some(pos)) = (paper.as_deref(), response.hover_pos())
                && self.drag.is_none() && self.editing.is_none()
                    && let Some((page, x, y)) = page_under(pos)
                        && let Some(a) = p.annotation_at(page, x, y, tol).and_then(|id| p.annotations.iter().find(|a| a.id == id))
                            && !a.text.is_empty() {
                                tooltip = Some(a.text.clone());
                            }
            let cursor = match self.tool {
                Tool::Browse if response.hovered() => egui::CursorIcon::Default,
                Tool::Highlight | Tool::Pen => egui::CursorIcon::Crosshair,
                Tool::Sticky => egui::CursorIcon::Cell,
                Tool::Eraser => egui::CursorIcon::NotAllowed,
                _ => egui::CursorIcon::Default,
            };
            if response.hovered() {
                ui.ctx().set_cursor_icon(cursor);
            }
            if let Some(text) = tooltip {
                response.clone().on_hover_text_at_pointer(text);
            }

            // Popup editor for the selected annotation, anchored to it.
            if let (Some(id), Some(p)) = (self.editing, paper) {
                if let Some(a) = p.annotations.iter().find(|a| a.id == id) {
                    let page = a.page;
                    if page < self.sizes.len() {
                        let b = a.bounds();
                        let r = page_rect(page);
                        let anchor = r.min + vec2(b[2], b[1]) * zoom + vec2(8.0, 0.0);
                        let clip = ui.clip_rect();
                        let anchor = Pos2::new(anchor.x.min(clip.max.x - 300.0).max(clip.min.x), anchor.y.clamp(clip.min.y, clip.max.y - 60.0));
                        let (close, changed) = annotation_editor(ui.ctx(), pdf_id.with(("ed", id)), anchor, p, id, &mut self.focus_editor);
                        resp.annotations_changed |= changed;
                        if close {
                            self.editing = None;
                        }
                    }
                } else {
                    self.editing = None;
                }
            }
        });
        self.last_offset = out.state.clamped_offset();
        resp
    }
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn highlight_fill(c: [u8; 3]) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], 90)
}

fn draw_annotations(painter: &egui::Painter, paper: &Paper, page: usize, r: Rect, zoom: f32, editing: Option<u64>) {
    for a in paper.annotations.iter().filter(|a| a.page == page) {
        let selected = editing == Some(a.id);
        match &a.kind {
            AnnotationKind::Highlight { rect } => {
                let rr = Rect::from_min_max(r.min + vec2(rect[0], rect[1]) * zoom, r.min + vec2(rect[2], rect[3]) * zoom);
                painter.rect_filled(rr, 1.0, highlight_fill(a.color));
                if selected {
                    painter.rect_stroke(rr, 1.0, Stroke::new(1.5, rgb(a.color)), egui::StrokeKind::Outside);
                }
                if !a.text.is_empty() {
                    // little speech-bubble marker for commented highlights
                    painter.circle_filled(rr.right_top(), 4.0, rgb(a.color));
                }
            }
            AnnotationKind::Ink { points, width } => {
                let pts: Vec<Pos2> = points.iter().map(|p| r.min + vec2(p[0], p[1]) * zoom).collect();
                let w = if selected { width * zoom + 2.0 } else { width * zoom };
                painter.add(egui::Shape::line(pts, Stroke::new(w, rgb(a.color))));
            }
            AnnotationKind::Sticky { pos } => {
                let s = STICKY_SIZE * zoom;
                let rr = Rect::from_min_size(r.min + vec2(pos[0], pos[1]) * zoom, vec2(s, s));
                painter.rect_filled(rr.translate(vec2(1.5, 1.5)), 2.0, Color32::from_black_alpha(60));
                painter.rect_filled(rr, 2.0, rgb(a.color));
                // folded corner
                let fold = s * 0.3;
                painter.add(egui::Shape::convex_polygon(
                    vec![rr.right_bottom() - vec2(fold, 0.0), rr.right_bottom() - vec2(0.0, fold), rr.right_bottom()],
                    Color32::from_black_alpha(50),
                    Stroke::NONE,
                ));
                for k in 1..=3 {
                    let y = rr.min.y + s * (k as f32) / 4.5;
                    painter.line_segment([Pos2::new(rr.min.x + s * 0.18, y), Pos2::new(rr.max.x - s * 0.18, y)], Stroke::new(1.0, Color32::from_black_alpha(90)));
                }
                if selected {
                    painter.rect_stroke(rr, 2.0, Stroke::new(2.0, Color32::BLACK), egui::StrokeKind::Outside);
                }
            }
        }
    }
}

/// Floating editor for one annotation. Returns (close requested, changed).
fn annotation_editor(ctx: &egui::Context, id: egui::Id, pos: Pos2, paper: &mut Paper, ann_id: u64, focus: &mut bool) -> (bool, bool) {
    let mut close = false;
    let mut changed = false;
    let mut delete = false;
    egui::Area::new(id).fixed_pos(pos).order(egui::Order::Foreground).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_width(280.0);
            let Some(a) = paper.annotation_mut(ann_id) else { return };
            ui.horizontal(|ui| {
                ui.strong(a.kind_label());
                ui.weak(format!("p. {}", a.page + 1));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("✖").on_hover_text("Close (Esc)").clicked() {
                        close = true;
                    }
                });
            });
            let hint = if matches!(a.kind, AnnotationKind::Sticky { .. }) { "Write your note…" } else { "Add a comment…" };
            let te = ui.add(egui::TextEdit::multiline(&mut a.text).hint_text(hint).desired_rows(4).desired_width(f32::INFINITY));
            if *focus {
                te.request_focus();
                *focus = false;
            }
            changed |= te.changed();
            ui.horizontal(|ui| {
                for (name, c) in ANNOTATION_COLORS {
                    let (rect, r) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::click());
                    ui.painter().circle_filled(rect.center(), 6.0, rgb(c));
                    if a.color == c {
                        ui.painter().circle_stroke(rect.center(), 7.5, Stroke::new(1.5, ui.visuals().strong_text_color()));
                    }
                    if r.on_hover_text(name).clicked() {
                        a.color = c;
                        changed = true;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("🗑 Delete").clicked() {
                        delete = true;
                    }
                });
            });
        });
    });
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        close = true;
    }
    if delete {
        paper.remove_annotation(ann_id);
        changed = true;
        close = true;
    } else if changed {
        paper.touch();
    }
    (close, changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_layout_stacks_pages() {
        let sizes = vec![vec2(100.0, 200.0), vec2(100.0, 100.0)];
        let (tops, total) = page_tops(&sizes, 2.0);
        assert_eq!(tops, vec![PAGE_GAP, PAGE_GAP + 400.0 + PAGE_GAP]);
        assert_eq!(total, tops[1] + 200.0 + PAGE_GAP);
    }

    #[test]
    fn visible_page_range() {
        let sizes = vec![vec2(100.0, 100.0); 10];
        let (tops, _) = page_tops(&sizes, 1.0);
        assert_eq!(visible_pages(&tops, &sizes, 1.0, 0.0, 50.0), Some((0, 0)));
        assert_eq!(visible_pages(&tops, &sizes, 1.0, 100.0, 250.0), Some((0, 2)));
        assert_eq!(visible_pages(&tops, &sizes, 1.0, 5000.0, 6000.0), None);
    }

    #[test]
    fn scale_quantization_and_limits() {
        let a4 = vec2(595.0, 842.0);
        assert_eq!(quantize_scale(2.01, a4), 2.0);
        assert_eq!(quantize_scale(0.01, a4), 0.25);
        let max = quantize_scale(100.0, a4);
        assert!(842.0 * max <= MAX_TEXTURE_SIDE + 0.5);
    }

    #[test]
    fn stroke_simplification_keeps_endpoints() {
        let pts = vec![[0.0, 0.0], [0.1, 0.0], [0.2, 0.0], [5.0, 0.0], [5.1, 0.0]];
        let s = simplify_stroke(&pts, 1.0);
        assert_eq!(s, vec![[0.0, 0.0], [5.0, 0.0], [5.1, 0.0]]);
        assert!(simplify_stroke(&[], 1.0).is_empty());
    }

    /// Renders a real LaTeX-produced PDF with hayro when TeX is available.
    #[test]
    fn hayro_renders_latex_output() {
        use crate::compiler::*;
        let tc = Toolchain::discover(None);
        let Some(pdflatex) = tc.find("pdflatex") else {
            eprintln!("skipping: pdflatex not installed");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("t.tex"), "\\documentclass{article}\\begin{document}Hello $x^2$\\end{document}").unwrap();
        let ok = std::process::Command::new(pdflatex)
            .args(["-interaction=nonstopmode", "t.tex"])
            .current_dir(dir.path())
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok);
        let data = std::fs::read(dir.path().join("t.pdf")).unwrap();
        let pdf = hayro::hayro_syntax::Pdf::new(data).unwrap();
        let page = &pdf.pages()[0];
        let cache = hayro::RenderCache::new();
        let pix = hayro::render(
            page,
            &cache,
            &hayro::hayro_interpret::InterpreterSettings::default(),
            &hayro::RenderSettings::default(),
            &hayro::PixmapSettings { x_scale: 2.0, y_scale: 2.0, bg_color: hayro::vello_cpu::color::palette::css::WHITE },
        );
        assert!(pix.width() > 1000 && pix.height() > 1400);
        let dark = pix.data_as_u8_slice().chunks(4).filter(|p| p[0] < 128).count();
        assert!(dark > 100, "text should produce dark pixels, got {dark}");
        if let Ok(dir) = std::env::var("SPINE_RENDER_DUMP") {
            std::fs::write(Path::new(&dir).join("hayro_test.png"), pix.into_png().unwrap()).unwrap();
        }
    }
}
