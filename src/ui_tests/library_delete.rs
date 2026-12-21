//! Library: deleting a paper asks first (unless told never to again) and
//! moves its PDF to the Trash.

use super::*;

/// Library: two fingers left on a paper show its Delete button, which asks
/// before deleting; Esc hides the button again.
#[test]
fn swiping_a_paper_left_offers_to_delete_it() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root);
    h.run_steps(3);
    h.get_by_label("Library").click();
    h.run_steps(3);
    let swipe = |h: &mut Harness<'static, ThesisApp>, title: &str, dx: f32| {
        let at = h.get_by_label_contains(title).rect().center();
        h.event(egui::Event::PointerMoved(at));
        h.step();
        let wheel = |phase, dx| egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(dx, 0.0),
            phase,
            source: egui::MouseWheelSource::Trackpad,
            modifiers: Default::default(),
        };
        h.event(wheel(egui::TouchPhase::Start, 0.0));
        h.step();
        for _ in 0..3 {
            h.event(wheel(egui::TouchPhase::Move, dx / 3.0));
            h.step();
        }
        h.event(wheel(egui::TouchPhase::End, 0.0));
        h.run_steps(3);
    };
    let has = |h: &Harness<'static, ThesisApp>, key: &str| h.state().ws.as_ref().unwrap().library.papers.iter().any(|p| p.entry.key == key);

    assert!(h.query_by_label("Delete paper").is_none());
    swipe(&mut h, "Deep learning", -90.0);
    assert_eq!(h.state().ws.as_ref().unwrap().lib_ui.swipe.open, h.state().ws.as_ref().unwrap().library.papers.iter().find(|p| p.entry.key == "lecun2015deep").map(|p| p.id));
    // Esc hides it.
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.query_by_label("Delete paper").is_none());

    swipe(&mut h, "Deep learning", -90.0);
    h.get_by_label("Delete paper").click();
    h.run_steps(3);
    h.get_by_label_contains("from the library?");
    assert!(has(&h, "lecun2015deep"), "not before it's confirmed");
    h.get_by_label("Delete").click();
    h.run_steps(3);
    assert!(!has(&h, "lecun2015deep"));
    assert!(has(&h, "vaswani2017attention"), "only that one");
    assert!(h.query_by_label("Delete paper").is_none());
}

/// The PDF of a deleted paper leaves the papers folder, and "Never show this
/// again" makes the next delete happen without asking.
#[test]
fn deleting_a_paper_trashes_its_pdf_and_can_stop_asking() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let ws = Workspace::open(&root).unwrap();
    let mut lib = Library::load(&ws.library_path()).unwrap();
    let pdf = ws.papers_dir().join("lecun2015deep.pdf");
    std::fs::create_dir_all(pdf.parent().unwrap()).unwrap();
    std::fs::write(&pdf, b"%PDF-1.4").unwrap();
    // Not relative_to: it canonicalizes, and macOS temp dirs sit behind a symlink.
    let rel = pdf.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
    let lecun = lib.papers.iter().find(|p| p.entry.key == "lecun2015deep").unwrap().id;
    lib.get_mut(lecun).unwrap().pdf = Some(rel);
    lib.save(&ws.library_path()).unwrap();

    let mut h = harness(dir.path(), root);
    h.run_steps(3);
    h.get_by_label("Library").click();
    h.run_steps(3);
    let has = |h: &Harness<'static, ThesisApp>, key: &str| h.state().ws.as_ref().unwrap().library.papers.iter().any(|p| p.entry.key == key);

    h.state_mut().ws.as_mut().unwrap().lib_ui.confirm_delete = Some(lecun);
    h.run_steps(3);
    h.get_by_label_contains("is moved to the");
    // Cancel keeps both, and the box isn't remembered.
    h.get_by_label("Never show this again").click();
    h.run_steps(2);
    h.get_by_label("Cancel").click();
    h.run_steps(3);
    assert!(has(&h, "lecun2015deep") && pdf.exists());
    assert!(h.state().config.confirm_paper_delete);

    h.state_mut().ws.as_mut().unwrap().lib_ui.confirm_delete = Some(lecun);
    h.run_steps(3);
    h.get_by_label("Never show this again").click();
    h.run_steps(2);
    h.get_by_label("Delete").click();
    h.run_steps(3);
    assert!(!has(&h, "lecun2015deep"));
    assert!(!pdf.exists(), "the PDF went to the Trash");
    assert!(!h.state().config.confirm_paper_delete, "never asks again");

    let vaswani = h.state().ws.as_ref().unwrap().library.papers.iter().find(|p| p.entry.key == "vaswani2017attention").unwrap().id;
    h.state_mut().ws.as_mut().unwrap().lib_ui.confirm_delete = Some(vaswani);
    h.run_steps(3);
    assert!(!has(&h, "vaswani2017attention"), "deleted without asking");
    assert!(h.query_by_label_contains("from the library?").is_none());
}
