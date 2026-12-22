//! Find in a PDF: ⌘F while the PDF is the pane in use. The text of the
//! pages, with where each character sits, is read on a background thread
//! the first time the bar opens (and again after the PDF changes), so the
//! viewer never waits for it. Matches are highlighted on the pages and
//! Enter / Shift+Enter (or ⌘G / ⌘⇧G) step through them.

use egui::{Color32, Key, Pos2, Rect};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

/// The text of one page: each character and its box, in the page's units
/// at zoom 1 (origin at the top left, like the rendered page).
#[derive(Default, Clone, Debug)]
pub struct PageText {
    pub chars: Vec<char>,
    pub rects: Vec<Rect>,
}

impl PageText {
    fn push(&mut self, c: char, r: Rect) {
        self.chars.push(c);
        self.rects.push(r);
    }

    /// Add the Unicode text of one glyph, inserting a space before it when
    /// it starts a new word or line (TeX output has no space glyphs).
    pub fn push_glyph(&mut self, text: &str, r: Rect) {
        if let (Some(&last), Some(prev)) = (self.chars.last(), self.rects.last().copied()) {
            let h = prev.height().max(r.height()).max(1.0);
            let new_line = (prev.center().y - r.center().y).abs() > h * 0.5;
            let gap = r.min.x - prev.max.x;
            if !last.is_whitespace() && !text.starts_with(char::is_whitespace) && (new_line || gap > h * 0.18 || gap < -h * 2.0) {
                self.push(' ', Rect::NOTHING);
            }
        }
        let chars: Vec<char> = text.chars().flat_map(expand_ligature).collect();
        let n = chars.len().max(1) as f32;
        let w = r.width() / n;
        for (i, c) in chars.into_iter().enumerate() {
            let c = if c.is_whitespace() { ' ' } else { c };
            if c == ' ' && self.chars.last().is_none_or(|l| *l == ' ') {
                continue;
            }
            let x = r.min.x + w * i as f32;
            self.push(c, Rect::from_min_max(Pos2::new(x, r.min.y), Pos2::new(x + w, r.max.y)));
        }
    }
}

/// Ligature characters some fonts map to: the fi ligature is searched as "fi".
fn expand_ligature(c: char) -> Vec<char> {
    let s = match c {
        '\u{FB00}' => "ff",
        '\u{FB01}' => "fi",
        '\u{FB02}' => "fl",
        '\u{FB03}' => "ffi",
        '\u{FB04}' => "ffl",
        '\u{FB05}' | '\u{FB06}' => "st",
        _ => return vec![c],
    };
    s.chars().collect()
}

fn fold(c: char, case_sensitive: bool) -> char {
    if case_sensitive { c } else { c.to_lowercase().next().unwrap_or(c) }
}

/// The query as it is matched: trimmed, runs of white space as one space.
fn normalize(query: &str, case_sensitive: bool) -> Vec<char> {
    let words: Vec<&str> = query.split_whitespace().collect();
    words.join(" ").chars().map(|c| fold(c, case_sensitive)).collect()
}

/// One match: its page and its boxes, one per line it spans.
#[derive(Clone, Debug, PartialEq)]
pub struct Match {
    pub page: usize,
    pub rects: Vec<Rect>,
}

/// The matches of `query` on one page, in reading order.
pub fn find_in_page(page: usize, text: &PageText, query: &[char], case_sensitive: bool) -> Vec<Match> {
    let mut out = Vec::new();
    if query.is_empty() || text.chars.len() < query.len() {
        return out;
    }
    let hay: Vec<char> = text.chars.iter().map(|&c| fold(c, case_sensitive)).collect();
    let mut i = 0;
    while i + query.len() <= hay.len() {
        if hay[i..i + query.len()] == *query {
            out.push(Match { page, rects: line_boxes(&text.rects[i..i + query.len()]) });
            i += query.len();
        } else {
            i += 1;
        }
    }
    out
}

