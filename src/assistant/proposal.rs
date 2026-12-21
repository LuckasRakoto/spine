//! Changes the chatbot proposes: a word-by-word diff of the passage, in hunks
//! that can each be kept or dropped.

use super::*;

/// A part of a word-by-word comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Same,
    Removed,
    Added,
}

/// A code block that rewrites a passage the student sent: what it changes.
#[derive(Clone, Debug, PartialEq)]
pub struct Proposal {
    /// The passage as it was sent (what "Replace" looks for in the editor).
    pub original: String,
    pub diff: Vec<(Change, String)>,
}

impl Proposal {
    /// The changes: ranges of `diff` with no unchanged part in them.
    pub fn hunks(&self) -> Vec<Range<usize>> {
        let mut out: Vec<Range<usize>> = Vec::new();
        for (i, (k, _)) in self.diff.iter().enumerate() {
            if *k == Change::Same {
                continue;
            }
            match out.last_mut() {
                Some(r) if r.end == i => r.end = i + 1,
                _ => out.push(i..i + 1),
            }
        }
        out
    }

    /// The passage with the changes kept (`keep[h]` for hunk `h`; missing
    /// ones are kept) and the others left as they were.
    pub fn apply(&self, keep: &[bool]) -> String {
        let hunks = self.hunks();
        let mut out = String::new();
        for (i, (k, t)) in self.diff.iter().enumerate() {
            let h = hunks.iter().position(|r| r.contains(&i));
            let kept = h.is_none_or(|h| keep.get(h).copied().unwrap_or(true));
            match k {
                Change::Same => out.push_str(t),
                Change::Added if kept => out.push_str(t),
                Change::Removed if !kept => out.push_str(t),
                _ => {}
            }
        }
        out
    }
}

/// Words, runs of spaces, and single other characters (so `\emph{x}` compares
/// as `\`, `emph`, `{`, `x`, `}`).
pub(super) fn tokens(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let class = |c: char| if c.is_alphanumeric() || c == '\'' || c == '’' { 1 } else if c.is_whitespace() { 2 } else { 3 };
    let mut prev: Option<u8> = None;
    for (i, c) in s.char_indices() {
        let k = class(c);
        if prev.is_some_and(|p| p != k || k == 3) {
            out.push(&s[start..i]);
            start = i;
        }
        prev = Some(k);
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

/// Comparisons bigger than this (tokens × tokens, after the common start and
/// end) are shown as a whole replacement.
pub(super) const MAX_DIFF_CELLS: usize = 2_000_000;

/// How `new` differs from `old`, word by word (the longest common subsequence
/// of their tokens); neighbouring parts of the same kind are merged.
pub fn word_diff(old: &str, new: &str) -> Vec<(Change, String)> {
    let (a, b) = (tokens(old), tokens(new));
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..].iter().rev().zip(b[prefix..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (ma, mb) = (&a[prefix..a.len() - suffix], &b[prefix..b.len() - suffix]);
    let mut parts: Vec<(Change, &str)> = a[..prefix].iter().map(|t| (Change::Same, *t)).collect();
    if ma.len() * mb.len() > MAX_DIFF_CELLS {
        parts.extend(ma.iter().map(|t| (Change::Removed, *t)));
        parts.extend(mb.iter().map(|t| (Change::Added, *t)));
    } else {
        // lcs[i][j]: common tokens of ma[i..] and mb[j..].
        let w = mb.len() + 1;
        let mut lcs = vec![0u32; (ma.len() + 1) * w];
        for i in (0..ma.len()).rev() {
            for j in (0..mb.len()).rev() {
                lcs[i * w + j] = if ma[i] == mb[j] { lcs[(i + 1) * w + j + 1] + 1 } else { lcs[(i + 1) * w + j].max(lcs[i * w + j + 1]) };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < ma.len() || j < mb.len() {
            if i < ma.len() && j < mb.len() && ma[i] == mb[j] {
                parts.push((Change::Same, ma[i]));
                i += 1;
                j += 1;
            } else if i < ma.len() && (j == mb.len() || lcs[(i + 1) * w + j] >= lcs[i * w + j + 1]) {
                // What goes, before what comes in its place.
                parts.push((Change::Removed, ma[i]));
                i += 1;
            } else {
                parts.push((Change::Added, mb[j]));
                j += 1;
            }
        }
    }
    parts.extend(a[a.len() - suffix..].iter().map(|t| (Change::Same, *t)));
    // Neighbouring parts of the same kind are joined.
    let mut merged: Vec<(Change, String)> = Vec::new();
    for (k, t) in parts {
        match merged.last_mut() {
            Some((last, text)) if *last == k => text.push_str(t),
            _ => merged.push((k, t.to_string())),
        }
    }
    merged
}

/// The passage among `attachments` that `code` rewrites, compared word by
/// word; `None` when the code is something else (new LaTeX, an example) or
/// changes nothing. Cut passages (ending in "…") aren't compared.
pub fn proposal(attachments: &[Attachment], code: &str) -> Option<Proposal> {
    let words = |s: &str| tokens(s).iter().filter(|t| !t.trim().is_empty()).count();
    attachments
        .iter()
        .filter(|a| !a.text.ends_with('…') && !a.text.trim().is_empty() && a.text.trim() != code.trim())
        .filter_map(|a| {
            let original = a.text.trim_end_matches('\n');
            let diff = word_diff(original, code);
            let same: usize = diff.iter().filter(|(k, _)| *k == Change::Same).map(|(_, t)| words(t)).sum();
            // Mostly the same words: a rewrite of this passage.
            let score = same as f32 / words(original).max(words(code)).max(1) as f32;
            (score >= 0.5).then(|| (score, Proposal { original: original.to_string(), diff }))
        })
        .max_by(|x, y| x.0.total_cmp(&y.0))
        .map(|(_, p)| p)
}
