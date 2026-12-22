use super::*;
use super::{annotations::*, files::*};

fn entry(key: &str, title: &str) -> BibEntry {
    let mut e = BibEntry { key: key.into(), ..Default::default() };
    e.set("title", title);
    e.set("author", "Doe, Jane");
    e.set("year", "2020");
    e
}

#[test]
fn add_get_remove() {
    let mut lib = Library::default();
    let a = lib.add(entry("a", "Alpha"));
    let b = lib.add(entry("b", "Beta"));
    assert_ne!(a, b);
    assert_eq!(lib.get(b).unwrap().entry.key, "b");
    assert!(lib.key_exists("a"));
    assert!(lib.key_taken_by_other("a", Some(b)));
    assert!(!lib.key_taken_by_other("a", Some(a)));
    assert_eq!(lib.remove(a).unwrap().entry.key, "a");
    assert!(lib.get(a).is_none());
    assert!(lib.remove(a).is_none());
}

#[test]
fn floating_papers_stay_out_of_the_bib_until_cited() {
    let mut lib = Library::default();
    assert!(!lib.has_references());
    let f = lib.add_floating(Path::new("/downloads/attention_is-all you-need.pdf"));
    let p = lib.get(f).unwrap();
    assert!(p.floating);
    assert_eq!((p.entry.get("title"), p.entry.key.as_str(), p.entry.entry_type.as_str()), ("attention is all you need", "attention", "misc"));
    let again = lib.add_floating(Path::new("Attention.pdf"));
    assert_eq!(lib.get(again).unwrap().entry.key, "attentiona", "keys stay unique");
    assert_eq!(title_from_file_name(Path::new("__.pdf")), "Untitled");
    lib.add(entry("doe2020", "Alpha"));
    let bib = lib.to_bibtex();
    assert!(bib.contains("doe2020") && !bib.contains("attention"), "{bib}");
    assert!(lib.has_references());

    // Saved only when set: libraries without floating papers don't change.
    let json = serde_json::to_string(&lib).unwrap();
    assert_eq!(json.matches("\"floating\":true").count(), 2);
    assert!(!json.contains("\"floating\":false"));
    let back: Library = serde_json::from_str(&json).unwrap();
    assert!(back.get(f).unwrap().floating && !back.papers[2].floating);

    assert_eq!(lib.bring_cited_into_bib(|k| k == "attention" || k == "doe2020"), vec!["attention"]);
    assert!(lib.to_bibtex().contains("@misc{attention,"));
    assert!(lib.bring_cited_into_bib(|k| k == "attention").is_empty(), "only once");
}

#[test]
fn save_and_load_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sub/library.json");
    let mut lib = Library::default();
    let id = lib.add(entry("k", "Title"));
    lib.get_mut(id).unwrap().notes = "Some notes\nmultiline".into();
    lib.get_mut(id).unwrap().tags = vec!["ml".into()];
    lib.save(&path).unwrap();
    let loaded = Library::load(&path).unwrap();
    assert_eq!(loaded.papers, lib.papers);
    // ids keep increasing after reload
    let mut loaded = loaded;
    assert!(loaded.add(entry("k2", "T")) > id);
}

#[test]
fn missing_library_file_is_empty_library() {
    let dir = tempfile::tempdir().unwrap();
    let lib = Library::load(&dir.path().join("nope.json")).unwrap();
    assert!(lib.papers.is_empty());
}

#[test]
fn corrupt_library_reports_error() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("library.json");
    std::fs::write(&p, "{not json").unwrap();
    assert!(Library::load(&p).is_err());
}

#[test]
fn search_matches_all_words_in_metadata_and_notes() {
    let mut lib = Library::default();
    let id = lib.add(entry("vaswani2017", "Attention Is All You Need"));
    lib.get_mut(id).unwrap().notes = "transformer architecture".into();
    lib.get_mut(id).unwrap().tags = vec!["nlp".into()];
    let p = lib.get(id).unwrap();
    assert!(p.matches(""));
    assert!(p.matches("attention 2020"));
    assert!(p.matches("TRANSFORMER"));
    assert!(p.matches("nlp doe"));
    assert!(!p.matches("attention vision"));
}