/// Joins the boxes of a match's characters into one box per line.
fn line_boxes(rects: &[Rect]) -> Vec<Rect> {
    let mut out: Vec<Rect> = Vec::new();
    for r in rects.iter().filter(|r| r.is_positive()) {
        match out.last_mut() {
            Some(last) if (last.center().y - r.center().y).abs() < last.height().max(r.height()) * 0.5 => *last = last.union(*r),
            _ => out.push(*r),
        }
    }
    out
}

/// Reads the text of one page.
pub(super) fn read_page<'a>(page: &hayro::hayro_syntax::page::Page<'a>, cache: &hayro::hayro_interpret::InterpreterCache<'a>) -> PageText {
    use hayro::hayro_interpret::{Context, InterpreterSettings, TransformExt, interpret_page};
    let (w, h) = page.render_dimensions();
    let transform = page.initial_transform(true).to_kurbo();
    let bbox = hayro::kurbo::Rect::new(0.0, 0.0, w as f64, h as f64);
    let mut ictx = Context::new(transform, bbox, cache, page.xref(), InterpreterSettings::default());
    let mut dev = extract::TextDevice::default();
    interpret_page(page, &mut ictx, &mut dev);
    dev.text
}

/// Reads the text of every page of the PDF at `path`, sending each page as
/// it is done. Stops early when the viewer no longer wants it.
fn read_text(path: PathBuf, generation: u64, tx: mpsc::Sender<(u64, usize, usize, PageText)>, ctx: egui::Context) {
    let Ok(data) = std::fs::read(&path) else { return };
    let Ok(pdf) = hayro::hayro_syntax::Pdf::new(data) else { return };
    let pages = pdf.pages();
    let cache = hayro::hayro_interpret::InterpreterCache::new();
    for (i, page) in pages.iter().enumerate() {
        if tx.send((generation, i, pages.len(), read_page(page, &cache))).is_err() {
            return;
        }
        ctx.request_repaint();
    }
    log::debug!("read the text of {} pages of {}", pages.len(), path.display());
}

mod extract {
    use super::PageText;
    use hayro::hayro_interpret::font::{Glyph, GlyphRun};
    use hayro::hayro_interpret::hayro_cmap::BfString;
    use hayro::hayro_interpret::{BlendMode, ClipPath, Device, DrawMode, DrawProps, Image, ImageDrawProps, SoftMask};
    use hayro::kurbo::{BezPath, Point};

    /// A device that draws nothing and keeps the text of the glyphs.
    #[derive(Default)]
    pub struct TextDevice {
        pub text: PageText,
    }

    impl<'a> Device<'a> for TextDevice {
        fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
        fn push_clip_path(&mut self, _: &ClipPath) {}
        fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode, _: bool, _: bool) {}
        fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
        fn pop_clip(&mut self) {}
        fn pop_transparency_group(&mut self) {}

        fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
            for g in run.glyphs() {
                let text = match g.as_unicode() {
                    Some(BfString::Char(c)) => c.to_string(),
                    Some(BfString::String(s)) => s,
                    None => continue,
                };
                let advance = match &**g {
                    Glyph::Outline(o) => o.advance_width(),
                    Glyph::Type3(t) => t.advance_width(),
                };
                // Glyph space is in font units (1000 per em), y up.
                let advance = advance.filter(|a| *a > 0.0 && *a < 3000.0).unwrap_or(500.0) as f64;
                let t = props.transform * g.transform();
                // TeX's big symbols (sums, roots, tall brackets) hang below
                // the baseline: they sit where their outline is.
                let (mut bottom, mut top) = (-220.0, 780.0);
                if let Glyph::Outline(o) = &**g {
                    let b = o.outline().control_box();
                    if b.y0 < -500.0 && b.y1 > b.y0 {
                        (bottom, top) = (b.y0, b.y1);
                    }
                }
                let corners = [(0.0, bottom), (advance, bottom), (0.0, top), (advance, top)].map(|(x, y)| t * Point::new(x, y));
                let (mut lo, mut hi) = (egui::pos2(f32::MAX, f32::MAX), egui::pos2(f32::MIN, f32::MIN));
                for p in corners {
                    lo = lo.min(egui::pos2(p.x as f32, p.y as f32));
                    hi = hi.max(egui::pos2(p.x as f32, p.y as f32));
                }
                self.text.push_glyph(&text, egui::Rect::from_min_max(lo, hi));
            }
        }
    }
}

