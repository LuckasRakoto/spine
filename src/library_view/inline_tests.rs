//! Which details of a paper are listed, and which can be added.

use super::*;

fn entry(kind: &str, fields: &[(&str, &str)]) -> BibEntry {
    let mut e = BibEntry { entry_type: kind.into(), key: "k".into(), ..Default::default() };
    for (f, v) in fields {
        e.set(f, v);
    }
    e
}

#[test]
fn filled_and_required_fields_are_listed() {
    let e = entry("article", &[("title", "T"), ("author", "A"), ("year", "2020"), ("doi", "10.1/x"), ("custom", "c"), ("abstract", "long")]);
    assert_eq!(detail_fields(&e, None), ["journal", "year", "doi", "custom"]);
    // The one being added is there too, in its place.
    assert_eq!(detail_fields(&e, Some("volume")), ["journal", "year", "volume", "doi", "custom"]);
    assert_eq!(detail_fields(&e, Some("keywords")), ["journal", "year", "doi", "custom", "keywords"]);
    assert_eq!(detail_fields(&e, Some(KEY)), ["journal", "year", "doi", "custom"]);
}

#[test]
fn one_of_several_required_fields_is_enough() {
    let e = entry("inbook", &[("editor", "E"), ("pages", "1--2")]);
    assert_eq!(detail_fields(&e, None), ["editor", "pages", "publisher", "year"]);
    assert!(!shows_author(&e), "it has an editor instead");
    let more = addable_fields(&e, &detail_fields(&e, None));
    assert!(more.contains(&"author") && more.contains(&"chapter") && !more.contains(&"pages"));
    assert_eq!(detail_fields(&entry("inbook", &[]), None), ["chapter", "publisher", "year"]);
}

#[test]
fn fields_on_screen_are_not_offered_again() {
    let e = entry("article", &[("volume", "3")]);
    let more = addable_fields(&e, &detail_fields(&e, None));
    assert_eq!(more, ["number", "pages", "month", "doi", "url", "issn", "note", "abstract", "keywords"]);
    // A type of one's own has no list, but the common fields.
    let e = entry("dataset", &[("version", "2")]);
    assert_eq!(detail_fields(&e, None), ["version"]);
    assert_eq!(addable_fields(&e, &detail_fields(&e, None)), ["abstract", "keywords"]);
}

#[test]
fn labels() {
    assert_eq!(["doi", "booktitle", "year"].map(field_label), ["DOI", "Book title", "Year"]);
}
