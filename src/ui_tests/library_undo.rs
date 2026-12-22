//! ⌘Z and ⇧⌘Z in the library: in the reader and the overview.

use super::reader::{mouse_drag, open_reader};
use super::*;
use crate::library::Paper;
use crate::pdfview::Tool;
use egui::{Key, Modifiers, vec2};

type H = Harness<'static, ThesisApp>;

fn paper(h: &H) -> &Paper {
    &h.state().ws.as_ref().unwrap().library.papers[0]
}

fn undo(h: &mut H) {
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run_steps(3);
}

fn redo(h: &mut H) {
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    h.run_steps(3);
}

fn set_tool(h: &mut H, tool: Tool) {
    h.state_mut().ws.as_mut().unwrap().reader.tool = tool;
    h.run_steps(2);
}

#[test]
fn undo_and_redo_annotations_in_the_reader() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = open_reader(dir.path(), crate::pdfview::tiny_pdf());
    let at = h.get_by_label("↔ Fit").rect().left_bottom() + vec2(60.0, 300.0);

    // Two pen strokes, then a post-it with some text.
    set_tool(&mut h, Tool::Pen);
    mouse_drag(&mut h, at, at + vec2(80.0, 40.0));
    mouse_drag(&mut h, at + vec2(0.0, 60.0), at + vec2(80.0, 100.0));
    let strokes = paper(&h).annotations.clone();
    assert_eq!(strokes.len(), 2);
    set_tool(&mut h, Tool::Sticky);
    mouse_click(&mut h, at + vec2(200.0, 0.0));
    h.run_steps(3);
    h.event(egui::Event::Text("hello".into()));
    h.run_steps(2);
    assert_eq!(paper(&h).annotations[2].text, "hello");

    // With the keyboard still in the note: its text, then the note itself.
    undo(&mut h);
    assert_eq!(paper(&h).annotations[2].text, "");
    undo(&mut h);
    assert_eq!(paper(&h).annotations, strokes);
    undo(&mut h);
    assert_eq!(paper(&h).annotations, strokes[..1]);
    for _ in 0..3 {
        redo(&mut h);
    }
    assert_eq!(paper(&h).annotations[2].text, "hello");
    undo(&mut h);
    undo(&mut h);
    assert_eq!(paper(&h).annotations, strokes);

    // One sweep of the eraser over both strokes comes back in one go.
    set_tool(&mut h, Tool::Eraser);
    mouse_drag(&mut h, at + vec2(40.0, -20.0), at + vec2(40.0, 140.0));
    h.run_steps(2);
    let left = paper(&h).annotations.len();
    assert!(left < 2, "erased something");
    undo(&mut h);
    assert_eq!(paper(&h).annotations, strokes);
    redo(&mut h);
    assert_eq!(paper(&h).annotations.len(), left);
    assert!(h.state().ws.as_ref().unwrap().library_dirty.is_some(), "it will be saved");
}

#[test]
fn undo_in_the_overview_leaves_the_search_box_and_the_editor_alone() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root);
    h.run_steps(3);
    let source = |h: &H| h.state().ws.as_ref().unwrap().editor.docs.iter().map(|d| d.text.clone()).collect::<Vec<_>>();
    h.get_by_label("Library").click();
    h.run_steps(2);
    let id = paper(&h).id;
    h.state_mut().ws.as_mut().unwrap().lib_ui.selected = Some(id);
    h.run_steps(2);
    let texts = source(&h);
    h.get_by_label("Read").click();
    h.run_steps(2);
    assert_eq!(paper(&h).status, crate::library::ReadStatus::Read);
    h.get_by_label("#nlp ✖").click();
    h.run_steps(2);
    assert_eq!(paper(&h).tags, ["transformers"]);

    // In the search box, undo is about what was typed there.
    h.get_by(|n| n.placeholder().is_some_and(|p| p.contains("Search title"))).focus();
    h.run_steps(2);
    h.event(egui::Event::Text("att".into()));
    h.run_steps(2);
    undo(&mut h);
    assert_eq!(paper(&h).tags, ["transformers"]);

    let notes = paper(&h).notes.clone();
    h.get_by(|n| n.role() == egui::accesskit::Role::MultilineTextInput && n.value().is_some_and(|v| v == notes)).focus();
    h.run_steps(2);
    h.event(egui::Event::Text("More. ".into()));
    h.run_steps(2);
    assert_ne!(paper(&h).notes, notes);
    undo(&mut h);
    assert_eq!(paper(&h).notes, notes);
    undo(&mut h);
    assert_eq!(paper(&h).tags, ["nlp", "transformers"]);
    undo(&mut h);
    assert_eq!(paper(&h).status, crate::library::ReadStatus::ToRead);
    redo(&mut h);
    assert_eq!(paper(&h).status, crate::library::ReadStatus::Read);
    assert_eq!(source(&h), texts, "the editor's text didn't change");
}

