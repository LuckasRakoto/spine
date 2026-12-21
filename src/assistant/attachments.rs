//! What goes with a question: the selection, a file, lines around an error,
//! a paper or the library, each clipped to fit.

use super::*;

/// At most `max` bytes of `s`, cut at a character, with "…" when cut.
pub(super) fn clip(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &s[..end])
}

pub(super) fn lines_label(a: usize, b: usize) -> String {
    if a == b { format!("line {a}") } else { format!("lines {a}–{b}") }
}

/// The selection in `text` (byte range), or the lines around the cursor
/// (`selection.end`) when nothing is selected. `None` for an empty file.
pub fn text_attachment(rel: &str, text: &str, selection: Range<usize>) -> Option<Attachment> {
    if let Some(mut a) = selection_attachment(rel, text, selection.clone()) {
        a.label.push_str(" (selected)");
        return Some(a);
    }
    let end = selection.end.min(text.len());
    if !text.is_char_boundary(end) || text.trim().is_empty() {
        return None;
    }
    let cursor = crate::editor::line_of_byte(text, end);
    let last = text.lines().count().max(1);
    let (a, b) = (cursor.saturating_sub(LINES_AROUND).max(1), (cursor + LINES_AROUND).min(last));
    let around: Vec<&str> = text.lines().skip(a - 1).take(b + 1 - a).collect();
    Some(Attachment { label: format!("{rel}, {} (around the cursor, on line {cursor})", lines_label(a, b)), text: clip(&around.join("\n"), MAX_ATTACHED_CHARS) })
}

/// A whole file, cut after [`MAX_FILE_CHARS`] characters (the label says
/// so); `None` for an empty file.
pub fn file_attachment(rel: &str, text: &str) -> Option<Attachment> {
    if text.trim().is_empty() {
        return None;
    }
    let total = text.chars().count();
    if total <= MAX_FILE_CHARS {
        return Some(Attachment { label: format!("{rel} (whole file)"), text: text.to_string() });
    }
    let end = text.char_indices().nth(MAX_FILE_CHARS).map_or(text.len(), |(i, _)| i);
    let thousands = |n: usize| {
        let s = n.to_string();
        let mut out = String::new();
        for (i, c) in s.chars().enumerate() {
            if i > 0 && (s.len() - i).is_multiple_of(3) {
                out.push(',');
            }
            out.push(c);
        }
        out
    };
    Some(Attachment {
        label: format!("{rel} (first {} of {} characters)", thousands(MAX_FILE_CHARS), thousands(total)),
        text: format!("{}…", &text[..end]),
    })
}

/// The selected text (byte range in `text`), named by file and lines; `None`
/// when nothing (or only blanks) is selected.
pub fn selection_attachment(rel: &str, text: &str, selection: Range<usize>) -> Option<Attachment> {
    let (start, end) = (selection.start.min(text.len()), selection.end.min(text.len()));
    if start >= end || !text.is_char_boundary(start) || !text.is_char_boundary(end) || text[start..end].trim().is_empty() {
        return None;
    }
    let line_of = |b: usize| crate::editor::line_of_byte(text, b);
    let (a, b) = (line_of(start), line_of(end - 1));
    Some(Attachment { label: format!("{rel}, {}", lines_label(a, b)), text: clip(&text[start..end], MAX_ATTACHED_CHARS) })
}

/// Lines `a`–`b` (1-based, inclusive) of `text`, exactly as they are (so a
/// corrected version can replace them), with `why` in the label.
pub fn lines_attachment(rel: &str, text: &str, a: usize, b: usize, why: &str) -> Option<Attachment> {
    let last = text.lines().count().max(1);
    let (a, b) = (a.clamp(1, last), b.clamp(1, last));
    let start = crate::editor::line_start_byte(text, a);
    let end = text[crate::editor::line_start_byte(text, b)..].find('\n').map_or(text.len(), |n| crate::editor::line_start_byte(text, b) + n);
    let slice = &text[start..end];
    if slice.trim().is_empty() {
        return None;
    }
    Some(Attachment { label: format!("{rel}, {} ({why})", lines_label(a, b)), text: clip(slice, MAX_ATTACHED_CHARS) })
}

/// Characters of a paper's text sent at most, when it has no overview.
pub const MAX_PAPER_TEXT_CHARS: usize = 12_000;

/// A paper of the library, for a question: what the bibliography, the
/// student's notes and the AI overview say, or else the start of its text.
pub fn paper_attachment(p: &crate::library::Paper, pdf_text: Option<&str>) -> Attachment {
    let plain = |f: &str| crate::bibtex::latex_to_plain(p.entry.get(f));
    let title = crate::bibtex::latex_to_plain(&p.entry.display_title());
    let mut text = format!("Citation key: {}\nTitle: {title}\n", p.entry.key);
    for (label, value) in [("Authors", plain("author").replace(" and ", "; ")), ("Year", plain("year")), ("Abstract", plain("abstract"))] {
        if !value.trim().is_empty() {
            text.push_str(&format!("{label}: {}\n", value.trim()));
        }
    }
    for (label, value) in [("The student's notes", &p.notes), ("The student's ideas", &p.ideas)] {
        if !value.trim().is_empty() {
            text.push_str(&format!("{label}: {}\n", value.trim()));
        }
    }
    if let Some(o) = &p.ai_overview {
        text.push_str(&format!("Overview:\n{}\n", o.text));
    } else if let Some(t) = pdf_text {
        text.push_str(&format!("Start of the paper:\n{}\n", crate::ai::prepare_text_within(t, MAX_PAPER_TEXT_CHARS)));
    }
    Attachment { label: format!("paper {} ({})", p.entry.key, clip(&title, 60)), text: text.trim_end().to_string() }
}

/// Characters of the list of papers sent at most.
pub(super) const MAX_LIBRARY_CHARS: usize = 4_000;

/// The papers, one line each, for the model to cite with real keys.
pub fn library_context(papers: &[crate::library::Paper]) -> String {
    let mut out = String::new();
    for p in papers.iter().filter(|p| !p.entry.key.is_empty()) {
        let plain = |f: &str| crate::bibtex::latex_to_plain(p.entry.get(f));
        let first_author = plain("author").split(" and ").next().unwrap_or("").trim().to_string();
        let line = format!("{}: {}, {}, {}\n", p.entry.key, first_author, plain("year"), clip(&crate::bibtex::latex_to_plain(&p.entry.display_title()), 100));
        if out.len() + line.len() > MAX_LIBRARY_CHARS {
            out.push_str("(and more)\n");
            break;
        }
        out.push_str(&line);
    }
    out.trim_end().to_string()
}

/// The errors of the last compile, if there were any.
pub fn errors_attachment(diagnostics: &[Diagnostic]) -> Option<Attachment> {
    let errors: Vec<&Diagnostic> = diagnostics.iter().filter(|d| d.severity == Severity::Error).collect();
    if errors.is_empty() {
        return None;
    }
    let text = errors
        .iter()
        .take(10)
        .map(|d| match (&d.file, d.line) {
            (Some(f), Some(l)) => format!("{f}:{l}: {}", d.message),
            (Some(f), None) => format!("{f}: {}", d.message),
            _ => d.message.clone(),
        })
        .collect::<Vec<_>>()
        .join("\n");
    let label = match errors.len() {
        1 => "the error of the last compile".to_string(),
        n => format!("the {n} errors of the last compile"),
    };
    Some(Attachment { label, text: clip(&text, MAX_ATTACHED_CHARS) })
}
