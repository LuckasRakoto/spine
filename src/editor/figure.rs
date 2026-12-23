//! Pictures pasted or dropped into a LaTeX file.

use super::*;
use std::sync::Arc;

/// Pictures pasted into the editor.
#[derive(Debug, Clone)]
pub enum PastedImages {
    /// A screenshot, or an image copied in a browser or another app.
    Pixels(Arc<egui::ColorImage>),
    /// Files copied in Finder or a file manager.
    Files(Vec<PathBuf>),
}

/// Take a paste of pictures out of this frame's events, before the text box
/// sees them.
pub(super) fn take_pasted_images(ui: &egui::Ui) -> Option<PastedImages> {
    ui.input_mut(|i| {
        let (at, pasted) = i.events.iter().enumerate().find_map(|(at, ev)| match ev {
            egui::Event::PasteImage(image) => Some((at, PastedImages::Pixels(image.clone()))),
            // A copied file also gives its name as text.
            egui::Event::Paste(text) if names_images(text) => copied_images().map(|files| (at, PastedImages::Files(files))),
            _ => None,
        })?;
        i.events.remove(at);
        Some(pasted)
    })
}

/// Every line is the name of a picture.
pub(super) fn names_images(text: &str) -> bool {
    !text.trim().is_empty() && text.lines().all(|l| crate::figures::is_image(Path::new(l.trim())))
}

/// The files on the system clipboard, when they are all pictures.
fn copied_images() -> Option<Vec<PathBuf>> {
    let files = arboard::Clipboard::new().ok()?.get().file_list().ok()?;
    (!files.is_empty() && files.iter().all(|f| crate::figures::is_image(f))).then_some(files)
}

/// Where a figure goes in a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FigureSpot {
    at: usize,
    new_line: bool,
    /// Inside a `figure` already: another can't go in it.
    pub in_figure: bool,
}

/// The place for a figure when the cursor is at `cursor`: that line if it's
/// blank, or a new one after it, so a sentence isn't cut in two. None
/// outside the document's body, where a figure would be an error.
pub(super) fn figure_spot(text: &str, cursor: usize) -> Option<FigureSpot> {
    let mut cursor = cursor.min(text.len());
    while !text.is_char_boundary(cursor) {
        cursor -= 1;
    }
    let start = text[..cursor].rfind('\n').map_or(0, |i| i + 1);
    let at = text[cursor..].find('\n').map_or(text.len(), |i| cursor + i);
    let (mut line_at, mut begins, mut ended, mut in_figure) = (0, None, false, false);
    for line in text.split_inclusive('\n') {
        let code = crate::texscan::strip_comment(line);
        if code.contains("\\begin{document}") {
            begins = Some(line_at);
        }
        if line_at < at {
            ended |= code.contains("\\end{document}");
            if code.contains("\\begin{figure") {
                in_figure = true;
            }
            if code.contains("\\end{figure") {
                in_figure = false;
            }
        }
        line_at += line.len();
    }
    if ended || begins.is_some_and(|b| at <= b) {
        return None;
    }
    Some(FigureSpot { at, new_line: !text[start..at].trim().is_empty(), in_figure })
}

impl Editor {
    /// Where a figure would go in the active file, or why it can't.
    pub fn figure_spot(&self) -> Result<FigureSpot, &'static str> {
        let tex = |d: &&Document| d.path.extension().is_some_and(|e| e == "tex" || e == "ltx");
        let doc = self.active_doc().filter(tex).ok_or("Open the .tex file the figure goes in, then add the image again.")?;
        figure_spot(&doc.text, doc.cursor)
            .ok_or("Put the cursor in the text, between \\begin{document} and \\end{document}, then add the image again.")
    }

    /// Insert the figure (a snippet body) at `spot`, as one undo step, with
    /// the caption selected.
    pub fn insert_figure(&mut self, spot: FigureSpot, body: &str) {
        let Some(doc) = self.active_doc_mut() else { return };
        doc.history.break_group();
        doc.cursor = spot.at;
        // The places of the chatbot's change would shift.
        doc.review = None;
        let body = if spot.new_line { format!("\n{body}") } else { body.to_string() };
        self.insert_snippet(&crate::snippets::Snippet { body, ..Default::default() });
    }
}
