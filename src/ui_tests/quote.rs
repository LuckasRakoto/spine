//! Sending a highlight of a paper to the editor, as a quote.

use super::reader::open_reader;
use super::*;

/// The demo paper in the reader, with a highlight over the first two lines
/// of its text and one over the coloured box, and a chapter open in the editor.
fn highlighted(dir: &Path) -> (Harness<'static, ThesisApp>, [u64; 2]) {
    let mut h = open_reader(dir, sample_pdf::sample_pdf());
    let ws = h.state_mut().ws.as_mut().unwrap();
    let chapter = ws.ws.root.join("chapters/introduction.tex");
    let rel = ws.ws.rel(&chapter);
    ws.editor.open(&chapter, rel).unwrap();
    let doc = ws.editor.active_doc_mut().unwrap();
    doc.cursor = doc.text.find(" changed NLP.").unwrap() + " changed NLP.".len();
    let p = &mut ws.library.papers[0];
    let lines = vec![[72.0, 120.0, 560.0, 136.0], [72.0, 138.0, 160.0, 154.0]];
    let text = p.add_annotation(0, [255, 221, 0], AnnotationKind::Highlight { rect: [72.0, 120.0, 560.0, 154.0], lines }, String::new());
    let figure = p.add_annotation(0, [255, 221, 0], AnnotationKind::Highlight { rect: [80.0, 260.0, 300.0, 400.0], lines: vec![] }, String::new());
    (h, [text, figure])
}

const QUOTED: &str = "NLP. ``Transformers use attention only, without recurrence or convolutions. They train faster''~\\cite[p.~1]{vaswani2017attention}\n";

#[test]
fn a_highlight_goes_to_the_editor_from_the_reader() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, [text, figure]) = highlighted(dir.path());
    let reader = |h: &mut Harness<'static, ThesisApp>, id| {
        h.state_mut().ws.as_mut().unwrap().reader.open_annotation(0, id, 120.0);
        h.run_steps(3);
        h.get_by_label("Send to editor").click();
        h.run_steps(3);
    };
    let before = editor_text(&h);
    reader(&mut h, figure);
    assert_eq!(h.state().ws.as_ref().unwrap().view, View::Library, "a figure has no text to quote");
    assert_eq!(editor_text(&h), before);

    reader(&mut h, text);
    assert_eq!(h.state().ws.as_ref().unwrap().view, View::Write);
    assert!(editor_text(&h).contains(QUOTED), "{}", editor_text(&h));

    // It is one step to undo.
    h.get_by_label("Editor: chapters/introduction.tex").click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(2);
    assert_eq!(editor_text(&h), before);
}

#[test]
fn a_highlight_goes_to_the_editor_from_the_overview() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, _) = highlighted(dir.path());
    h.get_by_label("ℹ Overview").click();
    h.run_steps(3);
    // In reading order, the text comes before the figure.
    h.get_all_by_label("To editor").next().unwrap().click();
    h.run_steps(3);
    assert!(editor_text(&h).contains(QUOTED), "{}", editor_text(&h));
}

/// With the cursor before \begin{document}, the quote would break the
/// document: it's copied instead.
#[test]
fn a_quote_is_copied_when_the_cursor_is_not_in_the_text() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, [text, _]) = highlighted(dir.path());
    let ws = h.state_mut().ws.as_mut().unwrap();
    let main = ws.ws.main_path();
    let rel = ws.ws.rel(&main);
    ws.editor.open(&main, rel).unwrap();
    ws.editor.active_doc_mut().unwrap().cursor = 0;
    ws.reader.open_annotation(0, text, 120.0);
    let before = editor_text(&h);
    h.run_steps(3);
    h.get_by_label("Send to editor").click();
    let mut copied = None;
    for _ in 0..3 {
        h.step();
        copied = copied.or_else(|| h.output().platform_output.commands.iter().find_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        }));
    }
    assert!(copied.is_some_and(|c| c.starts_with("``Transformers") && c.ends_with("\\cite[p.~1]{vaswani2017attention}")));
    assert_eq!(editor_text(&h), before);
}
