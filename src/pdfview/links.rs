//! The links inside a PDF (citations, sections, equations, footnotes, web
//! addresses): reading them from the file, and following the clicked one.

use super::*;
use crate::library::AnnotationKind;
use hayro::hayro_interpret::TransformExt;
use hayro::hayro_syntax::object::{Array, Dict, MaybeRef, Name, Object, Rect as PdfRect, String as PdfString};
use hayro::hayro_syntax::{Pdf, page::Page};
use hayro::kurbo;

/// How far around a link, in page points, a click still counts.
const LINK_TOLERANCE: f32 = 1.0;
/// Deeper trees of names than this are broken (or loop).
const MAX_DEPTH: usize = 32;

/// A place in the document, in page points from the top left of its page.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Place {
    pub page: usize,
    pub x: Option<f32>,
    /// `None`: the page as a whole.
    pub y: Option<f32>,
    /// An entry of the bibliography.
    pub source: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Target {
    Place(Place),
    Web(String),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Link {
    pub rect: Rect,
    pub target: Target,
}

/// Everything about links in one document.
#[derive(Default)]
pub(super) struct Links {
    /// The links on each page.
    pub pages: Vec<Vec<Link>>,
    /// Where each source of the bibliography starts.
    pub sources: Vec<Place>,
}

// ---------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------

pub(super) fn read_links(pdf: &Pdf) -> Links {
    let reader = Reader::new(pdf);
    let pages = pdf.pages().iter().map(|p| reader.page_links(p)).collect();
    let sources = reader.names.iter().filter(|(name, _)| is_source(name)).filter_map(|(name, dest)| reader.place(dest, Some(name))).collect();
    Links { pages, sources }
}

/// Whether a named place is an entry of the bibliography: `cite.key` from
/// hyperref, `bib12` and the like from publishers.
fn is_source(name: &[u8]) -> bool {
    let name = name.to_ascii_lowercase();
    name.starts_with(b"cite.") || name.starts_with(b"bib")
}

struct Reader<'a> {
    pages: &'a [Page<'a>],
    /// The index of each page, by its object.
    index: HashMap<(u32, i32), usize>,
    /// The document's named places.
    names: HashMap<Vec<u8>, Object<'a>>,
}

impl<'a> Reader<'a> {
    fn new(pdf: &'a Pdf) -> Self {
        let pages = pdf.pages();
        let index = pages.iter().enumerate().filter_map(|(i, p)| p.raw().obj_id().map(|id| ((id.obj_number, id.gen_number), i))).collect();
        let mut names = HashMap::new();
        if let Some(root) = pdf.xref().get::<Dict>(pdf.xref().root_id()) {
            // PDF 1.1 keeps them in a dictionary, later versions in a tree.
            if let Some(old) = root.get::<Dict>("Dests") {
                for key in old.keys() {
                    if let Some(dest) = old.get::<Object>(&*key) {
                        names.insert(key.to_vec(), dest);
                    }
                }
            }
            if let Some(tree) = root.get::<Dict>("Names").and_then(|n| n.get::<Dict>("Dests")) {
                collect_names(&tree, &mut names, &mut HashSet::new(), 0);
            }
        }
        Self { pages, index, names }
    }

    fn page_links(&self, page: &Page<'a>) -> Vec<Link> {
        let Some(annotations) = page.raw().get::<Array>("Annots") else { return Vec::new() };
        let to_view = page.initial_transform(true).to_kurbo();
        annotations
            .filter_iter::<Dict>()
            .filter(|a| a.get::<Name>("Subtype").is_some_and(|s| s.as_ref() == b"Link"))
            .filter_map(|a| {
                let r = a.get::<PdfRect>("Rect")?;
                let r = to_view.transform_rect_bbox(kurbo::Rect::new(r.x0, r.y0, r.x1, r.y1));
                let rect = Rect::from_min_max(Pos2::new(r.x0 as f32, r.y0 as f32), Pos2::new(r.x1 as f32, r.y1 as f32));
                Some(Link { rect, target: self.target(&a)? })
            })
            .collect()
    }

    fn target(&self, link: &Dict<'a>) -> Option<Target> {
        if let Some(dest) = link.get::<Object>("Dest") {
            return self.place(&dest, None).map(Target::Place);
        }
        let action = link.get::<Dict>("A")?;
        match action.get::<Name>("S")?.as_ref() {
            b"GoTo" => self.place(&action.get::<Object>("D")?, None).map(Target::Place),
            b"URI" => {
                let uri = String::from_utf8_lossy(action.get::<PdfString>("URI")?.as_bytes()).trim().to_string();
                is_web(&uri).then_some(Target::Web(uri))
            }
            // Links that open other files or run programs are left alone.
            _ => None,
        }
    }

    /// Where a destination is. `name` is the name it was found under.
    fn place(&self, dest: &Object<'a>, name: Option<&[u8]>) -> Option<Place> {
        match dest {
            Object::Array(a) => self.explicit(a, name.is_some_and(is_source)),
            Object::Dict(d) => self.explicit(&d.get::<Array>("D")?, name.is_some_and(is_source)),
            // A name stands for an array or a dictionary, not another name.
            Object::String(s) if name.is_none() => self.place(self.names.get(s.as_bytes())?, Some(s.as_bytes())),
            Object::Name(n) if name.is_none() => self.place(self.names.get(n.as_ref())?, Some(n.as_ref())),
            _ => None,
        }
    }

