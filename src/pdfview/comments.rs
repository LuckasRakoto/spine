//! Comments saved in the PDF itself, by Acrobat, Preview and the like:
//! reading them with their author and replies, and showing them on the page.
//! They are never changed.

use super::*;
use hayro::hayro_interpret::TransformExt;
use hayro::hayro_syntax::object::{Array, Dict, Name, Rect as PdfRect, Stream, String as PdfString};
use hayro::hayro_syntax::{Pdf, page::Page};
use hayro::kurbo;

mod text;

/// The flag of annotations that aren't shown.
const HIDDEN: u32 = 1 << 1;
/// Longer chains of replies than this are broken (or loop).
const MAX_CHAIN: usize = 64;
/// Characters of a comment in the tooltip; a click shows it all.
const TOOLTIP_CHARS: usize = 400;

/// What someone wrote: a comment, or a reply to one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Remark {
    pub author: String,
    /// `2026-03-14`, or empty.
    pub date: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Comment {
    /// 0-based page index.
    pub page: usize,
    /// "Note", "Highlight"…
    pub kind: &'static str,
    pub color: [u8; 3],
    pub remark: Remark,
    pub replies: Vec<Remark>,
    /// Where it is, as `[x0, y0, x1, y1]` in page points from the top left:
    /// a box for each line of marked text, or a single one.
    boxes: Vec<[f32; 4]>,
    /// The PDF has no drawing of it, so it's up to the viewer.
    undrawn: bool,
}

impl Comment {
    pub fn top(&self) -> f32 {
        self.boxes.iter().map(|b| b[1]).fold(f32::MAX, f32::min)
    }

    fn is_note(&self) -> bool {
        self.kind == "Note"
    }

    fn area(&self) -> f32 {
        self.boxes.iter().map(|b| (b[2] - b[0]) * (b[3] - b[1])).sum()
    }

    fn hit(&self, x: f32, y: f32) -> bool {
        self.boxes.iter().any(|b| (b[0]..=b[2]).contains(&x) && (b[1]..=b[3]).contains(&y))
    }

    fn tooltip(&self) -> String {
        let mut text = if self.remark.author.is_empty() { String::new() } else { format!("{}\n", self.remark.author) };
        text.extend(self.remark.text.chars().take(TOOLTIP_CHARS));
        if self.remark.text.chars().count() > TOOLTIP_CHARS {
            text.push('…');
        }
        match self.replies.len() {
            0 => {}
            1 => text.push_str("\n(1 reply)"),
            n => text.push_str(&format!("\n({n} replies)")),
        }
        text
    }
}

// ---------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------

/// The comments in the PDF at `path`, in reading order.
pub fn comments_in(path: &Path) -> Result<Vec<Comment>, String> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let pdf = Pdf::new(data).map_err(|e| format!("{e:?}"))?;
    Ok(read_comments(&pdf))
}

pub(super) fn read_comments(pdf: &Pdf) -> Vec<Comment> {
    pdf.pages().iter().enumerate().flat_map(|(i, p)| page_comments(i, p)).collect()
}

/// The kinds of annotation that people comment with. Links, form fields and
/// the pop-up windows of the comments themselves are left out.
fn kind(subtype: &[u8]) -> Option<&'static str> {
    Some(match subtype {
        b"Text" => "Note",
        b"Highlight" => "Highlight",
        b"Underline" | b"Squiggly" => "Underline",
        b"StrikeOut" => "Strikethrough",
        b"FreeText" => "Text box",
        b"Caret" => "Insertion",
        b"Ink" | b"Line" | b"Square" | b"Circle" | b"Polygon" | b"PolyLine" => "Drawing",
        b"Stamp" => "Stamp",
        b"FileAttachment" => "Attachment",
        _ => return None,
    })
}

type Id = (u32, i32);

