//! Searching inside the library's papers, from the list to the reader.

use super::*;
use crate::library_view::PaperTab;

/// The library with "Inside papers" on and `query` typed.
fn search(dir: &Path, root: PathBuf, query: &str) -> Harness<'static, ThesisApp> {
    let mut h = harness(dir, root);
    h.run_steps(3);
    // The scan adds the missing-key banner above the results: wait for it.
    assert!(step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().is_some_and(|w| w.scan.citations.contains_key("missing2022"))));
    h.get_by_label("Library").click();
    h.run_steps(2);
    h.get_by_label("Inside papers").click();
    h.run_steps(2);
    h.state_mut().ws.as_mut().unwrap().lib_ui.query = query.into();
    h
}

/// Steps until a widget whose label contains `text` shows.
fn wait_for(h: &mut Harness<'static, ThesisApp>, text: &str) {
    let start = Instant::now();
    while h.query_all_by_label_contains(text).next().is_none() {
        assert!(start.elapsed() < Duration::from_secs(20), "no {text:?}");
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A demo library whose paper is the hand-made PDF, whatever TeX is there.
fn workspace(dir: &Path) -> PathBuf {
    let root = demo_workspace(dir);
    std::fs::write(root.join("papers/vaswani2017attention.pdf"), sample_pdf::sample_pdf()).unwrap();
    root
}

#[test]
fn a_match_in_a_pdf_opens_in_the_reader() {
    let dir = tempfile::tempdir().unwrap();
    let root = workspace(dir.path());
    let mut h = search(dir.path(), root.clone(), "positional encodings");
    wait_for(&mut h, "1 match in 1 paper");
    let at = h.get_by_label_contains("Page 2: ").rect().center();
    mouse_click(&mut h, at);
    let found = step_until(&mut h, Duration::from_secs(20), |a| a.ws.as_ref().unwrap().reader.found().is_some());
    assert!(found, "the find bar is on the match");
    h.run_steps(3);
    let w = h.state().ws.as_ref().unwrap();
    assert_eq!(w.lib_ui.tab, PaperTab::Reader);
    assert_eq!(w.reader.found().unwrap().0, 1);
    assert_eq!(w.reader.current_page, 1);
    // The text is kept with the preferences, out of the project.
    let kept = dir.path().join("paper-text");
    let saved = move |_: &ThesisApp| std::fs::read_dir(&kept).is_ok_and(|d| d.flatten().any(|f| f.path().extension().is_some_and(|e| e == "json")));
    assert!(step_until(&mut h, Duration::from_secs(20), saved));
    assert!(!root.join("paper-text").exists() && !root.join(".spine/paper-text").exists());
}

#[test]
fn a_match_in_a_post_it_opens_it() {
    let dir = tempfile::tempdir().unwrap();
    let root = workspace(dir.path());
    let mut h = search(dir.path(), root, "rnn baselines");
    // The post-it, and the PDF's own words.
    wait_for(&mut h, "2 matches in 1 paper");
    h.get_by_label_contains("Page 1: Compare with RNN baselines").click();
    h.run_steps(3);
    let w = h.state().ws.as_ref().unwrap();
    let note = w.library.papers[0].annotations.iter().find(|a| a.text.starts_with("Compare")).unwrap().id;
    assert_eq!(w.reader.open_editor(), Some(note));
}

#[test]
fn results_follow_the_filters_and_fold() {
    let dir = tempfile::tempdir().unwrap();
    let root = workspace(dir.path());
    let mut h = search(dir.path(), root, "th");
    wait_for(&mut h, "more");
    let rows = |h: &Harness<'static, ThesisApp>| h.query_all_by_label_contains("Page ").count();
    assert_eq!(rows(&h), 3);
    h.get_by_label_contains("Show ").click();
    h.run_steps(3);
    assert!(rows(&h) > 3);
    h.get_by_label("Show fewer").click();
    h.run_steps(3);
    assert_eq!(rows(&h), 3);

    h.state_mut().ws.as_mut().unwrap().lib_ui.status = Some(crate::library::ReadStatus::Read);
    // Said once the text of the PDFs is saved, which can come after the matches.
    wait_for(&mut h, "No matches inside the papers");

    // One letter is no search yet: the papers stay listed.
    let w = h.state_mut().ws.as_mut().unwrap();
    w.lib_ui.status = None;
    w.lib_ui.query = "q".into();
    h.run_steps(3);
    h.get_by_label("2 of 2 papers");
}

/// The app's fonts lack some of what papers are written with; the tests stop
/// at a character that can't be drawn.
#[test]
fn symbols_without_a_glyph_dont_get_in_the_way() {
    let dir = tempfile::tempdir().unwrap();
    let root = workspace(dir.path());
    let mut h = search(dir.path(), root, "convolution");
    let w = h.state_mut().ws.as_mut().unwrap();
    let id = w.library.papers[0].id;
    w.library.get_mut(id).unwrap().add_annotation(1, [255, 221, 0], AnnotationKind::Sticky { pos: [9.0, 9.0] }, "convolution f \u{2217} g".into());
    wait_for(&mut h, "convolution f \u{2217} g");
}
