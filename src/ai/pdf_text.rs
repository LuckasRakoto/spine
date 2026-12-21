//! The text of a PDF, read glyph by glyph into lines and paragraphs, for the
//! AI overview of a paper.

use super::*;

/// The text of a PDF, page by page, as it appears in the content streams.
pub fn pdf_text(path: &Path) -> Result<String, String> {
    use hayro::hayro_interpret::{Context, InterpreterCache, InterpreterSettings, TransformExt, interpret_page};
    use hayro::hayro_syntax::Pdf;
    use hayro::kurbo::Rect;

    let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let pdf = Pdf::new(data).map_err(|e| format!("Couldn't read the PDF: {e:?}"))?;
    let cache = InterpreterCache::new();
    let mut out = String::new();
    for page in pdf.pages().iter() {
        let (w, h) = page.render_dimensions();
        let mut ctx = Context::new(page.initial_transform(true).to_kurbo(), Rect::new(0.0, 0.0, w as f64, h as f64), &cache, page.xref(), InterpreterSettings::default());
        let mut sink = TextSink::default();
        interpret_page(page, &mut ctx, &mut sink);
        out.push_str(sink.text.trim());
        out.push_str("\n\n");
        // Far more than is ever sent.
        if out.len() > 8 * MAX_PAPER_CHARS {
            break;
        }
    }
    if out.split_whitespace().count() < 50 {
        return Err("The PDF has almost no text to read: it may be a scan. Run it through OCR, then attach it again.".into());
    }
    Ok(out)
}

/// A drawing device that keeps only the text, guessing spaces and line
/// breaks from where glyphs land.
#[derive(Default)]
pub(super) struct TextSink {
    pub(super) text: String,
    /// Right edge and baseline of the previous glyph, and its font size.
    last: Option<(f64, f64, f64)>,
}

impl TextSink {
    pub(super) fn push_glyph(&mut self, s: &str, x0: f64, x1: f64, y: f64, em: f64) {
        if s.chars().all(char::is_whitespace) {
            if !self.text.ends_with([' ', '\n']) && !self.text.is_empty() {
                self.text.push(' ');
            }
            self.last = Some((x1, y, em));
            return;
        }
        if let Some((last_x, last_y, last_em)) = self.last {
            let size = em.max(last_em);
            let gap = x0 - last_x;
            if (y - last_y).abs() > 0.5 * size || gap < -2.0 * size {
                self.text.push('\n');
            } else if gap > 0.15 * size && !self.text.ends_with([' ', '\n']) {
                self.text.push(' ');
            }
        }
        self.text.extend(s.chars().filter(|c| !c.is_control()));
        self.last = Some((x1, y, em));
    }
}

impl<'a> hayro::hayro_interpret::Device<'a> for TextSink {
    fn draw_glyph_run(&mut self, run: &hayro::hayro_interpret::font::GlyphRun<'_, 'a>, props: hayro::hayro_interpret::DrawProps<'a>, _: &hayro::hayro_interpret::DrawMode) {
        use hayro::hayro_interpret::font::Glyph;
        use hayro::hayro_interpret::hayro_cmap::BfString;
        use hayro::kurbo::{Point, Shape};
        for g in run.glyphs() {
            let Some(u) = g.as_unicode() else { continue };
            let s = match u {
                BfString::Char(c) => c.to_string(),
                BfString::String(s) => s,
            };
            let m = props.transform * g.transform();
            let [a, b, c, d, _, _] = m.as_coeffs();
            // Glyph space is 1000 units per em.
            let em = (a * d - b * c).abs().sqrt() * 1000.0;
            if em < 1e-3 {
                continue;
            }
            let (gx0, gx1) = match &**g {
                Glyph::Outline(o) => {
                    let bb = o.outline().bounding_box();
                    if bb.width() > 0.0 { (bb.x0, bb.x1) } else { (0.0, 500.0) }
                }
                Glyph::Type3(t) => (0.0, t.advance_width().map_or(500.0, f64::from)),
            };
            let p0 = m * Point::new(gx0, 0.0);
            let p1 = m * Point::new(gx1, 0.0);
            self.push_glyph(&s, p0.x.min(p1.x), p0.x.max(p1.x), p0.y, em);
        }
    }

    fn draw_path(&mut self, _: &hayro::kurbo::BezPath, _: hayro::hayro_interpret::DrawProps<'a>, _: &hayro::hayro_interpret::DrawMode) {}
    fn push_clip_path(&mut self, _: &hayro::hayro_interpret::ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<hayro::hayro_interpret::SoftMask<'a>>, _: hayro::hayro_interpret::BlendMode, _: bool, _: bool) {}
    fn draw_image(&mut self, _: hayro::hayro_interpret::Image<'a, '_>, _: hayro::hayro_interpret::ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}