/// The find bar of one PDF viewer and its matches.
#[derive(Default)]
pub struct PdfFind {
    pub open: bool,
    focus: bool,
    query: String,
    case_sensitive: bool,
    /// The text read so far, for the PDF of `text_generation`.
    pages: Vec<Option<PageText>>,
    text_generation: Option<u64>,
    rx: Option<Receiver<(u64, usize, usize, PageText)>>,
    /// Matches in page order, for `matched`'s (query, match case).
    matches: Vec<Match>,
    matched: (Vec<char>, bool),
    current: Option<usize>,
}

impl PdfFind {
    pub fn open(&mut self) {
        self.open = true;
        self.focus = true;
    }

    /// Reads the PDF's text when it isn't read yet (or the PDF changed) and
    /// takes in the pages read since the last frame.
    pub(super) fn poll(&mut self, ctx: &egui::Context, path: Option<&Path>, generation: u64) {
        if self.text_generation != Some(generation)
            && let Some(path) = path
        {
            let (tx, rx) = mpsc::channel();
            let (path, c) = (path.to_path_buf(), ctx.clone());
            let spawned = std::thread::Builder::new().name("pdf-text".into()).spawn(move || read_text(path, generation, tx, c));
            if spawned.is_ok() {
                self.rx = Some(rx);
                self.text_generation = Some(generation);
                // The old text stays searchable until the new pages come in.
            }
        }
        let Some(rx) = &self.rx else { return };
        let mut changed = false;
        while let Ok((g, i, n, text)) = rx.try_recv() {
            if Some(g) != self.text_generation {
                continue;
            }
            self.pages.resize(n, None);
            let (q, cs) = (self.matched.0.clone(), self.matched.1);
            self.matches.retain(|m| m.page != i);
            let at = self.matches.partition_point(|m| m.page < i);
            let found = find_in_page(i, &text, &q, cs);
            self.matches.splice(at..at, found);
            self.pages[i] = Some(text);
            changed = true;
        }
        if changed && let Some(c) = self.current {
            self.current = (!self.matches.is_empty()).then(|| c.min(self.matches.len() - 1));
        }
    }

    /// The text of a page, once it has been read.
    pub(super) fn page_text(&self, page: usize) -> Option<&PageText> {
        self.pages.get(page)?.as_ref()
    }

    /// Another PDF was opened: the text read so far isn't its text.
    pub(super) fn forget_text(&mut self) {
        self.pages.clear();
    }

    fn search(&mut self, from_page: usize) {
        let q = normalize(&self.query, self.case_sensitive);
        self.matches = self.pages.iter().enumerate().filter_map(|(i, p)| p.as_ref().map(|p| (i, p))).flat_map(|(i, p)| find_in_page(i, p, &q, self.case_sensitive)).collect();
        self.matched = (q, self.case_sensitive);
        self.current = if self.matches.is_empty() { None } else { Some(self.matches.iter().position(|m| m.page >= from_page).unwrap_or(0)) };
    }

    /// Moves to the next (or previous) match: the place to scroll to,
    /// (page, y from the page top).
    pub fn step(&mut self, backwards: bool) -> Option<(usize, f32)> {
        let n = self.matches.len();
        if n == 0 {
            return None;
        }
        let c = match self.current {
            None => 0,
            Some(c) if backwards => (c + n - 1) % n,
            Some(c) => (c + 1) % n,
        };
        self.current = Some(c);
        self.target()
    }

    /// Goes to the first match from `from_page` on when none is current yet:
    /// the query was typed before the pages with its matches were read.
    fn pick_match(&mut self, from_page: usize) -> Option<(usize, f32)> {
        if self.current.is_some() {
            return None;
        }
        let all_read = self.pages.iter().all(Option::is_some);
        self.current = self.matches.iter().position(|m| m.page >= from_page).or((all_read && !self.matches.is_empty()).then_some(0));
        self.target()
    }

