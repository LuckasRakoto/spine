//! Selecting text with the highlighter or the mouse tool: which line and character of a page
//! the pointer is at, and the boxes covering a selection, one per line.

use super::find::PageText;
use egui::{Pos2, Rect, pos2};
use std::ops::Range;

/// A line of text, or the part of one in a column or table cell.
pub(super) struct Line {
    chars: Range<usize>,
    pub rect: Rect,
}

/// The lines of a page, in reading order.
pub(super) fn lines(text: &PageText) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    for (i, r) in text.rects.iter().enumerate().filter(|(_, r)| r.is_positive()) {
        if let Some(l) = out.last_mut() {
            let h = l.rect.height().max(r.height());
            let gap = r.min.x - l.rect.max.x;
            if (l.rect.center().y - r.center().y).abs() < h * 0.5 && gap < h * 1.5 && gap > -h * 2.0 {
                l.chars.end = i + 1;
                l.rect = l.rect.union(*r);
                continue;
            }
        }
        out.push(Line { chars: i..i + 1, rect: *r });
    }
    out
}

/// Whether there is text at `p` (page coordinates), give or take `tolerance`.
pub(super) fn over_text(text: &PageText, p: Pos2, tolerance: f32) -> bool {
    lines(text).iter().any(|l| l.rect.expand(tolerance).contains(p))
}

/// The place between two characters nearest to `p`, as the index of the
/// character after it. `None` on a page without text.
pub(super) fn caret_at(text: &PageText, p: Pos2) -> Option<usize> {
    let i = char_at(text, p)?;
    Some(if p.x > text.rects[i].center().x { i + 1 } else { i })
}

/// The character nearest to `p`.
fn char_at(text: &PageText, p: Pos2) -> Option<usize> {
    let lines = lines(text);
    // A short line (the last of a paragraph) reaches as far as the lines
    // before and after it, so pointing past its end stays on it instead of
    // jumping to a longer line nearby or to the other column.
    let reach = |i: usize| {
        let own = lines[i].rect;
        let near = [i.checked_sub(1), Some(i + 1)].into_iter().flatten().filter_map(|k| lines.get(k)).map(|l| l.rect);
        near.filter(|r| r.x_range().intersects(own.x_range()) && (r.center().y - own.center().y).abs() < own.height() * 3.0)
            .fold(own, |a, r| Rect::from_x_y_ranges(a.x_range().union(r.x_range()), own.y_range()))
    };
    let nearest = (0..lines.len()).min_by(|&a, &b| {
        let distance = |i: usize| (reach(i).distance_sq_to_pos(p), lines[i].rect.distance_sq_to_pos(p));
        distance(a).partial_cmp(&distance(b)).unwrap_or(std::cmp::Ordering::Equal)
    })?;
    lines[nearest].chars.clone().filter(|&i| text.rects[i].is_positive()).min_by(|&a, &b| {
        let distance = |i: usize| text.rects[i].distance_sq_to_pos(p);
        distance(a).total_cmp(&distance(b))
    })
}

/// The word at `p`, or the one character when it isn't part of a word.
pub(super) fn word_at(text: &PageText, p: Pos2) -> Option<Range<usize>> {
    let mut at = char_at(text, p)?;
    if at > 0 && text.chars[at].is_whitespace() {
        at -= 1; // the space after a word is part of it here
    }
    let in_word = |c: &char| c.is_alphanumeric();
    if !in_word(&text.chars[at]) {
        return Some(at..at + 1);
    }
    let before = text.chars[..at].iter().rev().take_while(|c| in_word(c)).count();
    let after = text.chars[at..].iter().take_while(|c| in_word(c)).count();
    Some(at - before..at + after)
}

/// The line at `p`.
pub(super) fn line_at(text: &PageText, p: Pos2) -> Option<Range<usize>> {
    let at = char_at(text, p)?;
    lines(text).into_iter().map(|l| l.chars).find(|l| l.contains(&at))
}

/// The text between two carets, `from` before `to`, with a line break
/// wherever the page has one.
pub(super) fn text_between(text: &PageText, from: usize, to: usize) -> String {
    let mut out = String::new();
    let mut last: Option<Rect> = None;
    let mut space = false;
    for (c, r) in text.chars[from..to].iter().zip(&text.rects[from..to]) {
        if c.is_whitespace() {
            space = true;
            continue;
        }
        if let Some(l) = last {
            if (l.center().y - r.center().y).abs() > l.height().max(r.height()) * 0.5 {
                out.push('\n');
            } else if space {
                out.push(' ');
            }
        }
        space = false;
        out.push(*c);
        last = Some(*r);
    }
    out
}

/// The boxes covering the text between two carets, in either order: one per
/// line, `[x0, y0, x1, y1]`.
pub(super) fn selection(text: &PageText, a: usize, b: usize) -> Vec<[f32; 4]> {
    let (from, to) = (a.min(b), a.max(b));
    lines(text)
        .iter()
        .filter_map(|l| {
            let mut chars = text.rects.get(l.chars.start.max(from)..l.chars.end.min(to))?.iter().filter(|r| r.is_positive());
            let first = *chars.next()?;
            let x = chars.fold(first, |a, r| a.union(*r)).x_range();
            Some([x.min, l.rect.min.y, x.max, l.rect.max.y])
        })
        .collect()
}

