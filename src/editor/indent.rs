//! Text edits the editor makes as you type: indenting and outdenting lines,
//! the indentation guides' levels, the next `\item` of a list and breaking a
//! line that runs past the edge.

use super::*;

/// How wide a tab is drawn, in spaces (egui's fixed tab width).
pub(super) const TAB_COLUMNS: usize = 4;

/// The width of a line's leading spaces and tabs, in columns.
pub(super) fn indent_columns(line: &str) -> usize {
    line.chars()
        .map_while(|c| match c {
            ' ' => Some(1),
            '\t' => Some(TAB_COLUMNS),
            _ => None,
        })
        .sum()
}

/// Tab (or Shift+Tab with `outdent`) on the selection `sel` (bytes) of
/// `text`; `spaces` is how many spaces a level is, or `None` for a tab.
/// Returns the new text and selection.
///
/// * Tab with a caret, or a selection within a line, inserts a tab, or
///   spaces up to the next multiple of `spaces` (replacing the selection).
/// * Tab with lines selected adds a level to each (not to blank ones).
/// * Shift+Tab takes a level (a tab, or up to a level of spaces) from the
///   caret's line or each selected line.
///
/// A selection ending at the start of a line leaves that line alone.
pub(super) fn indent(text: &str, sel: Range<usize>, outdent: bool, spaces: Option<usize>) -> (String, Range<usize>) {
    let unit = match spaces {
        Some(n) => " ".repeat(n.max(1)),
        None => "\t".to_string(),
    };
    let first = text[..sel.start].rfind('\n').map_or(0, |n| n + 1);
    let multi = text[sel.clone()].contains('\n');
    if !outdent && !multi {
        let insert = match spaces {
            Some(n) => {
                let col = indent_columns(&text[first..sel.start].replace(|c: char| c != '\t', " "));
                " ".repeat(n.max(1) - col % n.max(1))
            }
            None => unit,
        };
        let mut out = text.to_string();
        out.replace_range(sel.clone(), &insert);
        let caret = sel.start + insert.len();
        return (out, caret..caret);
    }
    // The lines it applies to: from `first`, through the line with the
    // selection's end (unless it's at that line's very start).
    let end = if multi && text[..sel.end].ends_with('\n') { sel.end - 1 } else { sel.end };
    let mut edits: Vec<(usize, usize, &str)> = Vec::new(); // (at, remove, insert)
    let mut ls = first;
    loop {
        let le = text[ls..].find('\n').map_or(text.len(), |n| ls + n);
        let line = &text[ls..le];
        if outdent {
            let remove = if line.starts_with('\t') {
                1
            } else {
                line.len() - line.trim_start_matches(' ').len()
            }
            .min(spaces.unwrap_or(TAB_COLUMNS).max(1));
            if remove > 0 {
                edits.push((ls, remove, ""));
            }
        } else if !line.trim_matches([' ', '\t']).is_empty() {
            edits.push((ls, 0, &unit));
        }
        if le >= end || le == text.len() {
            break;
        }
        ls = le + 1;
    }
    let mut out = text.to_string();
    for (at, remove, insert) in edits.iter().rev() {
        out.replace_range(*at..at + remove, insert);
    }
    // A position after an edit moves with the text; one inside removed
    // indentation goes to where it was.
    let moved = |p: usize| {
        let mut q = p as isize;
        for (at, remove, insert) in &edits {
            if p > *at {
                q += insert.len() as isize - (p - at).min(*remove) as isize;
            }
        }
        q as usize
    };
    (out, moved(sel.start)..moved(sel.end))
}

/// The indentation of each line in columns, for the guides, and the columns
/// one level takes in this text: the most common step between a line and a
/// more indented one after it (2 to 8 columns), or `fallback`. A blank line
/// is as indented as the less indented of its neighbours, so the guides go
/// through it.
pub(super) fn indent_levels(text: &str, fallback: usize) -> (Vec<usize>, usize) {
    let lines: Vec<Option<usize>> = text.split('\n').map(|l| (!l.trim_matches([' ', '\t', '\r']).is_empty()).then(|| indent_columns(l))).collect();
    let mut steps = [0usize; 9];
    let mut prev = 0;
    for &cols in lines.iter().flatten() {
        if cols > prev && cols - prev >= 2 && cols - prev <= 8 {
            steps[cols - prev] += 1;
        }
        prev = cols;
    }
    // The most common step; the smaller one on a tie.
    let unit = (2..=8).rev().max_by_key(|&s| steps[s]).filter(|&s| steps[s] > 0).unwrap_or(fallback).max(1);
    // Blank lines: the next non-blank line's indent, from the end.
    let mut next = vec![0; lines.len()];
    let mut after = 0;
    for (i, l) in lines.iter().enumerate().rev() {
        next[i] = after;
        if let Some(c) = l {
            after = *c;
        }
    }
    let mut before = 0;
    let levels = lines
        .iter()
        .enumerate()
        .map(|(i, l)| match l {
            Some(c) => {
                before = *c;
                *c
            }
            None => before.min(next[i]),
        })
        .collect();
    (levels, unit)
}

