//! Tests of reading, keeping and searching the papers' text.

use super::*;

fn text(pages: &[&str]) -> PaperText {
    PaperText { stamp: None, pages: pages.iter().map(|p| p.to_string()).collect() }
}

/// Polls until the PDFs are read.
fn read_all(index: &mut PaperIndex, root: &Path, cache: &Path, pdfs: &[&str]) {
    let start = Instant::now();
    loop {
        index.poll(&egui::Context::default(), root, cache, pdfs.iter().map(|p| p.to_string()).collect());
        if index.reading().is_none() {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "reading takes too long");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn hits_say_where_they_are_and_what_is_around() {
    let words = "word ".repeat(60);
    let t = text(&["Nothing here.", &format!("{words}Self-atten-\ntion wins. {words}"), "attention, ATTENTION"]);
    let hits = find(&t, &normalize("Attention", false));
    assert_eq!(hits.total, 3);
    assert_eq!(hits.list.iter().map(|h| (h.page, h.nth)).collect::<Vec<_>>(), [(1, 0), (2, 0), (2, 1)]);
    let s = &hits.list[0].snippet;
    assert_eq!(s.found, "atten-tion");
    assert!(s.before.starts_with("…word ") && s.before.ends_with(" Self-"), "{s:?}");
    assert!(s.after.starts_with(" wins. word") && s.after.ends_with("word…"), "{s:?}");
    assert_eq!(hits.list[1].snippet, Snippet { before: String::new(), found: "attention".into(), after: ", ATTENTION".into() });
}

#[test]
fn many_hits_are_counted_but_not_all_kept() {
    let hits = find(&text(&["a ".repeat(500).as_str()]), &['a']);
    assert_eq!((hits.total, hits.list.len()), (500, MAX_HITS));
}

#[test]
fn notes_match_over_their_line_breaks() {
    let s = find_in_note("Compare with\n\nRNN baselines", "with rnn").unwrap();
    assert_eq!((s.before.as_str(), s.found.as_str(), s.after.as_str()), ("Compare ", "with RNN", " baselines"));
    assert_eq!(find_in_note("Compare", "rnn"), None);
}

#[test]
fn text_is_read_once_and_again_when_the_pdf_changes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let cache = cache_file(&root.join("prefs/config.json"), root);
    std::fs::write(root.join("a.pdf"), crate::pdfview::tiny_pdf()).unwrap();
    std::fs::write(root.join("broken.pdf"), b"not a PDF").unwrap();
    let pdfs = ["a.pdf", "broken.pdf", "missing.pdf"];
    let mut index = PaperIndex::default();
    read_all(&mut index, root, &cache, &pdfs);
    assert!(index.search("world second", pdfs.into_iter()));
    assert_eq!(index.hits("a.pdf").unwrap().total, 1, "over the line break");
    assert_eq!(index.hits("broken.pdf").unwrap().total, 0);
    assert!(!index.has_no_text("a.pdf") && index.has_no_text("broken.pdf") && index.has_no_text("missing.pdf"));

    // Kept for the next start: the file on disk is what is used.
    let json = std::fs::read_to_string(&cache).unwrap();
    assert!(!json.contains("missing.pdf"), "tried again next time");
    std::fs::write(&cache, json.replace("brave", "kept")).unwrap();
    let mut index = PaperIndex::default();
    read_all(&mut index, root, &cache, &pdfs);
    index.search("hello kept world", pdfs.into_iter());
    assert_eq!(index.hits("a.pdf").unwrap().total, 1);

    // Another PDF in its place.
    let mut other = crate::pdfview::tiny_pdf();
    other.extend_from_slice(b"\n");
    std::fs::write(root.join("a.pdf"), other).unwrap();
    index.refresh();
    read_all(&mut index, root, &cache, &pdfs);
    index.search("hello brave world", pdfs.into_iter());
    assert_eq!(index.hits("a.pdf").unwrap().total, 1);

    // A paper that leaves the library takes its text with it.
    read_all(&mut index, root, &cache, &["broken.pdf"]);
    assert!(!std::fs::read_to_string(&cache).unwrap().contains("brave"));
}

#[test]
fn each_project_has_its_own_file() {
    let config = Path::new("/prefs/config.json");
    let (a, b) = (cache_file(config, Path::new("/a")), cache_file(config, Path::new("/b")));
    assert_ne!(a, b);
    assert!(a.starts_with("/prefs/paper-text"));
}
