//! Text helpers: converting between byte and character offsets, finding
//! lines, and find / replace.

use super::*;

pub fn char_to_byte(text: &str, char_idx: usize) -> usize {
    text.char_indices().nth(char_idx).map(|(b, _)| b).unwrap_or(text.len())
}

pub fn byte_to_char(text: &str, byte_idx: usize) -> usize {
    text[..byte_idx.min(text.len())].chars().count()
}

/// Byte offset of the start of 1-based `line` (clamped to the end).
pub fn line_start_byte(text: &str, line: usize) -> usize {
    if line <= 1 {
        return 0;
    }
    let mut n = 1;
    for (i, b) in text.bytes().enumerate() {
        if b == b'\n' {
            n += 1;
            if n == line {
                return i + 1;
            }
        }
    }
    text.len()
}

/// 1-based line of a byte offset.
pub fn line_of_byte(text: &str, byte: usize) -> usize {
    text.as_bytes()[..byte.min(text.len())].iter().filter(|&&b| b == b'\n').count() + 1
}

/// Find the next (or previous) match of `query` starting at byte `from`.
/// Wraps around the document.
pub fn find(text: &str, query: &str, from: usize, case_sensitive: bool, backwards: bool) -> Option<Range<usize>> {
    if query.is_empty() {
        return None;
    }
    let (hay, needle) = if case_sensitive {
        (text.to_string(), query.to_string())
    } else {
        (text.to_lowercase(), query.to_lowercase())
    };
    // Lower-casing can change byte lengths for some scripts; fall back to exact search then.
    let (hay, needle) = if hay.len() == text.len() { (hay, needle) } else { (text.to_string(), query.to_string()) };
    let from = from.min(hay.len());
    let found = if backwards {
        hay[..from].rfind(&needle).or_else(|| hay.rfind(&needle))
    } else {
        hay[from..].find(&needle).map(|i| i + from).or_else(|| hay.find(&needle))
    }?;
    Some(found..found + needle.len())
}

pub fn count_matches(text: &str, query: &str, case_sensitive: bool) -> usize {
    if query.is_empty() {
        return 0;
    }
    if case_sensitive { text.matches(query).count() } else { text.to_lowercase().matches(&query.to_lowercase()).count() }
}

pub fn replace_all(text: &str, query: &str, replacement: &str, case_sensitive: bool) -> (String, usize) {
    if query.is_empty() {
        return (text.to_string(), 0);
    }
    let mut out = String::with_capacity(text.len());
    let mut count = 0;
    let mut pos = 0;
    // Searching from offset 0 of the remaining slice never wraps around.
    while let Some(r) = find(&text[pos..], query, 0, case_sensitive, false) {
        out.push_str(&text[pos..pos + r.start]);
        out.push_str(replacement);
        pos += r.end;
        count += 1;
        if pos >= text.len() {
            break;
        }
    }
    out.push_str(&text[pos..]);
    (out, count)
}

/// The char boundary at or just before `at`.
pub fn floor_boundary(text: &str, at: usize) -> usize {
    (0..=at.min(text.len())).rev().find(|&i| text.is_char_boundary(i)).unwrap_or(0)
}

impl Editor {
    /// Give an open file a new text (a change made across the project), as
    /// one undo step.
    pub fn set_text(&mut self, idx: usize, text: String) {
        let Some(doc) = self.docs.get_mut(idx) else { return };
        let now = Instant::now();
        track(doc, now);
        doc.cursor = floor_boundary(&text, doc.cursor);
        doc.selection = floor_boundary(&text, doc.selection.start)..floor_boundary(&text, doc.selection.end);
        doc.text = text;
        doc.dirty = true;
        doc.last_edit = Some(now);
        doc.review = None;
        doc.history.break_group();
        track(doc, now);
        doc.snippet = None;
    }
}
