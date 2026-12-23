//! Clicking a detail of a paper in the library edits just that one.

use super::*;
use egui::Key;
use egui::accesskit::Role;

type H = Harness<'static, ThesisApp>;

fn open_paper(dir: &Path) -> (H, PathBuf) {
    let root = demo_workspace(dir);
    let mut h = harness(dir, root.clone());
    h.run_steps(3);
    assert!(step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().is_some_and(|w| w.scan.citations.contains_key("missing2022"))));
    h.get_by_label("Library").click();
    h.run_steps(2);
    let id = entry(&h, 0).0;
    ws(&mut h).lib_ui.selected = Some(id);
    h.run_steps(3);
    (h, root)
}

fn ws(h: &mut H) -> &mut crate::app::WsState {
    h.state_mut().ws.as_mut().unwrap()
}

fn entry(h: &H, i: usize) -> (u64, BibEntry) {
    let p = &h.state().ws.as_ref().unwrap().library.papers[i];
    (p.id, p.entry.clone())
}

fn editing(h: &H) -> bool {
    h.state().ws.as_ref().unwrap().lib_ui.inline.is_some()
}

/// A real click on the text furthest right: the details, not the list.
fn click(h: &mut H, label: &str) {
    let at = h.get_all_by_label(label).map(|n| n.rect()).max_by(|a, b| a.left().total_cmp(&b.left())).expect("on screen").center();
    mouse_click(h, at);
    h.run_steps(2);
}

/// Replace what's in the input that has the keyboard.
fn retype(h: &mut H, text: &str) {
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.step();
    h.event(egui::Event::Text(text.into()));
    h.run_steps(2);
}

#[test]
fn a_click_edits_one_detail_and_enter_or_a_click_elsewhere_saves() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, root) = open_paper(dir.path());

    click(&mut h, "2017");
    assert!(editing(&h));
    assert!(h.state().ws.as_ref().unwrap().form.is_none(), "not the whole form");
    retype(&mut h, "2018");
    assert_eq!(entry(&h, 0).1.get("year"), "2017", "not before it's done");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(!editing(&h));
    assert_eq!(entry(&h, 0).1.get("year"), "2018");

    // Esc leaves it as it was.
    click(&mut h, "2018");
    retype(&mut h, "1999");
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(!editing(&h));
    assert_eq!(entry(&h, 0).1.get("year"), "2018");

    // Straight from one detail to the next: the first is saved.
    click(&mut h, "Vaswani, Ashish; Shazeer, Noam; Parmar, Niki");
    retype(&mut h, "Vaswani, Ashish and\nOthers, Many");
    click(&mut h, "2018");
    assert!(editing(&h), "the year is open now");
    assert_eq!(entry(&h, 0).1.get("author"), "Vaswani, Ashish and Others, Many");
    retype(&mut h, "2020");
    // Leaving the library, or quitting, saves too.
    ws(&mut h).view = View::Write;
    h.run_steps(3);
    assert!(!editing(&h));
    assert_eq!(entry(&h, 0).1.get("year"), "2020");
    ws(&mut h).view = View::Library;
    h.run_steps(3);
    click(&mut h, "Attention Is All You Need");
    retype(&mut h, "Attention, Again");
    h.state_mut().shutdown_for_test();
    let bib = std::fs::read_to_string(root.join("references.bib")).unwrap();
    assert!(bib.contains("{Attention, Again}") && bib.contains("{2020}"), "{bib}");
}

#[test]
fn what_cant_be_saved_stays_open_and_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, _) = open_paper(dir.path());

    click(&mut h, "vaswani2017attention");
    h.get_by_label_contains("a new key changes those");
    retype(&mut h, "lecun2015deep");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(editing(&h));
    h.get_by_label_contains("Another paper already uses the key");
    // Nor does another detail open over it, or the form.
    click(&mut h, "2017");
    h.get_by_label_contains("Another paper already uses the key");
    h.get_by_label("✏ Edit BibTeX").click();
    h.run_steps(2);
    assert!(h.state().ws.as_ref().unwrap().form.is_none());
    // Going to another paper drops it, and says so.
    let other = entry(&h, 1).0;
    ws(&mut h).lib_ui.selected = Some(other);
    h.run_steps(3);
    assert!(!editing(&h));
    h.get_by_label_contains("The citation key wasn't changed.");
    assert_eq!(entry(&h, 0).1.key, "vaswani2017attention");
}

#[test]
fn empty_fields_can_be_added_and_the_type_changed() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, _) = open_paper(dir.path());

    click(&mut h, "+ Add field");
    click(&mut h, "Pages");
    assert!(editing(&h));
    h.event(egui::Event::Text("1--11".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(entry(&h, 0).1.get("pages"), "1--11");

    // The abstract has room for paragraphs: Enter is a new line.
    click(&mut h, "+ Add field");
    click(&mut h, "Abstract");
    h.event(egui::Event::Text("One.".into()));
    h.run_steps(1);
    h.key_press(Key::Enter);
    h.run_steps(1);
    h.event(egui::Event::Text("Two.".into()));
    h.run_steps(2);
    assert!(editing(&h));
    let at = h.get_by_label("Details").rect().center();
    mouse_click(&mut h, at);
    assert!(!editing(&h));
    assert_eq!(entry(&h, 0).1.get("abstract"), "One.\nTwo.");

    // A journal article needs a journal: it's there to fill in.
    click(&mut h, "Conference paper");
    click(&mut h, "Journal article");
    assert_eq!(entry(&h, 0).1.entry_type, "article");
    assert_eq!(entry(&h, 0).1.get("booktitle"), "Advances in Neural Information Processing Systems", "nothing is lost");
    click(&mut h, "Add journal");
    assert!(h.query_all_by_role(Role::MultilineTextInput).count() > 0 && editing(&h));
}

#[test]
#[ignore = "needs a GPU; writes to target/ui-screenshots"]
fn inline_screenshots() {
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/ui-screenshots");
    std::fs::create_dir_all(&out).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (mut h, _) = open_paper(dir.path());
    let id = entry(&h, 0).0;
    let e = &mut ws(&mut h).library.get_mut(id).unwrap().entry;
    e.set("url", "https://arxiv.org/abs/1706.03762");
    h.run_steps(3);
    let save = |h: &mut H, name: &str| h.render().expect("render").save(out.join(format!("{name}.png"))).unwrap();
    save(&mut h, "2-library-details");
    click(&mut h, "2017");
    save(&mut h, "2-library-edit-year");
    click(&mut h, "Attention Is All You Need");
    save(&mut h, "2-library-edit-title");
    h.key_press(Key::Escape);
    h.run_steps(2);
    click(&mut h, "+ Add field");
    save(&mut h, "2-library-add-field");
}
