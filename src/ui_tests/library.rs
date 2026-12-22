//! The paper library: missing keys, PDFs kept outside the .bib, and swiping a
//! paper away, which moves its PDF to the Trash.

use super::*;

/// "Add all" adds every cited key that is missing, with its entry from the
/// project's own .bib files.
#[test]
fn add_all_missing_keys_from_project_bib() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    std::fs::write(root.join("old-refs.bib"), "@article{missing2022, title={Found in a hand-written file}, author={Doe, Jane}, year={2022}}").unwrap();
    let mut h = harness(dir.path(), root.clone());
    h.run_steps(3);
    assert!(step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().is_some_and(|w| w.scan.citations.contains_key("missing2022"))));
    h.get_by_label("Library").click();
    h.run_steps(2);
    h.get_by_label_contains("not in the library").click();
    h.run_steps(10);
    h.get_by_label("➕ Add all (1)").click();
    h.run_steps(2);
    let w = h.state().ws.as_ref().unwrap();
    let p = w.library.papers.iter().find(|p| p.entry.key == "missing2022").expect("added");
    assert_eq!(p.entry.get("title"), "Found in a hand-written file");
    assert_eq!(p.entry.entry_type, "article");
    assert_eq!(w.library.papers.len(), 3);

    // Every paper is cited now; one more that isn't gets marked unused.
    assert!(h.query_by_label("unused").is_none());
    h.state_mut().ws.as_mut().unwrap().library.add(BibEntry { entry_type: "misc".into(), key: "neverCited".into(), ..Default::default() });
    h.run_steps(2);
    assert_eq!(h.query_all_by_label("unused").count(), 1);
}

/// PDFs dropped onto the window are kept for reading, out of the .bib, until
/// added there (with the form) or cited; an uncited reference can go back.
#[test]
fn pdfs_can_be_kept_for_reading_outside_the_bib() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let pdfs = [downloads.join("deep_reading-notes.pdf"), downloads.join("Graph Survey.pdf")];
    for p in &pdfs {
        std::fs::write(p, b"%PDF-1.4\n%%EOF\n").unwrap();
    }
    let mut h = harness_with(dir.path(), root.clone(), crate::config::AppConfig { tour_seen: true, ..Default::default() });
    h.run_steps(3);
    let before = h.state().ws.as_ref().unwrap().library.papers.len();
    for p in &pdfs {
        h.input_mut().dropped_files.push(std::sync::Arc::new(Dropped(p.clone())));
    }
    h.run_steps(3);
    let bib = || std::fs::read_to_string(root.join("references.bib")).unwrap_or_default();
    let paper = |h: &Harness<'static, ThesisApp>, key: &str| h.state().ws.as_ref().unwrap().library.papers.iter().find(|p| p.entry.key == key).cloned().unwrap();
    {
        let w = h.state_mut().ws.as_mut().unwrap();
        assert_eq!(w.view, View::Library);
        assert_eq!(w.library.papers.len(), before + 2);
        w.save_library_now();
    }
    for key in ["deep", "graph"] {
        let p = paper(&h, key);
        assert!(p.floating, "{key} is only for reading");
        assert!(root.join(p.pdf.as_deref().unwrap()).is_file(), "{key}: the PDF is copied into the thesis");
        assert!(!bib().contains(&format!("{{{key},")), "{key} isn't in the .bib");
    }
    assert!(bib().contains("vaswani2017attention"), "the references still are");

    // The filter shows just them.
    h.state_mut().ws.as_mut().unwrap().lib_ui.cite_filter = crate::library_view::CiteFilter::NotInBib;
    h.run_steps(2);
    h.get_by_label(&format!("2 of {} papers", before + 2));
    h.get_all_by_label("not in .bib").next().expect("marked in the list");

    // Add one to the .bib with the form.
    let deep = paper(&h, "deep").id;
    h.state_mut().ws.as_mut().unwrap().lib_ui.selected = Some(deep);
    h.run_steps(2);
    // (The toast mentions the button too.)
    h.get_all_by_label_contains("Add to .bib").find(|n| n.accesskit_node().role() == egui::accesskit::Role::Button).expect("the button").click();
    h.run_steps(2);
    h.get_by_label("Add to the .bib");
    // Give the form time to open fully before clicking in it.
    h.run_steps(40);
    h.get_by_label("💾 Save").click();
    h.run_steps(2);
    let w = h.state_mut().ws.as_mut().unwrap();
    assert!(w.form.is_none(), "saved");
    assert!(!w.library.get(deep).unwrap().floating);
    w.save_library_now();
    assert!(bib().contains("{deep,"), "{}", bib());

    // The other one is cited in the thesis: it goes in the .bib by itself.
    let intro = root.join("chapters/introduction.tex");
    let text = std::fs::read_to_string(&intro).unwrap();
    std::fs::write(&intro, format!("{text}Graphs \\cite{{graph}}.\n")).unwrap();
    h.state_mut().ws.as_mut().unwrap().request_scan();
    let cited = step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().is_some_and(|w| w.library.papers.iter().any(|p| p.entry.key == "graph" && !p.floating)));
    assert!(cited, "a cited paper joins the .bib");
    h.state_mut().ws.as_mut().unwrap().save_library_now();
    assert!(bib().contains("{graph,"));

    // An uncited reference can go back to being only for reading.
    h.state_mut().ws.as_mut().unwrap().lib_ui.cite_filter = crate::library_view::CiteFilter::All;
    h.run_steps(2);
    h.get_by_label("Out of .bib").click();
    h.run_steps(2);
    let w = h.state_mut().ws.as_mut().unwrap();
    assert!(w.library.get(deep).unwrap().floating);
    w.save_library_now();
    assert!(!bib().contains("{deep,"));
}

/// Library: two fingers left on a paper show its Delete button, which asks
/// before deleting; Esc hides the button again.
#[test]
fn swiping_a_paper_left_offers_to_delete_it() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root);
    h.run_steps(3);
    // The scan adds the missing-key banner above the list: wait for it, or the
    // rows can move down between finding one and the mouse reaching it.
    assert!(step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().is_some_and(|w| w.scan.citations.contains_key("missing2022"))));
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
    // Against ws.root, not root: the workspace may resolve symlinks (macOS temp dirs).
    let rel = pdf.strip_prefix(&ws.root).unwrap().to_string_lossy().replace('\\', "/");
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
