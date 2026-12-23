//! Where labels and citation keys are written, to rename them: the `\label`s
//! and `\ref`s, the `\cite`s and the entries of a `.bib`. Unlike the scan it
//! gives the exact place of each name, goes past the end of a line
//! (`\cite{a,` ⏎ `b}`) and looks in comments too, so that text commented out
//! still works when it comes back.

use super::*;
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NameKind {
    Label,
    Cite,
}

/// A label or citation key in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameUse {
    pub kind: NameKind,
    /// Where the name is (bytes), without the braces around it.
    pub at: Range<usize>,
    /// It is what the others point to: a `\label`, a `\bibitem`, a BibTeX entry.
    pub defines: bool,
}

/// Every label and citation key in `text`, in order. `bib`: it is a `.bib`.
pub fn names(text: &str, bib: bool) -> Vec<NameUse> {
    let mut out = Vec::new();
    // The code with its comments blanked, then each comment on its own: a
    // brace in one can't confuse the other.
    let mut code = String::with_capacity(text.len());
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let end = line.trim_end_matches(['\n', '\r']).len();
        let kept = strip_comment(&line[..end]).len();
        code.push_str(&line[..kept]);
        code.extend(std::iter::repeat_n(' ', end - kept));
        code.push_str(&line[end..]);
        if kept < end {
            in_commands(&line[kept..end], offset + kept, &mut out);
        }
        offset += line.len();
    }
    in_commands(&code, 0, &mut out);
    if bib {
        in_bib(text, &mut out);
    }
    // Only plain names: not the `#1` of a macro, nor `\nocite{*}`.
    out.retain(|u| {
        let name = &text[u.at.clone()];
        !name.is_empty() && name != "*" && !name.contains(['\\', '{', '}', '#', '%', '\n'])
    });
    out.sort_by_key(|u| (u.at.start, u.at.end, !u.defines));
    out.dedup_by(|b, a| a.at == b.at && a.kind == b.kind);
    out
}

/// The name the cursor is on, or right after.
pub fn name_at(text: &str, bib: bool, cursor: usize) -> Option<NameUse> {
    names(text, bib).into_iter().filter(|u| u.at.start <= cursor && cursor <= u.at.end).min_by_key(|u| u.at.len())
}

/// `text` with `old` renamed to `new`, and in how many places; `None` when it
/// isn't there.
pub fn rename(text: &str, bib: bool, kind: NameKind, old: &str, new: &str) -> Option<(String, usize)> {
    let mut out = String::with_capacity(text.len());
    let (mut done, mut count) = (0, 0);
    for u in names(text, bib) {
        if u.kind == kind && u.at.start >= done && &text[u.at.clone()] == old {
            out.push_str(&text[done..u.at.start]);
            out.push_str(new);
            done = u.at.end;
            count += 1;
        }
    }
    out.push_str(&text[done..]);
    (count > 0).then_some((out, count))
}

/// The command takes labels: `\ref`, `\eqref`, `\cref`, `\vpageref`,
/// `\crefrange`… and a `\figref` of the project's own.
fn is_ref_command(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    (n.ends_with("ref") || n.ends_with("refrange") || n.ends_with("refs")) && n != "href"
}

/// The part of `s[range]` without the spaces around it.
fn trimmed(s: &str, range: Range<usize>) -> Range<usize> {
    let part = &s[range.clone()];
    let start = range.start + (part.len() - part.trim_start().len());
    start..start + part.trim().len()
}

/// The names in `a, b, c`.
fn list(s: &str, range: Range<usize>) -> Vec<Range<usize>> {
    let mut start = range.start;
    let mut out = Vec::new();
    for part in s[range].split(',') {
        out.push(trimmed(s, start..start + part.len()));
        start += part.len() + 1;
    }
    out
}

fn skip_blank(s: &str, i: usize) -> usize {
    s[i..].find(|c: char| !c.is_whitespace()).map_or(s.len(), |n| i + n)
}

/// The `[…]` (or `(…)`) at `i`, if there is one: what's in it and where it ends.
fn optional(s: &str, i: usize, open: u8, close: u8) -> Option<(Range<usize>, usize)> {
    let b = s.as_bytes();
    if b.get(i) != Some(&open) {
        return None;
    }
    let (mut depth, mut j) = (0i32, i);
    while j < b.len() {
        match b[j] {
            b'\\' => j += 1,
            b'{' => depth += 1,
            b'}' => depth -= 1,
            c if c == close && depth == 0 => return Some((i + 1..j, j + 1)),
            _ => {}
        }
        j += 1;
    }
    None
}

/// The `{…}` at `i`, after any optional arguments: what's in it and where it ends.
fn argument(s: &str, mut i: usize, parens: bool) -> Option<(Range<usize>, usize)> {
    loop {
        i = skip_blank(s, i);
        let skipped = optional(s, i, b'[', b']').or_else(|| if parens { optional(s, i, b'(', b')') } else { None });
        match skipped {
            Some((_, end)) => i = end,
            None => break,
        }
    }
    read_group(s, i).map(|(_, end)| (i + 1..end - 1, end))
}