fn page_comments(index: usize, page: &Page) -> Vec<Comment> {
    let Some(annotations) = page.raw().get::<Array>("Annots") else { return Vec::new() };
    let all: Vec<(Dict, &'static str)> = annotations.filter_iter::<Dict>().filter_map(|a| Some((a.clone(), kind(a.get::<Name>("Subtype")?.as_ref())?))).collect();
    let by_id: HashMap<Id, usize> = all.iter().enumerate().filter_map(|(i, (a, _))| a.obj_id().map(|id| ((id.obj_number, id.gen_number), i))).collect();
    let parent = |i: usize| {
        let a = &all[i].0;
        // Parts of one edit ("replace this text") are grouped, not replies.
        let grouped = a.get::<Name>("RT").is_some_and(|t| t.as_ref() == b"Group");
        let to = a.get_ref("IRT").filter(|_| !grouped)?;
        by_id.get(&(to.obj_number, to.gen_number)).copied().filter(|p| *p != i)
    };

    let mut found: Vec<(usize, Comment)> = Vec::new();
    let mut replies: Vec<(usize, String, Remark)> = Vec::new();
    for (i, (a, kind)) in all.iter().enumerate() {
        // "Accepted", "Completed" and so on are kept as replies.
        if a.contains_key("StateModel") {
            continue;
        }
        if let Some(first) = parent(i) {
            // Replies to replies are listed below the comment too.
            let root = std::iter::successors(Some(first), |p| parent(*p)).take(MAX_CHAIN).last().unwrap_or(first);
            replies.push((root, string(a, "CreationDate").or_else(|| string(a, "M")).unwrap_or_default(), remark(a)));
        } else if a.get::<u32>("F").unwrap_or(0) & HIDDEN == 0
            && let Some(boxes) = boxes(a, kind, page)
        {
            let undrawn = a.get::<Dict>("AP").is_none_or(|ap| ap.get::<Stream>("N").is_none() && ap.get::<Dict>("N").is_none());
            found.push((i, Comment { page: index, kind, color: color(a), remark: remark(a), replies: Vec::new(), boxes, undrawn }));
        }
    }
    replies.sort_by(|a, b| a.1.cmp(&b.1));
    for (root, _, reply) in replies {
        if let Some((_, c)) = found.iter_mut().find(|(i, _)| *i == root)
            && !reply.text.is_empty()
        {
            c.replies.push(reply);
        }
    }
    let mut comments: Vec<Comment> = found.into_iter().map(|(_, c)| c).filter(|c| !c.remark.text.is_empty() || !c.replies.is_empty()).collect();
    comments.sort_by(|a, b| a.top().total_cmp(&b.top()));
    comments
}

fn string(a: &Dict, key: &str) -> Option<String> {
    Some(text::decode(a.get::<PdfString>(key)?.as_bytes()).trim().to_string())
}

fn remark(a: &Dict) -> Remark {
    let date = string(a, "CreationDate").or_else(|| string(a, "M")).and_then(|d| text::day(&d)).unwrap_or_default();
    Remark { author: string(a, "T").unwrap_or_default(), date, text: string(a, "Contents").unwrap_or_default() }
}

fn color(a: &Dict) -> [u8; 3] {
    let c: Vec<f32> = a.get::<Array>("C").map(|c| c.iter::<f32>().collect()).unwrap_or_default();
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    match c[..] {
        [g] => [byte(g); 3],
        [r, g, b] => [byte(r), byte(g), byte(b)],
        [c, m, y, k] => [c, m, y].map(|v| byte((1.0 - v) * (1.0 - k))),
        _ => ANNOTATION_COLORS[0].1,
    }
}

fn boxes(a: &Dict, kind: &str, page: &Page) -> Option<Vec<[f32; 4]>> {
    let to_view = page.initial_transform(true).to_kurbo();
    let on_page = |x0: f64, y0: f64, x1: f64, y1: f64| {
        let r = to_view.transform_rect_bbox(kurbo::Rect::new(x0, y0, x1, y1).abs());
        [r.x0 as f32, r.y0 as f32, r.x1 as f32, r.y1 as f32]
    };
    if matches!(kind, "Highlight" | "Underline" | "Strikethrough")
        && let Some(quads) = a.get::<Array>("QuadPoints")
    {
        // The corners of each line of text, in no order to rely on.
        let n: Vec<f64> = quads.iter::<f32>().map(f64::from).collect();
        let lines: Vec<_> = n
            .as_chunks::<8>()
            .0
            .iter()
            .map(|q| {
                let side = |from: usize| q.iter().skip(from).step_by(2).fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
                let ((x0, x1), (y0, y1)) = (side(0), side(1));
                on_page(x0, y0, x1, y1)
            })
            .collect();
        if !lines.is_empty() {
            return Some(lines);
        }
    }
    let r = a.get::<PdfRect>("Rect")?;
    let mut b = on_page(r.x0, r.y0, r.x1, r.y1);
    if kind == "Note" {
        // Some apps give notes no size.
        b[2] = b[2].max(b[0] + STICKY_SIZE);
        b[3] = b[3].max(b[1] + STICKY_SIZE);
    }
    Some(vec![b])
}

// ---------------------------------------------------------------------------
// Showing
// ---------------------------------------------------------------------------

impl PdfViewer {
    /// The comment at a point of a page: the smallest, when they overlap.
    pub(super) fn comment_at(&self, (page, x, y): (usize, f32, f32)) -> Option<usize> {
        let hits = self.comments.iter().enumerate().filter(|(_, c)| c.page == page && c.hit(x, y));
        hits.min_by(|(_, a), (_, b)| a.area().total_cmp(&b.area())).map(|(i, _)| i)
    }

    /// Whether a note's icon covers what is below it.
    pub(super) fn note_covers(&self, at: (usize, f32, f32)) -> bool {
        self.comment_at(at).is_some_and(|i| self.comments[i].is_note())
    }

    pub(super) fn comment_tooltip(&self, at: (usize, f32, f32)) -> Option<String> {
        self.comment_at(at).filter(|_| self.reading.is_none()).map(|i| self.comments[i].tooltip())
    }

    /// Shows a comment of the PDF: the `nth` of [`comments_in`].
    pub fn open_comment(&mut self, nth: usize, comment: &Comment) {
        self.scroll_to(comment.page, comment.top(), false);
        self.editing = None;
        self.reading = Some(nth);
    }

    #[cfg(test)]
    pub fn open_comment_text(&self) -> Option<&str> {
        self.comments.get(self.reading?).map(|c| c.remark.text.as_str())
    }

    /// Marks what is commented. The page already has the comments' own
    /// drawings, except those the PDF leaves to the viewer.
    pub(super) fn paint_comments(&self, painter: &egui::Painter, page: usize, r: Rect, zoom: f32) {
        for (i, c) in self.comments.iter().enumerate().filter(|(_, c)| c.page == page) {
            let selected = self.reading == Some(i);
            for b in &c.boxes {
                let rr = on_screen(b, r, zoom);
                match c.kind {
                    "Note" if c.undrawn => paint_sticky(painter, rr.min, zoom, c.color),
                    "Highlight" if c.undrawn => {
                        painter.rect_filled(rr, 1.0, highlight_fill(c.color));
                    }
                    "Underline" if c.undrawn => {
                        painter.hline(rr.x_range(), rr.bottom(), Stroke::new(zoom, rgb(c.color)));
                    }
                    "Strikethrough" if c.undrawn => {
                        painter.hline(rr.x_range(), rr.center().y, Stroke::new(zoom, rgb(c.color)));
                    }
                    _ if c.undrawn => {
                        painter.rect_stroke(rr, 1.0, Stroke::new(zoom, rgb(c.color)), egui::StrokeKind::Inside);
                    }
                    _ => {}
                }
                if selected {
                    painter.rect_stroke(rr.expand(1.0), 2.0, Stroke::new(2.0, rgb(c.color)), egui::StrokeKind::Outside);
                }
            }
            if !c.is_note() {
                // The dot of commented highlights, as on Spine's own.
                painter.circle(on_screen(&c.boxes[0], r, zoom).right_top(), 4.0, rgb(c.color), Stroke::new(1.0, Color32::from_black_alpha(90)));
            }
        }
    }

    /// The open comment with its replies, beside it. Returns whether to
    /// close it.
    pub(super) fn comment_card(&self, ui: &egui::Ui, page_rect: impl Fn(usize) -> Rect) -> bool {
        let Some(c) = self.reading.and_then(|i| self.comments.get(i)).filter(|c| c.page < self.sizes.len()) else { return false };
        let pos = beside(c.boxes[0], page_rect(c.page), self.zoom, ui.clip_rect());
        let mut close = ui.ctx().input(|i| i.key_pressed(egui::Key::Escape));
        egui::Area::new(self.id.with(("comment", self.reading))).fixed_pos(pos).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(280.0);
                ui.horizontal(|ui| {
                    ui.strong(c.kind);
                    ui.weak(format!("p. {}", c.page + 1)).on_hover_text("This comment is saved in the PDF: Spine shows it but doesn't change it");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close |= ui.small_button("✖").on_hover_text("Close (Esc)").clicked();
                    });
                });
                egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    show_remark(ui, &c.remark);
                    for reply in &c.replies {
                        ui.separator();
                        ui.indent("reply", |ui| show_remark(ui, reply));
                    }
                    ui.add_space(4.0);
                });
            });
        });
        close
    }
}

