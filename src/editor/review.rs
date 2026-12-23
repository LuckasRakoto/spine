//! A change the chatbot made: what it was, to show it, keep it or undo it.

use super::*;

/// A passage the chatbot changed: where, and what it was, to show the
/// change in the editor (added words highlighted, a mark where words went)
/// and undo it.
#[derive(Clone, Debug, PartialEq)]
pub struct Review {
    /// The new passage in the text (bytes).
    pub range: Range<usize>,
    pub original: String,
    /// Added words, in the text (bytes).
    pub added: Vec<Range<usize>>,
    /// Where words were taken out, and which.
    pub removed: Vec<(usize, String)>,
}

impl Review {
    /// The change from `original` to `new`, which now starts at `start`.
    pub fn new(start: usize, original: &str, new: &str) -> Self {
        use crate::assistant::Change;
        let (mut at, mut added, mut removed) = (start, Vec::new(), Vec::new());
        for (k, t) in crate::assistant::word_diff(original, new) {
            match k {
                Change::Same => at += t.len(),
                Change::Added => {
                    added.push(at..at + t.len());
                    at += t.len();
                }
                Change::Removed => removed.push((at, t)),
            }
        }
        Review { range: start..start + new.len(), original: original.to_string(), added, removed }
    }
}

impl Editor {
    /// Put `new` in place of the passage `old` in the active document (the
    /// occurrence nearest the selection) and select it. False when the
    /// passage isn't there (any more).
    pub fn replace_passage(&mut self, old: &str, new: &str) -> bool {
        let Some(doc) = self.active_doc_mut() else { return false };
        if old.is_empty() {
            return false;
        }
        let near = doc.selection.start;
        let Some(start) = doc.text.match_indices(old).map(|(i, _)| i).min_by_key(|i| i.abs_diff(near)) else { return false };
        doc.selection = start..start + old.len();
        if !self.replace_selection(new) {
            return false;
        }
        if let Some(doc) = self.active_doc_mut() {
            doc.review = Some(Review::new(start, old, new));
        }
        true
    }

    /// Keep the chatbot's change (stop showing it) or undo it.
    pub fn end_review(&mut self, undo: bool) {
        let Some(doc) = self.active_doc_mut() else { return };
        let Some(r) = doc.review.take() else { return };
        if undo && r.range.end <= doc.text.len() && doc.text.is_char_boundary(r.range.start) && doc.text.is_char_boundary(r.range.end) {
            doc.selection = r.range.clone();
            self.replace_selection(&r.original);
        }
    }
}