/// The names in the commands of `s`, a text that starts at byte `offset`.
fn in_commands(s: &str, offset: usize, out: &mut Vec<NameUse>) {
    let mut add = |kind, at: Range<usize>, defines| out.push(NameUse { kind, at: at.start + offset..at.end + offset, defines });
    for (name, end) in commands(s) {
        let i = if s.as_bytes().get(end) == Some(&b'*') { end + 1 } else { end };
        if name == "label" || name == "bibitem" {
            if let Some((g, _)) = argument(s, i, false) {
                add(if name == "label" { NameKind::Label } else { NameKind::Cite }, trimmed(s, g), true);
            }
        } else if name == "hyperref" {
            // \hyperref[label]{text}
            if let Some((g, _)) = optional(s, skip_blank(s, i), b'[', b']') {
                add(NameKind::Label, trimmed(s, g), false);
            }
        } else if is_cite_command(name) || name == "bibentry" || is_ref_command(name) {
            let kind = if is_ref_command(name) { NameKind::Label } else { NameKind::Cite };
            let lower = name.to_ascii_lowercase();
            // \cites[12]{a}[34]{b}, \crefrange{a}{b}
            let several = lower.ends_with("cites") || lower.ends_with("range");
            let mut i = i;
            while let Some((g, next)) = argument(s, i, several) {
                for at in list(s, g) {
                    add(kind, at, false);
                }
                if !several {
                    break;
                }
                i = next;
            }
        }
    }
    // Listings and beamer frames have theirs in the options: [label=lst:a].
    for (i, _) in s.match_indices("label") {
        if !s[..i].trim_end().ends_with(['[', ',', '{']) {
            continue;
        }
        let eq = skip_blank(s, i + "label".len());
        if s.as_bytes().get(eq) != Some(&b'=') {
            continue;
        }
        let v = skip_blank(s, eq + 1);
        let at = match read_group(s, v) {
            Some((_, end)) => v + 1..end - 1,
            None => v..s[v..].find([',', ']', '}', '\n']).map_or(s.len(), |n| v + n),
        };
        let at = trimmed(s, at);
        // enumitem's label=(\roman*) is a format, not a name.
        if !s[at.clone()].contains(['*', '(', ')']) {
            add(NameKind::Label, at, true);
        }
    }
}

/// The entries of a `.bib`, and the fields that point to other entries.
fn in_bib(s: &str, out: &mut Vec<NameUse>) {
    let mut add = |at, defines| out.push(NameUse { kind: NameKind::Cite, at, defines });
    let mut start = 0;
    for line in s.split_inclusive('\n') {
        let i = skip_blank(s, start);
        if let Some(rest) = s[i..].strip_prefix('@')
            && i < start + line.len()
        {
            let kind = rest.chars().take_while(|c| c.is_ascii_alphabetic()).count();
            let open = skip_blank(s, i + 1 + kind);
            let entry = !matches!(rest[..kind].to_ascii_lowercase().as_str(), "" | "comment" | "string" | "preamble");
            if entry
                && matches!(s.as_bytes().get(open), Some(b'{' | b'('))
                && let Some(n) = s[open + 1..].find([',', '}', ')', '='])
            {
                add(trimmed(s, open + 1..open + 1 + n), true);
            }
        }
        start += line.len();
    }
    for field in LINK_FIELDS {
        for (i, _) in s.to_ascii_lowercase().match_indices(field) {
            let eq = skip_blank(s, i + field.len());
            if s.as_bytes().get(eq) != Some(&b'=') || !s[..i].ends_with(|c: char| c.is_whitespace() || c == ',') {
                continue;
            }
            let v = skip_blank(s, eq + 1);
            let value = match s.as_bytes().get(v) {
                Some(b'"') => s[v + 1..].find('"').map(|n| v + 1..v + 1 + n),
                _ => read_group(s, v).map(|(_, end)| v + 1..end - 1),
            };
            for at in value.map(|v| list(s, v)).unwrap_or_default() {
                add(at, false);
            }
        }
    }
}

/// BibTeX fields that hold the keys of other entries.
const LINK_FIELDS: [&str; 5] = ["crossref", "xref", "xdata", "related", "entryset"];

/// Rename a key in the fields of `entry` that point to other entries.
pub fn rename_links(entry: &mut crate::bibtex::BibEntry, old: &str, new: &str) -> bool {
    let mut changed = false;
    for field in LINK_FIELDS {
        let value = entry.get(field).to_string();
        if value.split(',').any(|k| k.trim() == old) {
            let keys: Vec<&str> = value.split(',').map(str::trim).map(|k| if k == old { new } else { k }).collect();
            entry.set(field, &keys.join(","));
            changed = true;
        }
    }
    changed
}

#[cfg(test)]
#[path = "names_tests.rs"]
mod tests;