/// Who wrote it and when, then the text, which can be selected.
pub fn show_remark(ui: &mut egui::Ui, r: &Remark) {
    if !r.author.is_empty() || !r.date.is_empty() {
        ui.horizontal_wrapped(|ui| {
            if !r.author.is_empty() {
                ui.strong(&r.author);
            }
            ui.weak(&r.date);
        });
    }
    if r.text.is_empty() {
        ui.weak("No text");
    } else {
        ui.add(egui::Label::new(&r.text).wrap().selectable(true));
    }
}

/// Where to put the window of something at `b` on the page drawn at `r`:
/// to its right, but inside the pane.
pub(super) fn beside(b: [f32; 4], r: Rect, zoom: f32, clip: Rect) -> Pos2 {
    let anchor = on_screen(&b, r, zoom).right_top() + vec2(8.0, 0.0);
    Pos2::new(anchor.x.min(clip.max.x - 300.0).max(clip.min.x), anchor.y.min(clip.max.y - 60.0).max(clip.min.y))
}

/// A post-it with its corner folded, `min` being its top left.
pub(super) fn paint_sticky(painter: &egui::Painter, min: Pos2, zoom: f32, color: [u8; 3]) {
    let s = STICKY_SIZE * zoom;
    let rr = Rect::from_min_size(min, vec2(s, s));
    painter.rect_filled(rr.translate(vec2(1.5, 1.5)), 2.0, Color32::from_black_alpha(60));
    painter.rect_filled(rr, 2.0, rgb(color));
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
}

#[cfg(test)]
pub use tests::commented_pdf;
#[cfg(test)]
mod tests;