#[test]
fn bib_export_sorted_and_only_writes_on_change() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("references.bib");
    let mut lib = Library::default();
    lib.add(entry("zeta", "Z"));
    lib.add(entry("Alpha", "A"));
    let text = lib.to_bibtex();
    assert!(text.starts_with(BIB_HEADER));
    assert!(text.find("Alpha").unwrap() < text.find("zeta").unwrap());
    assert!(lib.export_bib(&path).unwrap());
    assert!(!lib.export_bib(&path).unwrap(), "unchanged content must not be rewritten");
    let parsed = bibtex::parse_bibtex(&std::fs::read_to_string(&path).unwrap());
    assert_eq!(parsed.entries.len(), 2);
}

#[test]
fn bib_export_backs_up_foreign_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("references.bib");
    std::fs::write(&path, "@misc{hand, title={Written by hand}}").unwrap();
    let mut lib = Library::default();
    lib.add(entry("x", "X"));
    lib.export_bib(&path).unwrap();
    let backup = std::fs::read_to_string(dir.path().join("references.bib.bak")).unwrap();
    assert!(backup.contains("Written by hand"));
}

#[test]
fn adding_keys_uses_existing_bibtex_entries() {
    let mut lib = Library::default();
    lib.add(entry("have", "Already here"));
    let sources = vec![
        "@article{known, title={From the first file}, year={2020}}".to_string(),
        "@book{known, title={Duplicate, ignored}} @misc{other, title={Second file}}".to_string(),
    ];
    let keys: Vec<String> = ["known", "other", "unknown", "have"].map(String::from).to_vec();
    assert_eq!(lib.add_keys(&keys, &sources), (2, 1));
    let get = |k: &str| lib.papers.iter().find(|p| p.entry.key == k).unwrap();
    assert_eq!(get("known").entry.get("title"), "From the first file");
    assert_eq!(get("known").entry.entry_type, "article");
    assert_eq!(get("other").entry.get("title"), "Second file");
    assert_eq!(get("unknown").entry.entry_type, "misc");
    assert_eq!(get("have").entry.get("title"), "Already here");
    assert_eq!(lib.papers.len(), 4, "nothing added twice");
}

#[test]
fn import_skips_duplicates() {
    let mut lib = Library::default();
    lib.add(entry("dup", "Existing"));
    let s = lib.import_bibtex("@article{dup, title={X}} @book{new, title={Y}} @misc{broken, title=}");
    assert_eq!(s.added, 1);
    assert_eq!(s.skipped_duplicates, vec!["dup"]);
    assert_eq!(s.errors.len(), 1);
    assert_eq!(lib.papers.len(), 2);
}

#[test]
fn tags_are_unique_and_sorted() {
    let mut lib = Library::default();
    let a = lib.add(entry("a", "A"));
    let b = lib.add(entry("b", "B"));
    lib.get_mut(a).unwrap().tags = vec!["vision".into(), "ml".into()];
    lib.get_mut(b).unwrap().tags = vec!["ml".into()];
    assert_eq!(lib.all_tags(), vec!["ml", "vision"]);
}

#[test]
fn annotations_add_hit_remove() {
    let mut lib = Library::default();
    let id = lib.add(entry("a", "A"));
    let p = lib.get_mut(id).unwrap();
    let h = p.add_annotation(0, [255, 0, 0], AnnotationKind::Highlight { rect: [100.0, 50.0, 10.0, 40.0], lines: vec![] }, String::new());
    let ink = p.add_annotation(
        0,
        [0, 0, 255],
        AnnotationKind::Ink { points: vec![[0.0, 200.0], [100.0, 200.0]], width: 2.0 },
        String::new(),
    );
    let s = p.add_annotation(1, [255, 255, 0], AnnotationKind::Sticky { pos: [300.0, 300.0] }, "Check this".into());
    assert_ne!(h, ink);
    // highlight rect is normalised
    assert_eq!(p.annotations[0].bounds(), [10.0, 40.0, 100.0, 50.0]);
    assert_eq!(p.annotation_at(0, 50.0, 45.0, 0.0), Some(h));
    assert_eq!(p.annotation_at(0, 50.0, 201.5, 1.0), Some(ink));
    assert_eq!(p.annotation_at(0, 50.0, 210.0, 1.0), None);
    assert_eq!(p.annotation_at(1, 305.0, 305.0, 0.0), Some(s));
    assert_eq!(p.annotation_at(0, 305.0, 305.0, 0.0), None, "page must match");
    let order: Vec<u64> = p.annotations_in_reading_order().iter().map(|a| a.id).collect();
    assert_eq!(order, vec![h, ink, s]);
    assert_eq!(p.remove_annotation(ink).unwrap().kind_label(), "Drawing");
    // ids are never reused
    let next = p.add_annotation(0, [0, 0, 0], AnnotationKind::Sticky { pos: [0.0, 0.0] }, String::new());
    assert!(next > s);
}

