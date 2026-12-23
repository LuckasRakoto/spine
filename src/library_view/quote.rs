//! Sending a highlight to the editor: its text as a LaTeX quote, with the
//! citation and the page.

use crate::app::{View, WsState};
use crate::library::Paper;

pub const HINT: &str = "Insert its text at the editor's cursor, as a quote with its citation and page";

/// Quotes longer than this many words are set as a block, as is the custom.
const BLOCK_WORDS: usize = 40;

/// A quote ready for the document.
struct Quote {
    code: String,
    /// On lines of its own, not in the sentence at the cursor.
    block: bool,
}

impl WsState {
    /// Inserts the highlight `annotation` of a paper at the editor's cursor,
    /// and shows it there. When the cursor isn't in the text of a document,
    /// the quote is copied instead.
    pub(super) fn send_highlight(&mut self, ctx: &egui::Context, paper: u64, annotation: u64) {
        let Some(p) = self.library.get(paper) else { return };
        let Some(a) = p.annotations.iter().find(|a| a.id == annotation) else { return };
        let Some(pdf) = &p.pdf else { return };
        let (text, page_count) = match crate::pdfview::highlighted_text(&self.ws.root.join(pdf), a) {
            Ok(r) => r,
            Err(e) => return self.toasts.error(e),
        };
        if text.is_empty() {
            return self.toasts.error("There is no text under this highlight: it's on a figure or a scanned page.");
        }
        let page = printed_page(p, a.page, page_count);
        let csquotes = self.scan.packages.iter().any(|p| p == "csquotes");
        let quote = quote(&text, &p.entry.key, page, csquotes);

        let place = self.editor.active_doc().filter(|d| d.path.extension().is_some_and(|e| e == "tex" || e == "ltx")).and_then(|d| {
            let at = d.cursor.min(d.text.len());
            in_body(&d.text, at).then(|| (fit(&quote, &d.text[..at], &d.text[at..]), d.rel.clone()))
        });
        let Some((code, file)) = place else {
            ctx.copy_text(quote.code);
            return self.toasts.info("The editor's cursor isn't in the text of a .tex file, so the quote was copied: paste it where it goes.");
        };
        self.editor.insert_at_cursor(&code);
        self.request_scan();
        self.view = View::Write;
        self.toasts.info(format!("Quote from page {page} added to {file}"));
    }
}

/// The number printed on page `index` (from 0) of the PDF: counted from the
/// first of the entry's `pages` when they are as many as the PDF has, else
/// the page of the PDF.
fn printed_page(p: &Paper, index: usize, page_count: usize) -> usize {
    let mut ends = p.entry.get("pages").split(['-', '–', '—']).map(str::trim).filter(|s| !s.is_empty());
    let range = (ends.next().and_then(|s| s.parse::<usize>().ok()), ends.next().and_then(|s| s.parse::<usize>().ok()), ends.next());
    match range {
        (Some(first), Some(last), None) if last.checked_sub(first).is_some_and(|n| n + 1 == page_count) => first + index,
        _ => index + 1,
    }
}

fn quote(text: &str, key: &str, page: usize, csquotes: bool) -> Quote {
    let block = text.split_whitespace().count() > BLOCK_WORDS;
    let text = crate::bibtex::plain_to_latex(text);
    let cite = format!("~\\cite[p.~{page}]{{{key}}}");
    let code = if block {
        format!("\\begin{{quote}}\n{text}{cite}\n\\end{{quote}}")
    } else if csquotes {
        format!("\\enquote{{{text}}}{cite}")
    } else {
        format!("``{text}''{cite}")
    };
    Quote { code, block }
}

/// The quote with the spaces or line breaks it needs between `before` and
/// `after` the cursor.
fn fit(quote: &Quote, before: &str, after: &str) -> String {
    let mut out = String::new();
    if quote.block {
        if !before.rsplit('\n').next().unwrap_or_default().trim().is_empty() {
            out.push('\n');
        }
        out.push_str(&quote.code);
        if !after.starts_with('\n') {
            out.push('\n');
        }
    } else {
        if before.ends_with(|c: char| c.is_alphanumeric() || ".,;:!?)}".contains(c)) {
            out.push(' ');
        }
        out.push_str(&quote.code);
        if after.starts_with(char::is_alphanumeric) {
            out.push(' ');
        }
    }
    out
}

/// Whether `at` is where text goes: between \begin{document} and
/// \end{document}, or anywhere in a file without them (a chapter).
fn in_body(text: &str, at: usize) -> bool {
    let find = |mark: &str| {
        let mut start = 0;
        text.split_inclusive('\n').find_map(|l| {
            let found = l.trim_start().starts_with(mark).then(|| start + l.find(mark).unwrap_or(0));
            start += l.len();
            found
        })
    };
    const BEGIN: &str = "\\begin{document}";
    find(BEGIN).is_none_or(|b| at >= b + BEGIN.len()) && find("\\end{document}").is_none_or(|e| at <= e)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paper(pages: &str) -> Paper {
        let mut lib = crate::library::Library::default();
        let mut e = crate::bibtex::BibEntry { entry_type: "article".into(), key: "k".into(), ..Default::default() };
        e.set("pages", pages);
        let id = lib.add(e);
        lib.get(id).unwrap().clone()
    }

    #[test]
    fn the_page_is_the_printed_one_when_the_entry_tells() {
        assert_eq!(printed_page(&paper("436--444"), 2, 9), 438);
        assert_eq!(printed_page(&paper("436–444"), 0, 9), 436);
        assert_eq!(printed_page(&paper("436--444"), 2, 10), 3, "a cover page: can't tell");
        for pages in ["", "12", "e12--e14", "9--1", "1--3--5"] {
            assert_eq!(printed_page(&paper(pages), 2, 3), 3, "{pages}");
        }
    }

    #[test]
    fn short_quotes_are_in_the_sentence_and_long_ones_a_block() {
        assert_eq!(quote("It works.", "k", 3, false).code, "``It works.''~\\cite[p.~3]{k}");
        assert_eq!(quote("It works.", "k", 3, true).code, "\\enquote{It works.}~\\cite[p.~3]{k}");
        let long = "word ".repeat(41);
        let q = quote(long.trim(), "k", 3, true);
        assert!(q.block && q.code.starts_with("\\begin{quote}\nword") && q.code.ends_with("word~\\cite[p.~3]{k}\n\\end{quote}"));
    }

    #[test]
    fn a_quote_is_set_apart_from_the_text_around_it() {
        let inline = Quote { code: "Q".into(), block: false };
        assert_eq!(fit(&inline, "as they say:", " and"), " Q");
        assert_eq!(fit(&inline, "so ", "then"), "Q ");
        assert_eq!(fit(&inline, "(", ")"), "Q");
        let block = Quote { code: "Q".into(), block: true };
        assert_eq!(fit(&block, "text", "more"), "\nQ\n");
        assert_eq!(fit(&block, "text\n  ", "\nmore"), "Q");
        assert_eq!(fit(&block, "", ""), "Q\n");
    }

    #[test]
    fn text_goes_in_the_body_only() {
        let doc = "\\documentclass{article}\n% \\begin{document}\n\\begin{document}\nHi\n\\end{document}\n";
        let at = |s: &str| doc.rfind(s).unwrap();
        assert!(!in_body(doc, 0) && !in_body(doc, at("\\begin{document}")));
        assert!(in_body(doc, at("Hi")) && in_body(doc, at("\\end{document}")));
        assert!(!in_body(doc, doc.len()));
        assert!(in_body("\\chapter{One}\n", 0), "a chapter");
    }
}
