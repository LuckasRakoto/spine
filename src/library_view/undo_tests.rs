//! The library's undo steps, without the UI.

use super::*;
use crate::library::{AnnotationKind, Library};
use std::path::Path;

fn library() -> (Library, u64) {
    let mut lib = Library::default();
    let id = lib.add_floating(Path::new("a.pdf"));
    (lib, id)
}

fn sticky(p: &mut Paper, page: usize) -> u64 {
    p.add_annotation(page, [1, 2, 3], AnnotationKind::Sticky { pos: [0.0, 0.0] }, String::new())
}

fn ids(p: &Paper) -> Vec<u64> {
    p.annotations.iter().map(|a| a.id).collect()
}

#[test]
fn each_kind_of_change_is_undone_and_redone() {
    let (mut lib, id) = library();
    let p = lib.get_mut(id).unwrap();
    let mut h = LibraryHistory::default();
    h.look(p);
    let start = Content::of(p);
    let changes: [fn(&mut Paper); 6] = [
        |p| p.notes = "n".into(),
        |p| p.ideas = "i".into(),
        |p| p.tags.push("t".into()),
        |p| p.status = ReadStatus::Read,
        |p| p.rating = 4,
        |p| {
            sticky(p, 0);
        },
    ];
    let mut states = vec![start];
    for change in changes {
        change(p);
        h.record(p, 0.0, None);
        states.push(Content::of(p));
    }
    for s in states.iter().rev().skip(1) {
        assert!(h.travel(p, true).is_some());
        assert_eq!(&Content::of(p), s);
    }
    assert!(h.travel(p, true).is_none());
    for s in &states[1..] {
        assert!(h.travel(p, false).is_some());
        assert_eq!(&Content::of(p), s);
    }
    assert!(h.travel(p, false).is_none());
}

#[test]
fn a_sweep_of_the_eraser_is_one_step_and_keeps_the_order() {
    let (mut lib, id) = library();
    let p = lib.get_mut(id).unwrap();
    let all: Vec<u64> = (0..5).map(|i| sticky(p, i)).collect();
    let mut h = LibraryHistory::default();
    h.look(p);
    for i in [3, 0, 1] {
        p.remove_annotation(all[i]);
        h.record(p, i as f64 * 10.0, Some(7.0));
    }
    // Another press is another step.
    p.remove_annotation(all[4]);
    h.record(p, 50.0, Some(8.0));
    assert_eq!(ids(p), [all[2]]);
    h.travel(p, true);
    assert_eq!(ids(p), [all[2], all[4]]);
    h.travel(p, true);
    assert_eq!(ids(p), all);
    assert!(h.travel(p, true).is_none());
    h.travel(p, false);
    assert_eq!(ids(p), [all[2], all[4]]);
}

#[test]
fn typing_is_grouped_by_field_and_pauses() {
    let (mut lib, id) = library();
    let p = lib.get_mut(id).unwrap();
    let mut h = LibraryHistory::default();
    h.look(p);
    let note = sticky(p, 0);
    h.record(p, 0.0, None);
    for (t, text) in [(0.1, "a"), (0.5, "ab"), (3.0, "abc")] {
        p.annotation_mut(note).unwrap().text = text.into();
        h.record(p, t, None);
    }
    p.notes = "x".into();
    h.record(p, 3.1, None);
    let text = |p: &Paper| p.annotations.first().map(|a| a.text.clone());
    h.travel(p, true);
    assert_eq!((p.notes.as_str(), text(p).as_deref()), ("", Some("abc")));
    h.travel(p, true);
    assert_eq!(text(p).as_deref(), Some("ab"));
    h.travel(p, true);
    assert_eq!(text(p).as_deref(), Some(""), "the note itself is a step of its own");
    h.travel(p, true);
    assert_eq!(text(p), None);
}

#[test]
fn papers_have_their_own_steps_and_a_new_change_drops_only_their_redo() {
    let (mut lib, a) = library();
    let b = lib.add_floating(Path::new("b.pdf"));
    let mut h = LibraryHistory::default();
    for id in [a, b] {
        let p = lib.get_mut(id).unwrap();
        h.look(p);
        p.rating = 3;
        h.record(p, 0.0, None);
    }
    h.travel(lib.get_mut(a).unwrap(), true);
    assert_eq!((lib.get(a).unwrap().rating, lib.get(b).unwrap().rating), (0, 3));
    h.travel(lib.get_mut(b).unwrap(), true);
    let p = lib.get_mut(b).unwrap();
    p.rating = 5;
    h.record(p, 1.0, None);
    assert!(h.travel(lib.get_mut(b).unwrap(), false).is_none());
    assert!(h.travel(lib.get_mut(a).unwrap(), false).is_some());
}

#[test]
fn the_caret_goes_after_what_changed() {
    assert_eq!(caret_after("one two", "one"), 3);
    assert_eq!(caret_after("one", "one two"), 7);
    assert_eq!(caret_after("é b", "é à b"), 4);
    assert_eq!(caret_after("aaa", "aa"), 2);
}