/// Highlighted text is hit on its lines only, and boxes saved by earlier
/// versions (without `lines`) still load.
#[test]
fn text_highlights_have_lines() {
    let old: AnnotationKind = serde_json::from_str(r#"{"Highlight":{"rect":[1.0,2.0,3.0,4.0]}}"#).unwrap();
    assert_eq!(old, AnnotationKind::Highlight { rect: [1.0, 2.0, 3.0, 4.0], lines: vec![] });
    assert_eq!(serde_json::to_string(&old).unwrap(), r#"{"Highlight":{"rect":[1.0,2.0,3.0,4.0]}}"#);

    let mut lib = Library::default();
    let id = lib.add(entry("a", "A"));
    let p = lib.get_mut(id).unwrap();
    let lines = vec![[50.0, 0.0, 100.0, 10.0], [0.0, 12.0, 30.0, 22.0]];
    let h = p.add_annotation(0, [255, 0, 0], AnnotationKind::Highlight { rect: [0.0, 0.0, 100.0, 22.0], lines }, String::new());
    assert_eq!(p.annotation_at(0, 60.0, 5.0, 0.0), Some(h));
    assert_eq!(p.annotation_at(0, 10.0, 15.0, 0.0), Some(h));
    assert_eq!(p.annotation_at(0, 10.0, 5.0, 0.0), None, "before the first line's start");
}

#[test]
fn open_tracking_and_progress() {
    let mut lib = Library::default();
    let id = lib.add(entry("a", "A"));
    let p = lib.get_mut(id).unwrap();
    assert_eq!(p.progress(), None);
    p.last_page = 50;
    p.record_open(10);
    assert_eq!(p.open_count, 1);
    assert!(p.last_opened.is_some());
    assert_eq!(p.last_page, 0, "out-of-range last page is reset");
    p.last_page = 4;
    assert_eq!(p.progress(), Some(0.5));
}

#[test]
fn old_library_files_without_new_fields_still_load() {
    let json = r#"{"papers":[{"id":3,"entry":{"entry_type":"misc","key":"k","fields":{}}}],"next_id":4}"#;
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("library.json");
    std::fs::write(&p, json).unwrap();
    let lib = Library::load(&p).unwrap();
    assert_eq!(lib.papers[0].annotations.len(), 0);
    assert_eq!(lib.papers[0].open_count, 0);
}

#[test]
fn date_formatting() {
    assert_eq!(format_date(0), "1970-01-01");
    assert_eq!(format_date(951_782_400), "2000-02-29");
    assert_eq!(format_date(1_798_675_200), "2026-12-31");
}

#[test]
fn importing_pdfs_copies_into_papers_folder() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let papers = root.join("papers");
    let outside = root.join("download.pdf");
    std::fs::write(&outside, b"%PDF-1.4 a").unwrap();
    let rel = import_pdf(root, &papers, "smith2020", &outside).unwrap();
    assert_eq!(rel, "papers/smith2020.pdf");
    assert!(outside.exists(), "source is copied, not moved");
    let rel2 = import_pdf(root, &papers, "smith2020", &outside).unwrap();
    assert_eq!(rel2, "papers/smith2020-2.pdf", "never overwrites");
    let in_place = import_pdf(root, &papers, "other", &papers.join("smith2020.pdf")).unwrap();
    assert_eq!(in_place, "papers/smith2020.pdf", "files already in papers/ are reused");
}

#[test]
fn pdf_names_are_sanitized() {
    assert_eq!(pdf_file_name("smith:2020/x"), "smith_2020_x.pdf");
    assert_eq!(pdf_file_name(""), "paper.pdf");
}
