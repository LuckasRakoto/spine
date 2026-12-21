use super::*;

fn entry(fields: &[(&str, &str)]) -> BibEntry {
    let mut e = BibEntry::default();
    for (k, v) in fields {
        e.set(k, v);
    }
    e
}

#[test]
fn parses_basic_entries() {
    let src = r#"
            % a comment
            @article{smith2020,
              author = {Smith, John and Doe, Jane},
              title = "A {Deep} Study",
              year = 2020,
              journal = {J. Things},
            }
            @Book{knuth84, title={The {\TeX}book}, author={Donald E. Knuth}, publisher={Addison-Wesley}, year={1984}}
        "#;
    let r = parse_bibtex(src);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(r.entries.len(), 2);
    let a = &r.entries[0];
    assert_eq!(a.entry_type, "article");
    assert_eq!(a.key, "smith2020");
    assert_eq!(a.get("title"), "A {Deep} Study");
    assert_eq!(a.get("year"), "2020");
    assert_eq!(r.entries[1].entry_type, "book");
    assert_eq!(r.entries[1].get("title"), r"The {\TeX}book");
}

#[test]
fn handles_strings_concatenation_and_months() {
    let src = r#"
            @string{ieee = "IEEE Transactions"}
            @comment{ this @article{ignored, title={x}} is skipped }
            @preamble{ "\newcommand{\foo}{bar}" }
            @article{k1, journal = ieee # " on Stuff", month = mar, title={T}, year={2001}}
        "#;
    let r = parse_bibtex(src);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(r.entries.len(), 1);
    assert_eq!(r.entries[0].get("journal"), "IEEE Transactions on Stuff");
    assert_eq!(r.entries[0].get("month"), "March");
}

#[test]
fn recovers_from_broken_entries() {
    let src = "@article{bad, title = }\n@misc{good, title={Fine}}";
    let r = parse_bibtex(src);
    assert_eq!(r.entries.len(), 1);
    assert_eq!(r.entries[0].key, "good");
    assert_eq!(r.errors.len(), 1);
    assert!(r.errors[0].contains("line 1"));
}

#[test]
fn parenthesis_delimited_entries() {
    let r = parse_bibtex("@misc(paren, title = {Hello (world)})");
    assert_eq!(r.entries.len(), 1);
    assert_eq!(r.entries[0].get("title"), "Hello (world)");
}

#[test]
fn roundtrip_serialization() {
    let e = entry(&[("author", "Smith, John"), ("title", "On {GPU}s"), ("year", "2021"), ("journal", "JMLR"), ("zzz", "custom")]);
    let mut e = e;
    e.key = "smith2021gpus".into();
    let text = e.to_bibtex();
    assert!(text.starts_with("@article{smith2021gpus,\n"));
    // required fields come first, in spec order, custom fields last
    let author_pos = text.find("author").unwrap();
    let journal_pos = text.find("journal").unwrap();
    let zzz_pos = text.find("zzz").unwrap();
    assert!(author_pos < journal_pos && journal_pos < zzz_pos);
    let back = parse_bibtex(&text);
    assert_eq!(back.entries, vec![e]);
}

#[test]
fn unbalanced_braces_are_escaped_on_write() {
    assert!(!braces_balanced("a { b"));
    assert!(braces_balanced("{a}{b}"));
    assert!(!braces_balanced("}{"));
    assert_eq!(normalize_value("}a {b} c{"), "a {b} c");
    let mut e = entry(&[("title", "broken { title")]);
    e.key = "x".into();
    let back = parse_bibtex(&e.to_bibtex());
    assert_eq!(back.entries.len(), 1);
    assert_eq!(back.entries[0].get("title"), "broken title");
}

#[test]
fn set_removes_empty_values_and_lowercases() {
    let mut e = BibEntry::default();
    e.set("Title", "X");
    assert_eq!(e.get("title"), "X");
    e.set("title", "   ");
    assert!(e.fields.is_empty());
}

#[test]
fn missing_required_fields_with_alternatives() {
    let mut e = BibEntry { entry_type: "book".into(), ..Default::default() };
    e.set("title", "T");
    e.set("publisher", "P");
    e.set("year", "2000");
    assert_eq!(e.missing_required(), vec!["author|editor"]);
    e.set("editor", "Someone");
    assert!(e.missing_required().is_empty());
    let misc = BibEntry { entry_type: "misc".into(), ..Default::default() };
    assert!(misc.missing_required().is_empty());
}

#[test]
fn author_splitting_and_last_names() {
    let a = split_authors("Smith, John and {Barnes and Noble} and Jane van Doe");
    assert_eq!(a, vec!["Smith, John", "{Barnes and Noble}", "Jane van Doe"]);
    assert_eq!(last_name("Smith, John"), "Smith");
    assert_eq!(last_name("{Barnes and Noble}"), "{Barnes and Noble}");
    assert_eq!(last_name("Jane Doe"), "Doe");
    assert_eq!(last_name("Plato"), "Plato");
}

#[test]
fn display_helpers() {
    let e = entry(&[("author", "Smith, J. and Doe, A. and Roe, B."), ("title", "The {LSTM} Paper"), ("booktitle", "NeurIPS")]);
    assert_eq!(e.display_authors(), "Smith et al.");
    assert_eq!(e.display_title(), "The LSTM Paper");
    assert_eq!(e.display_venue(), "NeurIPS");
    let two = entry(&[("author", "Ann Smith and Bob Jones")]);
    assert_eq!(two.display_authors(), "Smith & Jones");
    assert_eq!(BibEntry::default().display_title(), "(untitled)");
}

#[test]
fn latex_to_plain_handles_accents() {
    assert_eq!(latex_to_plain(r#"G{\"o}del"#), "Gödel");
    assert_eq!(latex_to_plain(r"Erd\H{o}s"), "Erdős");
    assert_eq!(latex_to_plain(r"Fran\c{c}ois"), "François");
    assert_eq!(latex_to_plain(r"Andr\'e"), "André");
    assert_eq!(latex_to_plain(r"\textit{Deep} learning \& more"), "Deep learning & more");
    assert_eq!(latex_to_plain(r"Stra{\ss}e"), "Straße");
    assert_eq!(latex_to_plain("a~b"), "a b");
}

#[test]
fn key_generation() {
    let e = entry(&[("author", r#"G{\"o}del, Kurt and Other, A."#), ("year", "1931"), ("title", "On Formally Undecidable Propositions")]);
    assert_eq!(generate_key(&e), "godel1931formally");
    let e = entry(&[("author", "Jürgen Schmidhuber"), ("year", "c. 2015"), ("title", "The Deep Learning")]);
    assert_eq!(generate_key(&e), "schmidhuber2015deep");
    assert_eq!(generate_key(&BibEntry::default()), "ref");
}

#[test]
fn unique_keys() {
    let taken = ["k", "ka"];
    assert_eq!(unique_key("new", |k| taken.contains(&k)), "new");
    assert_eq!(unique_key("k", |k| taken.contains(&k)), "kb");
}

#[test]
fn key_validation() {
    assert!(is_valid_key("smith2020:deep-learning_v2"));
    assert!(!is_valid_key(""));
    assert!(!is_valid_key("has space"));
    assert!(!is_valid_key("comma,key"));
    assert!(!is_valid_key("brace{"));
}

#[test]
fn spec_lookup_is_case_insensitive() {
    assert_eq!(entry_spec("InProceedings").unwrap().name, "inproceedings");
    assert!(entry_spec("nonexistent").is_none());
}
