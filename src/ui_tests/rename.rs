//! Renaming a label or a citation key changes it everywhere it's used.

use super::*;
use egui::Key;

type H = Harness<'static, ThesisApp>;

fn ws(h: &mut H) -> &mut crate::app::WsState {
    h.state_mut().ws.as_mut().unwrap()
}

/// The demo project, with a second chapter that points to the first one.
fn open(dir: &Path) -> (H, PathBuf) {
    let root = demo_workspace(dir);
    std::fs::write(
        root.join("chapters/background.tex"),
        "\\chapter{Background}\r\n\\label{ch:back}\r\nAfter \\cref{ch:intro,ch:back}, see\r\n\\citep[p.~2]{lecun2015deep,\r\n  vaswani2017attention}.\r\n% \\ref{ch:intro}\r\n",
    )
    .unwrap();
    let mut h = harness(dir, root.clone());
    h.run_steps(3);
    assert!(step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().is_some_and(|w| w.scan.citations.contains_key("missing2022"))));
    // As the app writes it: the temporary folder can have another name (a
    // short one on Windows, a link on macOS).
    let root = ws(&mut h).ws.root.clone();
    (h, root)
}

/// Open a file with the cursor in the first `name`.
fn cursor_on(h: &mut H, root: &Path, file: &str, name: &str) {
    ws(h).open_file(&root.join(file), None);
    let doc = ws(h).editor.active_doc_mut().unwrap();
    let at = doc.text.find(name).unwrap() + 2;
    doc.select(at..at);
    h.run_steps(3);
}

fn rename_to(h: &mut H, name: &str) {
    h.key_press(Key::F2);
    h.run_steps(3);
    assert!(ws(h).rename.is_some(), "the dialog is open");
    // The old name is selected: typing replaces it.
    h.event(egui::Event::Text(name.into()));
    h.run_steps(2);
}

/// A real right-click in `\\label{ch:intro}`, on the second line.
fn right_click_line_2(h: &mut H) {
    let pos = h.get_by_label("Editor: chapters/introduction.tex").rect().min + egui::vec2(130.0, 28.0);
    h.hover_at(pos);
    h.run_steps(2);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Secondary, pressed, modifiers: egui::Modifiers::NONE });
        h.step();
    }
    h.run_steps(4);
}

fn read(root: &Path, file: &str) -> String {
    std::fs::read_to_string(root.join(file)).unwrap()
}

#[test]
fn a_label_is_renamed_in_open_and_closed_files() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, root) = open(dir.path());
    cursor_on(&mut h, &root, "chapters/introduction.tex", "ch:intro");
    let before = read(&root, "chapters/introduction.tex");

    rename_to(&mut h, "ch:back");
    h.get_by_label_contains("There is already a label");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(ws(&mut h).rename.is_some(), "not to a name that's taken");
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(ws(&mut h).rename.is_none());
    assert_eq!(read(&root, "chapters/introduction.tex"), before);

    rename_to(&mut h, "ch:start");
    h.get_by_label("Changes 3 places in 2 files:");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(ws(&mut h).rename.is_none());
    assert_eq!(read(&root, "chapters/introduction.tex"), before.replace("ch:intro", "ch:start"), "a tab without other edits is saved");
    let back = read(&root, "chapters/background.tex");
    assert!(back.contains("\\cref{ch:start,ch:back}, see\r\n") && back.contains("% \\ref{ch:start}\r\n"), "{back}");
    assert!(ws(&mut h).scan.labels.iter().any(|(l, ..)| l == "ch:start"), "scanned again");
    h.get_by_label_contains("in 3 places in 2 files");
    // The cursor is after the new name, and ⌘Z works in the open file.
    let doc = ws(&mut h).editor.active_doc().unwrap();
    assert!(doc.text[..doc.cursor].ends_with("ch:start"), "{}", doc.cursor);
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z);
    h.run_steps(2);
    assert_eq!(editor_text(&h), before);
}