    fn target(&self) -> Option<(usize, f32)> {
        let m = self.matches.get(self.current?)?;
        Some((m.page, m.rects.first().map_or(0.0, |r| r.center().y)))
    }

    /// The bar, above the pages. Returns where to scroll when the current
    /// match changed.
    pub fn bar(&mut self, ui: &mut egui::Ui, path: Option<&Path>, generation: u64, current_page: usize) -> Option<(usize, f32)> {
        self.poll(ui.ctx(), path, generation);
        let mut scroll = self.pick_match(current_page);
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut self.query).hint_text("Find in PDF").desired_width(160.0));
            if self.focus {
                r.request_focus();
                self.focus = false;
            }
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let escape = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape));
            let shift = ui.input(|i| i.modifiers.shift);
            if normalize(&self.query, self.case_sensitive) != self.matched.0 || self.case_sensitive != self.matched.1 {
                self.search(current_page);
                scroll = self.target();
            }
            let reading = self.pages.is_empty() || self.pages.iter().any(Option::is_none);
            let label = match (self.current, self.matches.len()) {
                _ if self.matched.0.is_empty() => String::new(),
                (Some(c), n) => format!("{} / {n}", c + 1),
                (None, _) => "Not found".into(),
            };
            ui.weak(label);
            if reading {
                ui.spinner().on_hover_text("Reading the PDF's text…");
            }
            if ui.button("⏶").on_hover_text(crate::keymap::hint(ui.ctx(), "Previous (Shift+Enter)", crate::keymap::Command::FindPrevious)).clicked() || (enter && shift) {
                scroll = self.step(true);
            }
            if ui.button("⏷").on_hover_text(crate::keymap::hint(ui.ctx(), "Next (Enter)", crate::keymap::Command::FindNext)).clicked() || (enter && !shift) {
                scroll = self.step(false);
            }
            if enter {
                r.request_focus();
            }
            ui.toggle_value(&mut self.case_sensitive, "Aa").on_hover_text("Match case");
            if ui.button("✖").on_hover_text("Close (Esc)").clicked() || escape {
                self.open = false;
            }
        });
        scroll
    }

    /// Highlights the matches on one page, drawn at `r` with `zoom`.
    pub fn paint(&self, painter: &egui::Painter, page: usize, r: Rect, zoom: f32) {
        if !self.open {
            return;
        }
        let from = self.matches.partition_point(|m| m.page < page);
        for (k, m) in self.matches[from..].iter().enumerate().take_while(|(_, m)| m.page == page) {
            let current = self.current == Some(from + k);
            let fill = if current { Color32::from_rgba_unmultiplied(255, 140, 0, 130) } else { Color32::from_rgba_unmultiplied(255, 220, 0, 90) };
            for b in &m.rects {
                let rr = Rect::from_min_max(r.min + b.min.to_vec2() * zoom, r.min + b.max.to_vec2() * zoom).expand(1.0);
                painter.rect_filled(rr, 2.0, fill);
            }
        }
    }
}

