use super::*;

fn q(text: &str, case_sensitive: bool, whole_word: bool) -> Query {
    Query { text: text.into(), case_sensitive, whole_word }
}

fn found<'a>(text: &'a str, query: &Query) -> Vec<&'a str> {
    matches(text, query).into_iter().map(|r| &text[r]).collect()
}

fn source(rel: &str, text: &str) -> Source {
    Source { path: rel.into(), rel: rel.into(), open: Some(text.into()) }
}

#[test]
fn case_and_whole_words() {
    let t = "Model model models remodel model_a \\model{x}";
    assert_eq!(found(t, &q("model", false, false)).len(), 6);
    assert_eq!(found(t, &q("model", true, false)).len(), 5);
    assert_eq!(found(t, &q("model", false, true)), ["Model", "model", "model"]);
    // Only an end that is a letter has to end a word.
    assert_eq!(found("\\cite{a}b x\\cite{a}", &q("\\cite{a}", true, true)).len(), 2);
    assert!(found(t, &q("", false, false)).is_empty());
    assert_eq!(found("aaaa", &q("aa", true, false)).len(), 2, "no overlaps");
}

#[test]
fn accents_and_letters_that_change_length() {
    assert_eq!(found("Équipe, ÉQUIPE, équipe", &q("équipe", false, false)), ["Équipe", "ÉQUIPE", "équipe"]);
    assert_eq!(found("été étés", &q("été", false, true)), ["été"]);
    // İ becomes two characters in lower case; places after it stay right.
    assert_eq!(found("İİ Label", &q("label", false, false)), ["Label"]);
    assert!(found("İ", &q("i", false, false)).is_empty(), "not half a letter");
    assert_eq!(found("aİb", &q("İ", false, false)), ["İ"]);
}

#[test]
fn hits_know_their_line() {
    let r = run(q("x", true, false), vec![source("a.tex", "x\r\n\r\n  x x\nno\nx"), source("b.tex", "none")]);
    assert_eq!(r.files.len(), 1);
    let at: Vec<_> = r.files[0].hits.iter().map(|h| (h.line, h.range.start - h.line_start)).collect();
    assert_eq!(at, [(1, 0), (3, 2), (3, 4), (5, 0)]);
}

#[test]
fn files_that_cannot_be_searched_are_named() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("latin1.tex"), b"caf\xe9").unwrap();
    std::fs::File::create(dir.path().join("big.csv")).unwrap().set_len(MAX_FILE + 1).unwrap();
    std::fs::write(dir.path().join("ok.tex"), "café").unwrap();
    let sources = ["latin1.tex", "big.csv", "gone.tex", "ok.tex"].map(|rel| Source { path: dir.path().join(rel), rel: rel.into(), open: None });
    let r = run(q("caf", false, false), sources.into());
    assert_eq!(r.files.iter().map(|f| f.rel.as_str()).collect::<Vec<_>>(), ["ok.tex"]);
    assert_eq!(r.skipped.len(), 3, "{:?}", r.skipped);
}

#[test]
fn matches_left_out_stay_out() {
    let search = |text: &str| run(q("cat", false, false), vec![source("a.tex", text)]);
    let mut out = LeftOut::default();
    let r = search("cat Cat cat");
    let f = &r.files[0];
    out.set(f, &f.hits[1..2], true);
    assert_eq!(out.chosen(f).count(), 2);

    // Text typed before it moves it along.
    let r = search("a cat, cat Cat cat");
    out.follow(&r);
    let f = &r.files[0];
    assert!(out.contains(f, &f.hits[2]));
    assert_eq!(out.chosen(f).count(), 3);

    // Replacing leaves it, and it is still left out of the next one.
    let text = out.replace(f, "concat");
    assert_eq!(text, "a concat, concat Cat concat");
    let r = search(&text);
    out.follow(&r);
    let f = &r.files[0];
    assert!(out.contains(f, &f.hits[2]));
    assert_eq!(out.chosen(f).count(), 3);

    // Gone from the text: forgotten.
    out.follow(&search("cat dog"));
    let r = search("a concat, concat Cat concat");
    assert_eq!(out.chosen(&r.files[0]).count(), 4);
}

#[test]
fn the_generated_bib_is_found_but_never_replaced() {
    let bib = format!("{}@book{{cat,}}\n", crate::library::BIB_HEADER);
    let r = run(q("cat", false, false), vec![source("references.bib", &bib)]);
    assert!(r.files[0].generated);
    assert_eq!(LeftOut::default().chosen(&r.files[0]).count(), 0);
}
