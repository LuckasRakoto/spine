//! What a link points to: the source of the bibliography, heading, equation
//! or caption at a place of a page, so it can be highlighted after the jump.

use super::find::PageText;
use super::links::Place;
use super::select::{Line, lines};
use egui::Rect;

/// Lines starting this much further right (points) are indented.
const INDENT: f32 = 3.0;
/// Longer than any source: the page wasn't understood, so stop there.
const MAX_LINES: usize = 25;

/// The box around what starts at `place`. `sources` is where the sources of
/// the bibliography start: one ends where the next begins. `None` when the
/// place is a whole page, or has no text (a scan).
pub(super) fn entry_at(text: &PageText, place: &Place, sources: &[Place]) -> Option<Rect> {
    let y = place.y?;
    let x = place.x.unwrap_or(0.0);
    let lines = lines(text);
    let (start, first) = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.rect.center().y > y - 1.0 && l.rect.max.x > x + INDENT)
        // The next line down; of the columns, the one the place is in.
        .min_by(|(_, a), (_, b)| {
            let distance = |l: &Line| l.rect.center().y - y + 0.1 * (l.rect.min.x - x).abs();
            distance(a).total_cmp(&distance(b))
        })?;
    let next = sources
        .iter()
        .filter(|s| place.source && s.page == place.page && s.x.zip(place.x).is_none_or(|(a, b)| (a - b).abs() < INDENT))
        .filter_map(|s| s.y)
        .filter(|s| *s > y + 1.0)
        .min_by(f32::total_cmp);

    let mut found = first.rect;
    let mut last = first.rect;
    let mut spacing: Option<f32> = None;
    let mut hanging = false;
    let mut rows = 1;
    for l in &lines[start + 1..] {
        let r = l.rect;
        let down = r.center().y - last.center().y;
        let height = last.height().max(r.height());
        if down.abs() < height * 0.5 {
            // The rest of the same line, after a wide gap.
            if r.min.x < last.max.x || r.min.x - last.max.x > height * 4.0 {
                break;
            }
        } else {
            let indented = r.min.x > first.rect.min.x + INDENT;
            // The text goes on below, evenly spaced (up to double spacing).
            let far = down > spacing.map_or(height * 2.6, |s| s * 1.3);
            // Sources mostly have all their lines but the first indented.
            // Anything else at the margin, or in another size, is the text
            // after a heading.
            let same_size = (r.height() - last.height()).abs() < height * 0.2;
            let belongs = if place.source { indented || !hanging } else { indented && same_size };
            if down < 0.0 || far || !belongs || next.is_some_and(|n| r.center().y > n) || rows == MAX_LINES {
                break;
            }
            spacing.get_or_insert(down);
            hanging |= indented;
            rows += 1;
        }
        found = found.union(r);
        last = r;
    }
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    /// Adds a line of 5 x 10 characters starting at (x, y).
    fn line(text: &mut PageText, s: &str, x: f32, y: f32) {
        for (i, c) in s.chars().enumerate().filter(|(_, c)| *c != ' ') {
            let min = pos2(x + 5.0 * i as f32, y);
            text.push_glyph(&c.to_string(), Rect::from_min_size(min, vec2(5.0, 10.0)));
        }
    }

    fn place(x: f32, y: f32, source: bool) -> Place {
        Place { page: 0, x: Some(x), y: Some(y), source }
    }

    fn rows(r: Option<Rect>) -> (f32, f32) {
        let r = r.unwrap();
        (r.min.y, r.max.y)
    }

    #[test]
    fn a_source_is_highlighted_with_its_indented_lines() {
        let mut t = PageText::default();
        line(&mut t, "[1] First source, long", 50.0, 100.0);
        line(&mut t, "enough for two lines", 70.0, 112.0);
        line(&mut t, "[2] Second source", 50.0, 130.0);
        line(&mut t, "42", 150.0, 400.0);
        // The file doesn't say these are sources: the indent shows it.
        assert_eq!(entry_at(&t, &place(50.0, 96.0, false), &[]), Some(Rect::from_min_max(pos2(50.0, 100.0), pos2(170.0, 122.0))));
        assert_eq!(rows(entry_at(&t, &place(50.0, 126.0, true), &[])), (130.0, 140.0), "not the page number");
    }

    #[test]
    fn a_source_without_indent_ends_where_the_next_begins() {
        let mut t = PageText::default();
        line(&mut t, "First source, long", 50.0, 100.0);
        line(&mut t, "enough for two lines", 50.0, 112.0);
        line(&mut t, "Second source", 50.0, 124.0);
        let sources = [place(50.0, 96.0, true), place(50.0, 122.0, true)];
        assert_eq!(rows(entry_at(&t, &sources[0], &sources)), (100.0, 122.0));
        assert_eq!(rows(entry_at(&t, &sources[1], &sources)), (124.0, 134.0));
    }

    #[test]
    fn a_source_stays_in_its_column() {
        let mut t = PageText::default();
        line(&mut t, "left column text", 50.0, 100.0);
        line(&mut t, "Left source", 50.0, 112.0);
        line(&mut t, "Right source", 200.0, 100.0);
        line(&mut t, "goes on", 210.0, 112.0);
        assert_eq!(entry_at(&t, &place(200.0, 98.0, true), &[]), Some(Rect::from_min_max(pos2(200.0, 100.0), pos2(260.0, 122.0))));
        let left = entry_at(&t, &place(50.0, 110.0, true), &[]).unwrap();
        assert_eq!((left.min.y, left.max.x), (112.0, 105.0));
    }

    #[test]
    fn a_heading_is_highlighted_without_the_text_after_it() {
        let mut t = PageText::default();
        line(&mut t, "2", 50.0, 100.0);
        line(&mut t, "Methods", 75.0, 100.0);
        line(&mut t, "The text begins here", 50.0, 118.0);
        assert_eq!(entry_at(&t, &place(50.0, 95.0, false), &[]), Some(Rect::from_min_max(pos2(50.0, 100.0), pos2(110.0, 110.0))));
    }

    #[test]
    fn a_heading_is_highlighted_without_an_equation_below_it() {
        let mut t = PageText::default();
        for (i, c) in "Methods".chars().enumerate() {
            t.push_glyph(&c.to_string(), Rect::from_min_size(pos2(50.0 + 8.0 * i as f32, 100.0), vec2(8.0, 15.0)));
        }
        line(&mut t, "x=1", 150.0, 122.0);
        assert_eq!(rows(entry_at(&t, &place(50.0, 95.0, false), &[])), (100.0, 115.0));
    }

    #[test]
    fn whole_pages_and_scans_have_nothing_to_highlight() {
        let mut t = PageText::default();
        assert_eq!(entry_at(&t, &place(0.0, 10.0, true), &[]), None);
        line(&mut t, "Text", 50.0, 100.0);
        assert_eq!(entry_at(&t, &Place { page: 0, x: None, y: None, source: false }, &[]), None);
    }
}
