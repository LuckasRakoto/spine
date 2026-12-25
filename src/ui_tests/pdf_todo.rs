//! Clicking a place in the thesis preview to write a TODO in its source.

use super::*;
use crate::synctex::Synctex;
use egui::{Key, Pos2, vec2};

type H = Harness<'static, ThesisApp>;

fn ws(h: &H) -> &crate::app::WsState {
    h.state().ws.as_ref().unwrap()
}

fn draft(h: &H) -> Option<&crate::pdfview::TodoDraft> {
    ws(h).preview.todo.as_ref()
}

/// The thesis with a PDF whose first two lines of text come from lines 3 and
/// 5 of the introduction, and the third from the bibliography LaTeX made.
fn open(dir: &Path) -> (H, PathBuf) {
    let root = demo_workspace(dir);
    let config = crate::config::AppConfig { tour_seen: true, autosave_secs: 0, ..Default::default() };
    let mut h = harness_with_step(dir, root, config, 1.0 / 60.0);
    h.run_steps(3);
    let pdf = dir.join("sample.pdf");
    std::fs::write(&pdf, sample_pdf::sample_pdf()).unwrap();
    let root = ws(&h).ws.root.clone();
    let intro = root.join("chapters/introduction.tex");
    let bbl = ws(&h).ws.out_dir().join("main.bbl");
    let line = |tag: u32, line: u32, y: u32| format!("({tag},{line}:72,{y}:400,10,3\nx{tag},{line}:472,{y}\n)\n");
    let synctex = format!(
        "Input:1:{}\nInput:2:{}\nUnit:65782\nContent:\n{{1\n[1,9:0,792:612,792,0\n{}{}{}]\n}}1\n",
        intro.display(), bbl.display(), line(1, 3, 132), line(1, 5, 150), line(2, 1, 168),
    );
    let w = h.state_mut().ws.as_mut().unwrap();
    w.preview.load(&pdf);
    w.synctex = Some(Synctex::parse(&synctex));
    w.remember_sources();
    assert!(step_until(&mut h, Duration::from_secs(10), |a| a.ws.as_ref().unwrap().preview.page_count() == 2));
    h.run_steps(5);
    (h, intro)
}

/// A place on the first page of the preview, in PDF points.
fn on_page(h: &H, x: f32, y: f32) -> Pos2 {
    let pane = ws(h).anchors[&crate::tour::Anchor::Preview];
    let v = &ws(h).preview;
    // The page is centred, below the toolbar; its corner is found by a click.
    let top = h.get_by_label("+ TODO").rect().bottom();
    let left = pane.center().x - 612.0 * v.zoom / 2.0;
    Pos2::new(left, top + 24.0) + vec2(x, y) * v.zoom
}

fn type_in(h: &mut H, text: &str) {
    h.event(egui::Event::Text(text.into()));
    h.run_steps(2);
}

#[test]
fn a_todo_goes_above_the_line_clicked_in_the_pdf() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, intro) = open(dir.path());
    let text = |h: &H| ws(h).editor.text_of(&intro).unwrap().to_string();
    let before = std::fs::read_to_string(&intro).unwrap();
    let first = on_page(&h, 200.0, 128.0);
    mouse_click(&mut h, first);
    assert!(draft(&h).is_none(), "only with the button on");

    h.get_by_label("+ TODO").click();
    h.run_steps(30);
    mouse_click(&mut h, first);
    h.run_steps(3);
    let d = draft(&h).expect("the window opened");
    assert_eq!((d.rel.as_str(), d.line), ("chapters/introduction.tex", 3));
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(draft(&h).is_some(), "nothing to add yet");
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(draft(&h).is_none());

    h.run_steps(30);
    mouse_click(&mut h, first);
    h.run_steps(3);
    type_in(&mut h, "cite the original paper");
    h.key_press(Key::Enter);
    h.run_steps(5);
    assert!(draft(&h).is_none());
    let one = before.replace("Transformers", "% TODO: cite the original paper\nTransformers");
    assert_eq!(text(&h), one);
    assert_eq!(ws(&h).editor.active_doc().unwrap().cursor_line(), 3, "shown in the editor");

    // The tool stays on, and the next one goes to the right line although the
    // PDF is older than the file now.
    h.run_steps(30);
    let second = on_page(&h, 200.0, 146.0);
    mouse_click(&mut h, second);
    h.run_steps(3);
    assert_eq!(draft(&h).unwrap().line, 6);
    type_in(&mut h, "which context?");
    h.get_by_label("Add TODO").click();
    h.run_steps(5);
    assert_eq!(text(&h), one.replace("Deep learning", "% TODO: which context?\nDeep learning"));
    assert!(step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().unwrap().scan.todos.iter().any(|t| t.text == "which context?")), "listed in the TODO tab");

    // LaTeX's own files are left alone.
    let bibliography = on_page(&h, 200.0, 164.0);
    mouse_click(&mut h, bibliography);
    assert!(draft(&h).is_none());
    assert!(ws(&h).toasts.0.iter().any(|t| t.text.contains("by itself")));

    // Esc leaves the tool, and clicks do nothing again.
    h.key_press(Key::Escape);
    h.run_steps(30);
    mouse_click(&mut h, first);
    assert!(draft(&h).is_none());
}

/// With a real compile: the word clicked, not the end of its paragraph.
#[test]
fn a_todo_finds_the_line_inside_a_compiled_paragraph() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let main = "\\documentclass{article}\n\\begin{document}\n\\noindent One two three\nfour five six\nseven eight nine.\n\n\\begin{verbatim}\ncode here\n\\end{verbatim}\n\\begin{equation}\n  a = b\n\\end{equation}\n\\end{document}\n";
    std::fs::write(root.join("main.tex"), main).unwrap();
    let mut h = harness(dir.path(), root);
    h.run_steps(3);
    if crate::compiler::resolve(&ws(&h).ws.settings.compile, &ws(&h).toolchain).is_err() {
        return; // no TeX here
    }
    assert!(compile_and_wait(&mut h), "compile finished");
    let mut lines = Vec::new();
    for y in (120..260).step_by(2) {
        for x in (135..470).step_by(5) {
            h.state_mut().ws.as_mut().unwrap().start_todo(0, x as f32, y as f32);
            if let Some(d) = h.state_mut().ws.as_mut().unwrap().preview.todo.take() {
                lines.push(d.line);
            }
        }
    }
    lines.dedup();
    let mut all = lines.clone();
    all.sort();
    all.dedup();
    assert_eq!(all, [3, 4, 5, 7, 10], "{lines:?}");
}