#[test]
fn a_citation_key_is_renamed_in_the_library_too() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, root) = open(dir.path());
    let other = ws(&mut h).library.papers[1].id;
    ws(&mut h).library.get_mut(other).unwrap().entry.set("crossref", "vaswani2017attention");
    // Unsaved edits stay unsaved, with the new key in them.
    cursor_on(&mut h, &root, "chapters/introduction.tex", "vaswani2017attention");
    ws(&mut h).editor.active_doc_mut().unwrap().text.push_str("% more\n");
    ws(&mut h).editor.active_doc_mut().unwrap().dirty = true;

    rename_to(&mut h, "lecun2015deep");
    h.get_by_label_contains("Another reference already uses the key");
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.event(egui::Event::Text("vaswani17".into()));
    h.run_steps(2);
    h.get_by_label_contains("Changes the paper in the library, and 2 places in 2 files");
    h.get_by_label("Rename").click();
    h.run_steps(3);
    assert!(h.query_by_label_contains("Esc dismiss").is_none(), "no suggestions over the new name");
    let lib = &ws(&mut h).library;
    assert_eq!(lib.papers[0].entry.key, "vaswani17");
    assert_eq!(lib.papers[1].entry.get("crossref"), "vaswani17");
    let text = editor_text(&h);
    assert!(text.contains("\\citep{vaswani17}") && text.ends_with("% more\n"));
    assert!(ws(&mut h).editor.active_doc().unwrap().dirty);
    assert!(read(&root, "chapters/background.tex").contains("{lecun2015deep,\r\n  vaswani17}"));
    assert!(step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().unwrap().library_dirty.is_none()));
    let bib = read(&root, "references.bib");
    assert!(bib.contains("{vaswani17,") && !bib.contains("vaswani2017attention"), "{bib}");

    // The cursor stays on the name it was on, past others that got longer.
    cursor_on(&mut h, &root, "chapters/background.tex", "ch:intro}\n");
    rename_to(&mut h, "ch:a-much-longer-name");
    h.key_press(Key::Enter);
    h.run_steps(3);
    let doc = ws(&mut h).editor.active_doc().unwrap();
    assert!(doc.text[..doc.cursor].ends_with("% \\ref{ch:a-much-longer-name"), "{:?}", &doc.text[..doc.cursor]);

    // A cited key that doesn't exist can become one that does.
    cursor_on(&mut h, &root, "chapters/introduction.tex", "missing2022");
    rename_to(&mut h, "lecun2015deep");
    h.get_by_label_contains("isn't defined anywhere");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(editor_text(&h).contains("see also \\cite{lecun2015deep}"));
}

#[test]
fn a_new_key_in_the_library_changes_the_citations() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, root) = open(dir.path());
    ws(&mut h).view = View::Library;
    let id = ws(&mut h).library.papers[0].id;
    ws(&mut h).lib_ui.selected = Some(id);
    h.run_steps(3);
    // In place…
    let at = h.get_all_by_label("vaswani2017attention").map(|n| n.rect()).max_by(|a, b| a.left().total_cmp(&b.left())).unwrap().center();
    mouse_click(&mut h, at);
    h.get_by_label_contains("a new key changes those");
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.event(egui::Event::Text("attention".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(read(&root, "chapters/introduction.tex").contains("\\citep{attention}"));
    assert!(read(&root, "chapters/background.tex").contains("  attention}"));
    // …and in the form.
    let mut form = crate::bibform::BibForm::edit(ws(&mut h).library.get(id).unwrap());
    form.entry.key = "again".into();
    ws(&mut h).form = Some(form);
    h.run_steps(10); // the form's sections have opened
    h.get_by_label("💾 Save").click();
    h.run_steps(3);
    assert_eq!(ws(&mut h).library.get(id).unwrap().entry.key, "again");
    assert!(read(&root, "chapters/introduction.tex").contains("\\citep{again}"));
    assert!(ws(&mut h).scan.citations.contains_key("again"));
}

#[test]
fn elsewhere_it_says_what_to_do() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, root) = open(dir.path());
    std::fs::write(root.join("latin.tex"), b"\\ref{ch:intro} caf\xe9").unwrap();
    cursor_on(&mut h, &root, "chapters/introduction.tex", "changed NLP");
    h.key_press(Key::F2);
    h.run_steps(2);
    assert!(ws(&mut h).rename.is_none());
    h.get_by_label_contains("Put the cursor on a label");

    // From the menu, and a file that isn't UTF-8 is said to be left out.
    cursor_on(&mut h, &root, "chapters/introduction.tex", "changed NLP");
    right_click_line_2(&mut h);
    h.get_by_label_contains("Rename label or citation key").click();
    h.run_steps(3);
    ws(&mut h).rename.as_mut().unwrap().new = "x y".into();
    h.run_steps(2);
    h.get_by_label("Rename").click();
    h.run_steps(2);
    h.get_by_label_contains("latin.tex isn't UTF-8 text");
}

#[test]
#[ignore = "needs a GPU; writes to target/ui-screenshots"]
fn rename_screenshots() {
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/ui-screenshots");
    std::fs::create_dir_all(&out).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (mut h, root) = open(dir.path());
    cursor_on(&mut h, &root, "chapters/introduction.tex", "vaswani2017attention");
    let save = |h: &mut H, name: &str| h.render().expect("render").save(out.join(format!("{name}.png"))).unwrap();
    right_click_line_2(&mut h);
    save(&mut h, "1-write-rename-menu");
    h.key_press(Key::Escape);
    h.run_steps(3);
    cursor_on(&mut h, &root, "chapters/introduction.tex", "vaswani2017attention");
    rename_to(&mut h, "vaswani2017");
    save(&mut h, "1-write-rename");
    h.key_press(Key::Enter);
    h.run_steps(4);
    save(&mut h, "1-write-renamed");
}