    /// `[page /XYZ x y zoom]`, `[page /FitH y]`…
    fn explicit(&self, dest: &Array<'a>, source: bool) -> Option<Place> {
        let mut items = dest.raw_iter();
        let page = match items.next()? {
            MaybeRef::Ref(r) => *self.index.get(&(r.obj_number, r.gen_number))?,
            MaybeRef::NotRef(o) => usize::try_from(o.into_i32()?).ok()?,
        };
        let on = self.pages.get(page)?;
        let kind = items.next().and_then(|k| match k {
            MaybeRef::NotRef(o) => o.into_name(),
            MaybeRef::Ref(_) => None,
        });
        // A coordinate may be null: "leave it as it is".
        let numbers: Vec<Option<f32>> = items
            .map(|n| match n {
                MaybeRef::NotRef(o) => o.into_f32(),
                MaybeRef::Ref(_) => None,
            })
            .collect();
        let n = |i: usize| numbers.get(i).copied().flatten();
        let (x, y) = match kind.as_ref().map(|k| k.as_ref()) {
            Some(b"XYZ") => (n(0), n(1)),
            Some(b"FitH" | b"FitBH") => (None, n(0)),
            Some(b"FitR") => (n(0), n(3)),
            _ => (None, None),
        };
        let p = on.initial_transform(true).to_kurbo() * kurbo::Point::new(x.unwrap_or(0.0) as f64, y.unwrap_or(0.0) as f64);
        let (w, h) = on.render_dimensions();
        Some(Place { page, x: x.map(|_| (p.x as f32).clamp(0.0, w)), y: y.map(|_| (p.y as f32).clamp(0.0, h)), source })
    }
}

fn collect_names<'a>(node: &Dict<'a>, names: &mut HashMap<Vec<u8>, Object<'a>>, seen: &mut HashSet<(u32, i32)>, depth: usize) {
    if let Some(pairs) = node.get::<Array>("Names") {
        let mut items = pairs.iter::<Object>();
        while let (Some(name), Some(dest)) = (items.next(), items.next()) {
            if let Some(name) = name.into_string() {
                names.insert(name.as_bytes().to_vec(), dest);
            }
        }
    }
    let Some(kids) = node.get::<Array>("Kids").filter(|_| depth < MAX_DEPTH) else { return };
    for kid in kids.filter_iter::<Dict>() {
        if kid.obj_id().is_none_or(|id| seen.insert((id.obj_number, id.gen_number))) {
            collect_names(&kid, names, seen, depth + 1);
        }
    }
}

/// The addresses a click may open: a PDF can come from anywhere, so not
/// files or other programs.
fn is_web(uri: &str) -> bool {
    let uri = uri.to_ascii_lowercase();
    ["https://", "http://", "mailto:"].iter().any(|s| uri.starts_with(s))
}

// ---------------------------------------------------------------------------
// Following
// ---------------------------------------------------------------------------

impl PdfViewer {
    /// The link at a point of a page. A post-it covers the links below it.
    pub(super) fn link_at(&self, (page, x, y): (usize, f32, f32), paper: Option<&Paper>) -> Option<Target> {
        let at = Pos2::new(x, y);
        let link = self.links.get(page)?.iter().find(|l| l.rect.expand(LINK_TOLERANCE).contains(at))?;
        let covered = paper.is_some_and(|p| {
            let hit = p.annotation_at(page, x, y, 0.0);
            p.annotations.iter().any(|a| Some(a.id) == hit && matches!(a.kind, AnnotationKind::Sticky { .. }))
        });
        (!covered && !(paper.is_some() && self.note_covers((page, x, y)))).then(|| link.target.clone())
    }

    /// Takes a click on the pages: follows the link there, if any. `again`
    /// is for the later clicks of a double-click, which are left out after a
    /// jump: they land on something else by accident.
    pub(super) fn click_link(&mut self, ctx: &egui::Context, link: Option<Target>, again: bool) {
        if again && self.followed_link {
            return;
        }
        self.mark = None;
        self.followed_link = link.is_some();
        match link {
            Some(Target::Place(place)) => {
                self.pending_scroll = Some((place.page, place.y.unwrap_or(0.0)));
                self.pending_x = place.x;
                self.flash = None;
                (self.editing, self.reading) = (None, None);
                let _ = self.tx.send(Cmd::Locate { generation: self.generation, place });
                ctx.request_repaint();
            }
            Some(Target::Web(url)) => ctx.open_url(egui::OpenUrl::new_tab(url)),
            None => {}
        }
    }

    /// The horizontal scroll that shows what a link jumped to, when the page
    /// is wider than the view. `left` is where its page starts.
    pub(super) fn scroll_x_to_link(&mut self, left: f32, width: f32) -> Option<f32> {
        let x = left + self.pending_x.take()? * self.zoom;
        let seen = self.last_offset.x..self.last_offset.x + width * 0.6;
        (!seen.contains(&x)).then_some((x - 2.0 * PAGE_GAP).max(0.0))
    }

    /// Highlights what the last followed link points to, until the next click.
    pub(super) fn paint_mark(&self, painter: &egui::Painter, page: usize, r: Rect, zoom: f32) {
        if let Some((_, b)) = self.mark.filter(|(p, _)| *p == page) {
            let rr = Rect::from_min_max(r.min + b.min.to_vec2() * zoom, r.min + b.max.to_vec2() * zoom).expand(3.0);
            painter.rect(rr, 3.0, Color32::from_rgba_unmultiplied(255, 190, 0, 80), Stroke::new(1.5, Color32::from_rgb(230, 150, 0)), egui::StrokeKind::Outside);
        }
    }

    /// The highlighted target of the last followed link: its page and box.
    #[cfg(test)]
    pub fn mark(&self) -> Option<(usize, Rect)> {
        self.mark
    }
}

#[cfg(test)]
pub use tests::linked_pdf;
#[cfg(test)]
mod tests;