/// Is this line (without its indent) an `\item` (also `\item[…]`), and not
/// `\itemsep` or another command that starts the same way?
pub(super) fn is_item(body: &str) -> bool {
    body.strip_prefix("\\item").is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_alphabetic()))
}

/// Enter at byte `cursor` inside a list item: an `\item` line, or a line that
/// continues one (as the automatic line break makes). The text after the
/// cursor goes into a new `\item` at the item's indent. Enter on an `\item`
/// with nothing in it removes it instead, to leave the list. `None` means a
/// plain new line (not in an item, or the cursor before the `\item`).
/// Returns the new text and cursor.
pub fn continue_item(text: &str, cursor: usize) -> Option<(String, usize)> {
    let cursor = cursor.min(text.len());
    let line_start = text[..cursor].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[cursor..].find('\n').map_or(text.len(), |i| cursor + i);
    // This line, or the line above it in the same item, that starts with \item.
    let mut start = line_start;
    let item_line = loop {
        let end = text[start..].find('\n').map_or(text.len(), |i| start + i);
        let body = text[start..end].trim_start_matches([' ', '\t']);
        if is_item(body) {
            break start;
        }
        if body.is_empty() || body.starts_with("\\begin") || body.starts_with("\\end") || start == 0 {
            return None;
        }
        start = text[..start - 1].rfind('\n').map_or(0, |i| i + 1);
    };
    let line = &text[item_line..];
    let indent = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
    if item_line == line_start {
        if cursor < item_line + indent.len() + "\\item".len() {
            return None;
        }
        if text[line_start..line_end].trim() == "\\item" {
            let out = format!("{}{}", &text[..line_start], &text[line_end..]);
            return Some((out, line_start));
        }
    }
    let before = text[..cursor].trim_end_matches([' ', '\t']);
    if before.len() <= line_start {
        return None; // nothing before the cursor on this line
    }
    let after = text[cursor..].trim_start_matches([' ', '\t']);
    let head = format!("{before}\n{indent}\\item ");
    let cursor = head.len();
    Some((head + after, cursor))
}

/// A line break to make while typing: `with` (a new line and its
/// indentation) replaces the spaces at `at`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LineBreak {
    at: Range<usize>,
    with: String,
}

impl LineBreak {
    pub(super) fn apply(&self, text: &str) -> String {
        format!("{}{}{}", &text[..self.at.start], self.with, &text[self.at.end..])
    }

    /// Where a byte offset is after the break: it follows its text.
    pub(super) fn moved(&self, pos: usize) -> usize {
        if pos <= self.at.start { pos } else { self.at.start + self.with.len() + pos.saturating_sub(self.at.end) }
    }
}

/// The line at `cursor` (a byte offset), without its line ending.
fn line_range(text: &str, cursor: usize) -> Range<usize> {
    let cursor = cursor.min(text.len());
    let start = text[..cursor].rfind('\n').map_or(0, |i| i + 1);
    start..text[cursor..].find('\n').map_or(text.len(), |i| cursor + i)
}

/// How many characters of the line at `cursor` fit in `width`, each as wide
/// as it is drawn (a tab takes several columns).
pub(super) fn chars_that_fit(text: &str, cursor: usize, width: f32, mut char_width: impl FnMut(char) -> f32) -> usize {
    let mut x = 0.0;
    text[line_range(text, cursor)]
        .chars()
        .take_while(|&c| {
            x += char_width(c);
            x <= width
        })
        .count()
}

/// The line at `cursor` (a byte offset) is longer than `cols` characters:
/// break it at its last space within `cols`, like pressing Enter there, so
/// the word that crosses the edge moves down whole while it is typed.
/// The new line keeps the indentation, and continues a `%` comment so its
/// text doesn't end up in the PDF. None when the line fits or has no space
/// to break at.
pub(super) fn break_long_line(text: &str, cursor: usize, cols: usize) -> Option<LineBreak> {
    let Range { start, end } = line_range(text, cursor);
    let line = &text[start..end];
    if line.chars().count() <= cols {
        return None;
    }
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    // Where a comment starts: the first % not escaped as \%.
    let comment = line.char_indices().find(|&(i, c)| c == '%' && !line[..i].ends_with('\\')).map(|(i, _)| i);
    // Don't break inside the indentation or a leading "% ".
    let lead = match comment {
        Some(c) if c == indent => indent + line[indent..].len() - line[indent..].trim_start_matches(['%', ' ']).len(),
        _ => indent,
    };
    let at = line.char_indices().take(cols + 1).filter(|&(i, c)| c == ' ' && i > lead).map(|(i, _)| i).last()?;
    // Drop the spaces around the break.
    let a = line[..at].trim_end_matches(' ').len();
    let b = at + line[at..].len() - line[at..].trim_start_matches(' ').len();
    if a <= lead {
        return None;
    }
    let mut prefix = line[..indent].to_string();
    if comment.is_some_and(|c| c < a) {
        prefix.push_str("% ");
    }
    Some(LineBreak { at: start + a..start + b, with: format!("\n{prefix}") })
}
