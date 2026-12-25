//! End-to-end UI tests driving the real app headlessly with egui_kittest.
//!
//! `ui_smoke_test` runs everywhere (no GPU). `ui_screenshots` renders PNGs
//! into `target/ui-screenshots/` and needs a GPU, so it is ignored by default:
//! `cargo test ui_screenshots -- --ignored`.

use crate::app::{ThesisApp, View};
use crate::bibtex::BibEntry;
use crate::library::{AnnotationKind, Library};
use crate::workspace::Workspace;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

mod ask_ai;
mod boards;
mod calendar;
mod editing;
mod figures;
mod formatting;
mod glyphs;
mod inside_papers;
mod library;
mod library_inline;
mod library_undo;
mod panels;
mod pdf_comments;
mod pdf_drag;
mod pdf_links;
mod pdf_todo;
mod project;
mod quote;
mod reader;
mod rename;
mod search;
mod sample_pdf;
mod screenshots;
mod settings;
mod sidebar;
mod source_control;
mod spelling;
mod vim;

/// A thesis created from the template plus a small library, with a short
/// paper PDF (compiled when pdflatex is available).
fn demo_workspace(dir: &Path) -> PathBuf {
    let root = dir.join("thesis");
    let ws = Workspace::create(&root, "Learning Things Offline", "A. Student", crate::workspace::Template::Thesis).unwrap();
    std::fs::write(
        root.join("chapters/introduction.tex"),
        "\\chapter{Introduction}\n\\label{ch:intro}\nTransformers \\citep{vaswani2017attention} changed NLP.\n% TODO: motivate the problem\nDeep learning \\citep{lecun2015deep} is the context, see also \\cite{missing2022}.\n\\section{Contributions}\n\\begin{equation}\n  \\mathcal{L} = \\sum_i \\ell(f(x_i), y_i)\n\\end{equation}\n",
    )
    .unwrap();
    let mut lib = Library::default();
    let mut e = BibEntry { entry_type: "inproceedings".into(), key: "vaswani2017attention".into(), ..Default::default() };
    e.set("author", "Vaswani, Ashish and Shazeer, Noam and Parmar, Niki");
    e.set("title", "Attention Is All You Need");
    e.set("booktitle", "Advances in Neural Information Processing Systems");
    e.set("year", "2017");
    let id = lib.add(e);
    let mut e = BibEntry { entry_type: "article".into(), key: "lecun2015deep".into(), ..Default::default() };
    e.set("author", "LeCun, Yann and Bengio, Yoshua and Hinton, Geoffrey");
    e.set("title", "Deep learning");
    e.set("journal", "Nature");
    e.set("year", "2015");
    lib.add(e);

    // The paper's PDF: compiled when pdflatex is there, else a small one
    // made by hand, so the viewer and the reader run everywhere.
    let tmp = dir.join("paper");
    std::fs::create_dir_all(&tmp).unwrap();
    let tc = crate::compiler::Toolchain::discover(None);
    let compiled = tc.find("pdflatex").is_some_and(|pdflatex| {
        std::fs::write(
            tmp.join("p.tex"),
            "\\documentclass[twocolumn]{article}\\usepackage{lipsum}\\title{Attention Is All You Need}\\author{A. Vaswani}\\begin{document}\\maketitle\\section{Introduction}\\lipsum[1-6]\\section{Model}\\lipsum[7-14]\\end{document}",
        )
        .unwrap();
        std::process::Command::new(pdflatex).args(["-interaction=nonstopmode", "p.tex"]).current_dir(&tmp).output().map(|o| o.status.success()).unwrap_or(false)
    });
    if !compiled {
        std::fs::write(tmp.join("p.pdf"), sample_pdf::sample_pdf()).unwrap();
    }
    let rel = crate::library::import_pdf(&root, &ws.papers_dir(), "vaswani2017attention", &tmp.join("p.pdf")).unwrap();
    let p = lib.get_mut(id).unwrap();
    p.pdf = Some(rel);
    p.notes = "Introduces the Transformer: attention only, no recurrence.".into();
    p.ideas = "Baseline architecture for chapter 3.".into();
    p.tags = vec!["nlp".into(), "transformers".into()];
    p.add_annotation(0, [255, 221, 0], AnnotationKind::Highlight { rect: [60.0, 175.0, 300.0, 215.0], lines: vec![] }, "Key claim".into());
    p.add_annotation(0, [255, 105, 180], AnnotationKind::Sticky { pos: [520.0, 140.0] }, "Compare with RNN baselines".into());
    p.add_annotation(
        0,
        [80, 160, 255],
        AnnotationKind::Ink { points: vec![[320.0, 300.0], [360.0, 310.0], [400.0, 300.0], [440.0, 312.0]], width: 1.5 },
        String::new(),
    );
    lib.save(&ws.library_path()).unwrap();
    root
}

