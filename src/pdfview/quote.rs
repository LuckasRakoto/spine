//! The text under a highlight, to quote it in the document.

use super::find::{PageText, read_page};
use super::select::text_between;
use crate::library::{Annotation, AnnotationKind};
use egui::{Rect, pos2};
use std::path::{Path, PathBuf};

/// "Send to editor" in a highlight's popup; sets `quote` when clicked.
pub(super) fn send_button(ui: &mut egui::Ui, a: &Annotation, quote: &mut Option<u64>) {
    if matches!(a.kind, AnnotationKind::Highlight { .. })
        && ui.button("Send to editor").on_hover_text(crate::library_view::QUOTE_HINT).clicked()
    {
        *quote = Some(a.id);
    }
}

/// The text of the PDF at `path` under a highlight, on one line, and the
/// number of pages. The text is empty over a figure or a scanned page.
pub fn highlighted_text(path: &Path, a: &Annotation) -> Result<(String, usize), String> {
    let boxes = match &a.kind {
        AnnotationKind::Highlight { lines, .. } if !lines.is_empty() => lines.clone(),
        _ => vec![a.bounds()],
    };
    let (path, page): (PathBuf, usize) = (path.to_path_buf(), a.page);
    // On a thread of its own, so a PDF that trips the reader can't take the
    // app down with it.
    let read = std::thread::spawn(move || {
        let data = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let pdf = hayro::hayro_syntax::Pdf::new(data).map_err(|e| format!("Could not read PDF: {e:?}"))?;
        let pages = pdf.pages();
        let page = pages.get(page).ok_or("The PDF no longer has this page")?;
        let text = read_page(page, &hayro::hayro_interpret::InterpreterCache::new());
        Ok((text_in(&text, &boxes), pages.len()))
    });
    read.join().unwrap_or_else(|_| Err("Could not read the text of this page".into()))
}

/// The text whose characters have their centre in one of `boxes`.
fn text_in(text: &PageText, boxes: &[[f32; 4]]) -> String {
    let boxes: Vec<Rect> = boxes.iter().map(|b| Rect::from_min_max(pos2(b[0], b[1]), pos2(b[2], b[3]))).collect();
    let mut inside = PageText::default();
    for (&c, &r) in text.chars.iter().zip(&text.rects) {
        let taken = !c.is_whitespace() && r.is_positive() && boxes.iter().any(|b| b.contains(r.center()));
        // What is left out still separates the words around it.
        inside.chars.push(if taken { c } else { ' ' });
        inside.rects.push(if taken { r } else { Rect::NOTHING });
    }
    let page: String = text.chars.iter().collect::<String>().to_lowercase();
    join_lines(&text_between(&inside, 0, inside.chars.len()), &page)
}

/// Puts lines together, with the words split over two of them. `page` is the
/// whole text of the page, in lower case: it tells "self-attention" from a
/// word that was only hyphenated to fit.
fn join_lines(text: &str, page: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let soft = out.ends_with('\u{AD}');
        if soft {
            out.pop();
        } else if let Some(start) = out.strip_suffix(['-', '\u{2010}']).filter(|s| s.ends_with(char::is_alphabetic)) {
            let word = start.rsplit(char::is_whitespace).next().unwrap_or_default();
            let next: String = line.chars().take_while(|c| c.is_alphabetic()).collect();
            let compound = word.contains('-')
                || !next.starts_with(char::is_lowercase)
                || page.contains(&format!("{word}-{next}").to_lowercase());
            if !compound {
                out.truncate(start.len());
            }
        } else if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(line);
    }
    out.replace('\u{AD}', "")
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;

    /// Adds a line of 5 x 10 characters starting at (x, y).
    fn line(text: &mut PageText, s: &str, x: f32, y: f32) {
        for (i, c) in s.chars().enumerate().filter(|(_, c)| *c != ' ') {
            text.push_glyph(&c.to_string(), Rect::from_min_size(pos2(x + 5.0 * i as f32, y), vec2(5.0, 10.0)));
        }
    }

    #[test]
    fn takes_only_the_text_in_the_boxes() {
        let mut t = PageText::default();
        line(&mut t, "one two three", 0.0, 0.0);
        line(&mut t, "four five", 0.0, 12.0);
        line(&mut t, "other column", 100.0, 0.0);
        assert_eq!(text_in(&t, &[[20.0, 0.0, 65.0, 10.0], [0.0, 12.0, 20.0, 22.0]]), "two three four");
        assert_eq!(text_in(&t, &[[0.0, 0.0, 70.0, 30.0]]), "one two three four five", "a box drawn by hand");
        assert_eq!(text_in(&t, &[[0.0, 50.0, 70.0, 80.0]]), "");
    }

    #[test]
    fn joins_words_split_over_two_lines() {
        assert_eq!(join_lines("without recur-\nrence or\nconvolutions", ""), "without recurrence or convolutions");
        assert_eq!(join_lines("state-of-the-\nart", ""), "state-of-the-art");
        assert_eq!(join_lines("the Navier-\nStokes equations", ""), "the Navier-Stokes equations");
        assert_eq!(join_lines("Self-\nattention", "we use self-attention here"), "Self-attention", "written so elsewhere on the page");
        assert_eq!(join_lines("pages 3 -\n5", ""), "pages 3 - 5");
        assert_eq!(join_lines("recur\u{AD}\nrence", ""), "recurrence");
    }
}