/// A deleted paper comes back with its place, PDF and annotations, and redo
/// deletes it again; undo then goes on with the paper's earlier changes.
#[test]
fn undo_brings_back_a_deleted_paper_with_its_pdf() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let config = crate::config::AppConfig { tour_seen: true, confirm_paper_delete: false, ..Default::default() };
    let mut h = harness_with(dir.path(), root, config);
    h.run_steps(3);
    h.get_by_label("Library").click();
    h.run_steps(2);
    let (id, other) = (paper(&h).id, h.state().ws.as_ref().unwrap().library.papers[1].id);
    let pdf = h.state().ws.as_ref().unwrap().ws.root.join(paper(&h).pdf.as_deref().unwrap());
    let bytes = std::fs::read(&pdf).unwrap();
    h.state_mut().ws.as_mut().unwrap().lib_ui.selected = Some(id);
    h.run_steps(2);
    h.get_by_label("#nlp ✖").click();
    h.run_steps(2);
    let before = paper(&h).clone();

    let delete = |h: &mut H| {
        h.state_mut().ws.as_mut().unwrap().lib_ui.confirm_delete = Some(id);
        h.run_steps(3);
        assert_eq!(paper(h).id, other);
        assert!(!pdf.exists());
    };
    // With another paper on screen, the deletion is still what undo undoes.
    h.state_mut().ws.as_mut().unwrap().lib_ui.selected = Some(other);
    delete(&mut h);
    undo(&mut h);
    assert_eq!(paper(&h), &before);
    assert_eq!(std::fs::read(&pdf).unwrap(), bytes);
    assert_eq!(h.state().ws.as_ref().unwrap().lib_ui.selected, Some(id));

    redo(&mut h);
    assert_eq!(paper(&h).id, other);
    assert!(!pdf.exists());
    undo(&mut h);
    undo(&mut h);
    assert_eq!(paper(&h).tags, ["nlp", "transformers"]);

    // Redo never deletes a paper that isn't on screen.
    delete(&mut h);
    undo(&mut h);
    h.state_mut().ws.as_mut().unwrap().lib_ui.selected = Some(other);
    h.run_steps(2);
    redo(&mut h);
    assert_eq!(paper(&h).id, id);

    // Its file name and key taken meanwhile: nothing is overwritten.
    delete(&mut h);
    std::fs::write(&pdf, b"another").unwrap();
    let mut e = BibEntry { entry_type: "misc".into(), key: before.entry.key.clone(), ..Default::default() };
    e.set("title", "Another");
    h.state_mut().ws.as_mut().unwrap().library.add(e);
    undo(&mut h);
    let back = paper(&h);
    assert_ne!(back.entry.key, before.entry.key);
    assert_ne!(back.pdf, before.pdf);
    assert_eq!(std::fs::read(&pdf).unwrap(), b"another");
    let root = &h.state().ws.as_ref().unwrap().ws.root;
    assert_eq!(std::fs::read(root.join(back.pdf.as_deref().unwrap())).unwrap(), bytes);
}