fn harness(dir: &Path, root: PathBuf) -> Harness<'static, ThesisApp> {
    harness_with_theme(dir, root, crate::theme::ThemeChoice::Dark)
}

fn harness_with_theme(dir: &Path, root: PathBuf, theme: crate::theme::ThemeChoice) -> Harness<'static, ThesisApp> {
    harness_with(dir, root, crate::config::AppConfig { theme, tour_seen: true, ..Default::default() })
}

fn harness_with(dir: &Path, root: PathBuf, config: crate::config::AppConfig) -> Harness<'static, ThesisApp> {
    harness_with_step(dir, root, config, 0.25)
}

/// `step_dt` is the simulated time of one frame (kittest's default is 0.25 s;
/// double-clicks need less, as kittest runs a frame for each event).
fn harness_with_step(dir: &Path, root: PathBuf, config: crate::config::AppConfig, step_dt: f32) -> Harness<'static, ThesisApp> {
    let cfg = dir.join("config.json");
    config.save(&cfg).unwrap();
    Harness::builder()
        .with_size(egui::vec2(1500.0, 950.0))
        .with_step_dt(step_dt)
        .build_eframe(move |cc| ThesisApp::with_config(cc, cfg, Some(root)))
}

/// Step the UI until `done` or a timeout (background threads need real time).
fn step_until(h: &mut Harness<'static, ThesisApp>, timeout: Duration, done: impl Fn(&ThesisApp) -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        h.step();
        if done(h.state()) {
            h.step();
            return true;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    false
}

fn compile_and_wait(h: &mut Harness<'static, ThesisApp>) -> bool {
    h.get_by_label("Compile").click();
    h.step();
    step_until(h, Duration::from_secs(120), |a| a.ws.as_ref().is_some_and(|w| w.job.is_none() && w.last_outcome.is_some()))
}

#[test]
fn ui_smoke_test() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root.clone());
    h.run_steps(3);
    {
        let ws = h.state().ws.as_ref().expect("workspace opened");
        assert_eq!(ws.view, View::Write);
        assert!(ws.editor.active_doc().is_some_and(|d| d.rel == "main.tex"), "main file opened");
    }
    // The .bib was generated from the library on open.
    let bib = std::fs::read_to_string(root.join("references.bib")).unwrap();
    assert!(bib.contains("vaswani2017attention") && bib.contains("lecun2015deep"));

    // Scanning picks up citations, the missing key and the TODO.
    assert!(step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().is_some_and(|w| w.scan.citations.contains_key("missing2022"))));
    assert!(h.state().ws.as_ref().unwrap().scan.todos.iter().any(|t| t.text.contains("motivate")));

    let has_tex = crate::compiler::resolve(&Default::default(), &crate::compiler::Toolchain::discover(None)).is_ok();
    if has_tex {
        assert!(compile_and_wait(&mut h), "compile finished");
        let ws = h.state().ws.as_ref().unwrap();
        let o = ws.last_outcome.as_ref().unwrap();
        assert!(o.pdf.is_some(), "{}", o.summary);
        assert!(ws.synctex.is_some(), "synctex loaded");
        assert!(o.diagnostics.iter().any(|d| d.message.contains("missing2022")), "undefined citation reported");
    }

    // Library: list, overview, missing-key banner, add-paper form.
    h.get_by_label("Library").click();
    h.run_steps(2);
    assert_eq!(h.state().ws.as_ref().unwrap().view, View::Library);
    h.get_by_label_contains("not in the library").click();
    h.run_steps(2);
    h.get_by_label("➕ add").click();
    h.run_steps(2);
    assert!(h.state().ws.as_ref().unwrap().form.as_ref().is_some_and(|f| f.entry.key == "missing2022"));
    // Let the collapsing sections finish animating before clicking.
    h.run_steps(10);
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    assert!(h.state().ws.as_ref().unwrap().form.is_none());

    // Select the first paper and open its PDF in the reader.
    let id = h.state().ws.as_ref().unwrap().library.papers[0].id;
    h.state_mut().ws.as_mut().unwrap().lib_ui.selected = Some(id);
    h.run_steps(2);
    h.get_by_label_contains("Summary & notes");
    if h.state().ws.as_ref().unwrap().library.get(id).unwrap().pdf.is_some() {
        h.get_by_label_contains("Read PDF").click();
        let opened = step_until(&mut h, Duration::from_secs(20), |a| a.ws.as_ref().unwrap().library.get(id).unwrap().open_count > 0);
        assert!(opened, "opening the reader records an open");
        let p = h.state().ws.as_ref().unwrap().library.get(id).unwrap();
        assert!(p.page_count.unwrap_or(0) >= 1);
        assert!(p.last_opened.is_some());
    }

    // Settings view renders and shows the detected pipeline or an explanation.
    h.get_by_label("Settings").click();
    h.run_steps(2);
    h.get_by_label("Light theme").click();
    h.run_steps(2);
    assert_eq!(h.state().config.theme, crate::theme::ThemeChoice::Light);
    assert_eq!(h.ctx.theme(), egui::Theme::Light, "light visuals applied");
}

