//! Clicking the links of a PDF, in the thesis preview and the paper reader.

use super::*;
use crate::pdfview::{PdfViewer, linked_pdf};
use egui::{CursorIcon, Pos2, vec2};

type H = Harness<'static, ThesisApp>;
type Viewer = fn(&ThesisApp) -> &PdfViewer;

fn preview(a: &ThesisApp) -> &PdfViewer {
    &a.ws.as_ref().unwrap().preview
}

fn reader(a: &ThesisApp) -> &PdfViewer {
    &a.ws.as_ref().unwrap().reader
}

fn open(dir: &Path) -> H {
    let root = demo_workspace(dir);
    let config = crate::config::AppConfig { tour_seen: true, ..Default::default() };
    let mut h = harness_with_step(dir, root, config, 1.0 / 60.0);
    h.run_steps(3);
    h
}

fn preview_with_links(dir: &Path) -> H {
    let mut h = open(dir);
    let pdf = dir.join("linked.pdf");
    std::fs::write(&pdf, linked_pdf()).unwrap();
    h.state_mut().ws.as_mut().unwrap().preview.load(&pdf);
    assert!(step_until(&mut h, Duration::from_secs(10), |a| preview(a).page_count() == 3));
    h
}

fn cursor_at(h: &mut H, p: Pos2) -> CursorIcon {
    h.hover_at(p);
    h.run_steps(2);
    h.output().platform_output.cursor_icon
}

/// The middle of the "Cite" link: the first one going down the left of the
/// page from the Fit button, which is at the left of the toolbar.
fn find_cite(h: &mut H, viewer: Viewer) -> Pos2 {
    let zoom = viewer(h.state()).zoom;
    let page_left = {
        let minus = h.get_by_label("−").rect();
        minus.left() + 97.0 * zoom + 12.0
    };
    let top = h.get_by_label("↔ Fit").rect().bottom();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        for i in 0..60 {
            let p = Pos2::new(page_left, top + 4.0 * i as f32);
            if cursor_at(h, p) == CursorIcon::PointingHand {
                return p + vec2(0.0, 4.0);
            }
        }
    }
    panic!("no link under the pointer");
}

/// Clicking the citation goes to its source and highlights it, and the next
/// click takes the highlight away.
fn check_citation(h: &mut H, viewer: Viewer) {
    let cite = find_cite(h, viewer);
    mouse_click(h, cite);
    assert!(step_until(h, Duration::from_secs(10), |a| viewer(a).mark().is_some()), "the source is highlighted");
    let (page, rect) = viewer(h.state()).mark().unwrap();
    assert_eq!(page, 2);
    assert!((rect.min.x - 72.0).abs() < 1.0 && rect.min.y > 375.0 && rect.max.y > 405.0 && rect.max.y < 415.0, "both lines of the second source: {rect:?}");
    let v = viewer(h.state());
    // Two pages and the gaps above, then the place on the third.
    let in_view = (2.0 * 792.0 + rect.min.y) * v.zoom + 36.0 - v.scroll_offset().y;
    assert!(v.scroll_offset().y > 0.0 && (0.0..800.0).contains(&in_view), "scrolled to it: {in_view}");

    h.run_steps(40);
    let offset = viewer(h.state()).scroll_offset();
    mouse_click(h, cite + vec2(0.0, 40.0));
    assert!(viewer(h.state()).mark().is_none(), "another click clears it");
    assert_eq!(viewer(h.state()).scroll_offset(), offset);
}

#[test]
fn a_citation_jumps_to_its_source_in_the_thesis_preview() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = preview_with_links(dir.path());
    check_citation(&mut h, preview);
}

#[test]
fn a_citation_jumps_to_its_source_in_the_paper_reader() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = open(dir.path());
    let ws = h.state().ws.as_ref().unwrap();
    let (id, pdf) = (ws.library.papers[0].id, ws.ws.root.join(ws.library.papers[0].pdf.as_deref().unwrap()));
    std::fs::write(pdf, linked_pdf()).unwrap();
    // A highlight over the citation, whose link still works.
    let p = h.state_mut().ws.as_mut().unwrap().library.get_mut(id).unwrap();
    p.annotations.clear();
    p.add_annotation(0, [255, 221, 0], AnnotationKind::Highlight { rect: [60.0, 55.0, 300.0, 85.0], lines: vec![] }, String::new());
    h.get_by_label("Library").click();
    h.run_steps(3);
    h.state_mut().ws.as_mut().unwrap().lib_ui.selected = Some(id);
    h.run_steps(3);
    h.get_by_label_contains("Read PDF").click();
    assert!(step_until(&mut h, Duration::from_secs(10), |a| reader(a).page_count() == 3));
    h.run_steps(20);
    check_citation(&mut h, reader);
    assert!(reader(h.state()).open_editor().is_none());
}

/// The second click of a double-click lands on the page jumped to: it must
/// not send the editor to the source of whatever is there.
#[test]
fn a_double_click_on_a_link_only_follows_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = preview_with_links(dir.path());
    let cite = find_cite(&mut h, preview);
    mouse_double_click(&mut h, cite);
    assert!(step_until(&mut h, Duration::from_secs(10), |a| preview(a).mark().is_some()));
    assert!(preview(h.state()).scroll_offset().y > 700.0);
}

#[test]
fn a_web_link_opens_the_browser_and_stays_on_the_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = preview_with_links(dir.path());
    let zoom = preview(h.state()).zoom;
    let web = find_cite(&mut h, preview) + vec2(200.0 * zoom, 0.0);
    assert_eq!(cursor_at(&mut h, web), CursorIcon::PointingHand);
    h.event(egui::Event::PointerButton { pos: web, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
    h.step();
    h.event(egui::Event::PointerButton { pos: web, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
    h.step();
    let opened = h.output().platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::OpenUrl(u) if u.url == "https://example.org/a"));
    assert!(opened);
    assert_eq!(preview(h.state()).scroll_offset().y, 0.0);
}