/// The box around all of `rects`.
pub(super) fn around(rects: &[[f32; 4]]) -> [f32; 4] {
    let r = rects.iter().fold(Rect::NOTHING, |a, r| a.union(Rect::from_min_max(pos2(r[0], r[1]), pos2(r[2], r[3]))));
    [r.min.x, r.min.y, r.max.x, r.max.y]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Adds a line of 5 x 10 characters starting at (x, y).
    fn line(text: &mut PageText, s: &str, x: f32, y: f32) {
        for (i, c) in s.chars().enumerate().filter(|(_, c)| *c != ' ') {
            let min = pos2(x + 5.0 * i as f32, y);
            text.push_glyph(&c.to_string(), Rect::from_min_max(min, min + egui::vec2(5.0, 10.0)));
        }
    }

    /// Two columns; the left one ends with a short line.
    fn columns() -> PageText {
        let mut t = PageText::default();
        line(&mut t, "first line here", 0.0, 0.0);
        line(&mut t, "the end", 0.0, 12.0);
        line(&mut t, "second column ab", 95.0, 0.0);
        line(&mut t, "more text there", 95.0, 12.0);
        t
    }

    fn selected(t: &PageText, a: Pos2, b: Pos2) -> String {
        let (a, b) = (caret_at(t, a).unwrap(), caret_at(t, b).unwrap());
        t.chars[a.min(b)..a.max(b)].iter().collect()
    }

    #[test]
    fn text_is_found_under_the_pointer_and_between_words() {
        let t = columns();
        assert!(over_text(&t, pos2(12.0, 5.0), 0.0));
        assert!(over_text(&t, pos2(27.0, 5.0), 0.0), "the space between two words");
        assert!(!over_text(&t, pos2(85.0, 5.0), 1.0), "between the columns");
        assert!(!over_text(&t, pos2(60.0, 18.0), 1.0), "after the short line");
        assert!(!over_text(&PageText::default(), pos2(0.0, 0.0), 5.0));
        assert_eq!(caret_at(&PageText::default(), pos2(0.0, 0.0)), None);
    }

    #[test]
    fn selects_characters_in_either_direction() {
        let t = columns();
        assert_eq!(selected(&t, pos2(31.0, 5.0), pos2(49.0, 5.0)), "line");
        assert_eq!(selected(&t, pos2(49.0, 5.0), pos2(31.0, 5.0)), "line");
        let (a, b) = (caret_at(&t, pos2(31.0, 5.0)).unwrap(), caret_at(&t, pos2(49.0, 5.0)).unwrap());
        assert_eq!(selection(&t, b, a), vec![[30.0, 0.0, 50.0, 10.0]]);
        assert!(selection(&t, a, a).is_empty());
    }

    #[test]
    fn copied_text_keeps_the_lines_of_the_page() {
        let t = columns();
        assert_eq!(text_between(&t, 0, t.chars.len()), "first line here\nthe end\nsecond column ab\nmore text there");
        assert_eq!(text_between(&t, 5, 11), "line", "no space around it");
        assert_eq!(text_between(&t, 3, 3), "");
    }

    #[test]
    fn finds_the_word_and_the_line_at_a_point() {
        let mut t = columns();
        line(&mut t, "(see x)", 0.0, 40.0);
        let at = |r: Option<Range<usize>>| r.map(|r| text_between(&t, r.start, r.end)).unwrap();
        assert_eq!(at(word_at(&t, pos2(37.0, 5.0))), "line");
        assert_eq!(at(line_at(&t, pos2(37.0, 5.0))), "first line here", "not the other column");
        assert_eq!(at(word_at(&t, pos2(7.0, 45.0))), "see", "without the bracket");
        assert_eq!(at(word_at(&t, pos2(2.0, 45.0))), "(");
        let mut spaced = PageText::default();
        for (i, c) in ["a", "b", " ", "c"].iter().enumerate() {
            spaced.push_glyph(c, Rect::from_min_size(pos2(5.0 * i as f32, 0.0), egui::vec2(5.0, 10.0)));
        }
        assert_eq!(word_at(&spaced, pos2(12.0, 5.0)), Some(0..2), "on the space after it");
        assert_eq!(word_at(&PageText::default(), pos2(0.0, 0.0)), None);
    }

    #[test]
    fn a_selection_over_two_lines_has_a_box_on_each() {
        let t = columns();
        assert_eq!(selected(&t, pos2(31.0, 5.0), pos2(14.0, 17.0)), "line here the");
        let (a, b) = (caret_at(&t, pos2(31.0, 5.0)).unwrap(), caret_at(&t, pos2(14.0, 17.0)).unwrap());
        let boxes = selection(&t, a, b);
        assert_eq!(boxes, vec![[30.0, 0.0, 75.0, 10.0], [0.0, 12.0, 15.0, 22.0]]);
        assert_eq!(around(&boxes), [0.0, 0.0, 75.0, 22.0]);
    }

    #[test]
    fn pointing_past_a_short_line_selects_to_its_end() {
        let t = columns();
        assert_eq!(selected(&t, pos2(1.0, 17.0), pos2(70.0, 14.0)), "the end");
        assert_eq!(selected(&t, pos2(96.0, 5.0), pos2(200.0, 5.0)), "second column ab", "stays in its column");
    }
}