fn editor_text(h: &Harness<'static, ThesisApp>) -> String {
    h.state().ws.as_ref().unwrap().editor.active_doc().unwrap().text.clone()
}

/// Press and release the mouse at `pos`, as a real click does (an
/// accessibility click, `node.click()`, skips hit testing).
fn mouse_click(h: &mut Harness<'static, ThesisApp>, pos: egui::Pos2) {
    h.hover_at(pos);
    h.run_steps(2);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        h.step();
    }
    h.run_steps(2);
}

/// Two clicks at `pos` in quick succession. kittest runs a frame for each
/// event, so the harness needs a short step (see [`harness_with_step`]) for
/// the four events to fit in egui's 0.3 s double-click window.
fn mouse_double_click(h: &mut Harness<'static, ThesisApp>, pos: egui::Pos2) {
    h.hover_at(pos);
    h.run_steps(2);
    for pressed in [true, false, true, false] {
        h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
    }
    h.step();
    h.run_steps(2);
}

/// Stands in for the AI in tests: checks the selection was sent and
/// answers with a correction in a code block.
fn fake_ask(_access: &crate::ai::Access, body: &serde_json::Value, on_text: &mut dyn FnMut(&str) -> bool) -> Result<(String, String), String> {
    let last = body["messages"].as_array().and_then(|m| m.last()).and_then(|m| m["content"].as_str()).unwrap_or("");
    if !last.starts_with("Fix the grammar") || !last.contains("<<<\nTheir are two results.\n>>>") {
        return Err(format!("unexpected question: {last:?}"));
    }
    let answer = "Corrected:\n```latex\nThere are two results.\n```\nChanged \"Their\" to \"There\".";
    // Streamed in pieces, as providers send it.
    for piece in answer.split_inclusive(' ') {
        on_text(piece);
    }
    Ok((answer.into(), "test/model".into()))
}

/// Stands in for the AI: the two added passages, and only them, were sent.
fn fake_ask_added(_access: &crate::ai::Access, body: &serde_json::Value, _: &mut dyn FnMut(&str) -> bool) -> Result<(String, String), String> {
    let last = body["messages"].as_array().and_then(|m| m.last()).and_then(|m| m["content"].as_str()).unwrap_or("");
    let ok = last.contains("notes.tex, line 1:\n<<<\nFirst point.\n>>>") && last.contains("notes.tex, line 3:\n<<<\nThird point.\n>>>");
    if !ok || last.contains("Second point") || last.contains("(selected)") || last.contains("around the cursor") {
        return Err(format!("unexpected question: {last:?}"));
    }
    Ok(("They read well.".into(), "test/model".into()))
}

/// A file dropped onto the window in a test.
#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}