/// A one-page PDF with two lines in Helvetica (no TeX needed).
#[cfg(test)]
pub fn tiny_pdf() -> Vec<u8> {
    let content = "BT /F1 12 Tf 72 720 Td (Hello brave world) Tj 0 -20 Td (second line) Tj ET";
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>".to_string(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
    ];
    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (i, o) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.push_str(&format!("{} 0 obj\n{o}\nendobj\n", i + 1));
    }
    let xref = out.len();
    out.push_str(&format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1));
    for o in offsets {
        out.push_str(&format!("{o:010} 00000 n \n"));
    }
    out.push_str(&format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1));
    out.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &mut PageText, words: &[&str], y: f32) {
        let mut x = 0.0;
        for w in words {
            for c in w.chars() {
                text.push_glyph(&c.to_string(), Rect::from_min_max(Pos2::new(x, y), Pos2::new(x + 5.0, y + 10.0)));
                x += 5.0;
            }
            x += 4.0; // a word gap
        }
    }

    #[test]
    fn spaces_come_from_gaps_and_new_lines() {
        let mut t = PageText::default();
        line(&mut t, &["Hello", "world"], 0.0);
        line(&mut t, &["again"], 20.0);
        assert_eq!(t.chars.iter().collect::<String>(), "Hello world again");
        assert_eq!(t.chars.len(), t.rects.len());
    }

    #[test]
    fn finds_matches_ignoring_case_and_across_lines() {
        let mut t = PageText::default();
        line(&mut t, &["The", "Spine", "of"], 0.0);
        line(&mut t, &["the", "book"], 20.0);
        let ms = find_in_page(3, &t, &normalize("the", false), false);
        assert_eq!(ms.len(), 2);
        assert_eq!(ms[0].page, 3);
        assert_eq!(find_in_page(0, &t, &normalize("the", true), true).len(), 1);
        let across = find_in_page(0, &t, &normalize("of  the", false), false);
        assert_eq!(across.len(), 1);
        assert_eq!(across[0].rects.len(), 2, "one box per line");
        assert!(find_in_page(0, &t, &normalize("  ", false), false).is_empty());
    }

    #[test]
    fn ligatures_split_into_letters() {
        let mut t = PageText::default();
        t.push_glyph("e", Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(5.0, 10.0)));
        t.push_glyph("\u{FB03}", Rect::from_min_max(Pos2::new(5.0, 0.0), Pos2::new(14.0, 10.0)));
        assert_eq!(t.chars.iter().collect::<String>(), "effi");
        assert_eq!(find_in_page(0, &t, &normalize("ffi", false), false).len(), 1);
    }

    #[test]
    fn reads_words_and_where_they_are_from_a_pdf() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.pdf");
        std::fs::write(&path, tiny_pdf()).unwrap();
        let (tx, rx) = mpsc::channel();
        read_text(path, 7, tx, egui::Context::default());
        let (generation, page, pages, text) = rx.recv().unwrap();
        assert_eq!((generation, page, pages), (7, 0, 1));
        assert_eq!(text.chars.iter().collect::<String>(), "Hello brave world second line");
        let ms = find_in_page(0, &text, &normalize("BRAVE", false), false);
        assert_eq!(ms.len(), 1);
        let r = ms[0].rects[0];
        // x from 72 pt, on the first line 72 pt below the top (792 - 720).
        assert!(r.min.x > 90.0 && r.max.x < 200.0, "{r:?}");
        assert!(r.min.y > 60.0 && r.max.y < 80.0 && r.min.y < 72.0 && r.max.y > 72.0, "{r:?}");
        let second = find_in_page(0, &text, &normalize("second", false), false);
        assert!(second[0].rects[0].center().y > r.center().y + 15.0, "the second line is lower");
    }

    #[test]
    fn goes_to_a_match_read_after_typing() {
        let mut t = PageText::default();
        line(&mut t, &["a"], 0.0);
        let mut f = PdfFind { query: "a".into(), pages: vec![None, None], ..Default::default() };
        f.search(1);
        assert_eq!(f.pick_match(1), None, "nothing read yet");
        f.pages[0] = Some(t);
        f.matches = find_in_page(0, f.pages[0].as_ref().unwrap(), &['a'], false);
        assert_eq!(f.pick_match(1), None, "page 2 may still have one");
        f.pages[1] = Some(PageText::default());
        assert_eq!(f.pick_match(1).map(|t| t.0), Some(0));
        assert_eq!(f.pick_match(1), None, "only once");
    }

    #[test]
    fn steps_wrap_around() {
        let mut f = PdfFind::default();
        let mut t = PageText::default();
        line(&mut t, &["a", "b", "a"], 0.0);
        f.pages = vec![None, Some(t)];
        f.query = "a".into();
        f.search(0);
        assert_eq!(f.current, Some(0));
        f.step(false);
        assert_eq!(f.current, Some(1));
        assert_eq!(f.step(false).map(|t| t.0), Some(1));
        assert_eq!(f.current, Some(0), "wraps to the first");
        f.step(true);
        assert_eq!(f.current, Some(1), "and back to the last");
    }
}
