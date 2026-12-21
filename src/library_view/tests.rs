use super::*;
use crate::bibtex::BibEntry;

mod swipe {
    use super::super::{RowSwipe, SWIPE_REVEAL, Wheel};
    use egui::{MouseWheelSource as Source, MouseWheelUnit as Unit, TouchPhase as Phase, pos2, vec2};

    /// Two papers, 1 and 2, one above the other.
    fn list() -> RowSwipe {
        RowSwipe {
            rows: vec![(1, egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 60.0))), (2, egui::Rect::from_min_size(pos2(0.0, 60.0), vec2(300.0, 60.0)))],
            ..Default::default()
        }
    }

    fn ev(phase: Phase, dx: f32, dy: f32, source: Source) -> Wheel {
        Wheel::new(vec2(dx, dy), Unit::Point, phase, source, 40.0)
    }

    /// Fingers on paper `row` move by `dx` in three steps, then lift.
    fn swipe(s: &mut RowSwipe, row: u64, dx: f32, t: f64) {
        let at = Some(pos2(150.0, row as f32 * 60.0 - 30.0));
        s.input(&[ev(Phase::Start, 0.0, 0.0, Source::Trackpad)], at, t);
        for i in 0..3 {
            s.input(&[ev(Phase::Move, dx / 3.0, 0.0, Source::Trackpad)], at, t + 0.01 * (i + 1) as f64);
            if dx.abs() > 18.0 {
                assert!(s.dragging(row).is_some() || i == 0, "follows the fingers");
            }
        }
        s.input(&[ev(Phase::End, 0.0, 0.0, Source::Trackpad)], at, t + 0.05);
    }

    #[test]
    fn a_swipe_left_shows_delete_and_right_hides_it() {
        let mut s = list();
        let at = Some(pos2(150.0, 30.0));
        s.input(&[ev(Phase::Start, 0.0, 0.0, Source::Trackpad)], at, 0.0);
        s.input(&[ev(Phase::Move, -50.0, 2.0, Source::Trackpad)], at, 0.01);
        assert_eq!(s.dragging(1), Some(-50.0));
        assert_eq!(s.dragging(2), None);
        assert!(s.holds_scroll(), "the list doesn't scroll meanwhile");
        s.input(&[ev(Phase::Move, -500.0, 0.0, Source::Trackpad)], at, 0.02);
        assert_eq!(s.dragging(1), Some(-SWIPE_REVEAL - 40.0), "only so far");
        s.input(&[ev(Phase::End, 0.0, 0.0, Source::Trackpad)], at, 0.03);
        assert_eq!(s.open, Some(1));
        assert_eq!(s.dragging(1), None);
        // Its momentum doesn't scroll the list, until it ends.
        s.input(&[ev(Phase::Start, -20.0, 0.0, Source::Momentum)], at, 0.04);
        assert!(s.holds_scroll());
        assert_eq!(s.open, Some(1), "momentum doesn't move the row");
        s.input(&[ev(Phase::End, 0.0, 0.0, Source::Momentum)], at, 0.2);
        assert!(!s.holds_scroll());

        swipe(&mut s, 1, 60.0, 1.0);
        assert_eq!(s.open, None, "swiped back");
    }

    #[test]
    fn a_short_swipe_settles_closed() {
        let mut s = list();
        swipe(&mut s, 1, -30.0, 0.0);
        assert_eq!(s.open, None, "less than 40% of the button");
        swipe(&mut s, 1, -40.0, 1.0);
        assert_eq!(s.open, Some(1));
        // A small swipe left on the open paper keeps it open.
        swipe(&mut s, 1, -10.0, 2.0);
        assert_eq!(s.open, Some(1));
    }

    #[test]
    fn scrolling_the_list_isnt_a_swipe_and_hides_delete() {
        let mut s = list();
        swipe(&mut s, 1, -90.0, 0.0);
        assert_eq!(s.open, Some(1));
        let at = Some(pos2(150.0, 90.0));
        s.input(&[ev(Phase::Start, 0.0, 0.0, Source::Trackpad)], at, 1.0);
        s.input(&[ev(Phase::Move, 3.0, -40.0, Source::Trackpad)], at, 1.01);
        assert_eq!(s.dragging(2), None);
        assert!(!s.holds_scroll(), "the list scrolls");
        assert_eq!(s.open, None);
        s.input(&[ev(Phase::End, 0.0, 0.0, Source::Trackpad)], at, 1.02);
        assert!(!s.holds_scroll(), "and its momentum too");
        // Swiping another paper hides the first one's button.
        swipe(&mut s, 1, -90.0, 2.0);
        swipe(&mut s, 2, -90.0, 3.0);
        assert_eq!(s.open, Some(2));
        // Not over a paper: nothing to swipe.
        let below = Some(pos2(150.0, 500.0));
        s.input(&[ev(Phase::Start, 0.0, 0.0, Source::Trackpad), ev(Phase::Move, -90.0, 0.0, Source::Trackpad)], below, 4.0);
        assert!(!s.holds_scroll());
    }

    #[test]
    fn wheels_dont_swipe_and_touchpads_without_phases_do() {
        let mut s = list();
        let at = Some(pos2(150.0, 30.0));
        for t in 0..3 {
            s.input(&[Wheel::new(vec2(-1.0, 0.0), Unit::Line, Phase::Move, Source::Wheel, 40.0)], at, t as f64 * 0.01);
        }
        assert_eq!(s.dragging(1), None);
        assert_eq!(s.open, None);
        // No phases (some touchpads): it ends when the events stop.
        for t in 0..3 {
            s.input(&[ev(Phase::Move, -30.0, 0.0, Source::Unknown)], at, 1.0 + t as f64 * 0.01);
        }
        assert_eq!(s.dragging(1), Some(-90.0));
        assert!(s.waiting());
        s.input(&[], at, 1.1);
        assert!(s.dragging(1).is_some(), "still under way");
        s.input(&[], at, 1.3);
        assert_eq!(s.open, Some(1));
        assert!(!s.holds_scroll(), "no momentum to hold back");
        // A sticky hold never outlives a slow release: it times out.
        swipe(&mut s, 2, -90.0, 2.0);
        assert!(s.holds_scroll());
        s.input(&[], at, 4.0);
        assert!(!s.holds_scroll());
    }

    /// Windows and X11: no source, no phases, and lines, not points.
    #[test]
    fn touchpads_in_lines_swipe_and_notched_wheels_dont() {
        let mut s = list();
        let at = Some(pos2(150.0, 30.0));
        let line = |dx: f32, dy: f32| Wheel::new(vec2(dx, dy), Unit::Line, Phase::Move, Source::Unknown, 40.0);
        // A mouse wheel, tilted or with Shift: whole lines.
        for t in 0..3 {
            s.input(&[line(-1.0, 0.0)], at, t as f64 * 0.01);
        }
        assert_eq!(s.dragging(1), None);
        assert!(!s.waiting());
        s.input(&[], at, 1.0);
        assert_eq!(s.open, None);
        // A touchpad: fractions of a line, and a whole one once under way.
        s.input(&[line(-0.25, 0.0)], at, 2.0);
        s.input(&[line(-1.0, 0.0)], at, 2.01);
        s.input(&[line(-0.75, 0.05)], at, 2.02);
        assert_eq!(s.dragging(1), Some(-80.0), "in points");
        assert!(s.holds_scroll());
        s.input(&[], at, 2.3);
        assert_eq!(s.open, Some(1));
    }
}

fn lib() -> Library {
    let mut lib = Library::default();
    for (key, title, year, author) in [
        ("b2019", "Beta paper", "2019", "Zed, A."),
        ("a2021", "Alpha paper", "2021", "Young, B."),
        ("c2020", "Gamma paper", "2020", "Adams, C."),
    ] {
        let mut e = BibEntry { key: key.into(), ..Default::default() };
        e.set("title", title);
        e.set("year", year);
        e.set("author", author);
        lib.add(e);
    }
    lib.papers[0].status = ReadStatus::Read;
    lib.papers[0].tags = vec!["ml".into()];
    lib.papers[1].last_opened = Some(100);
    lib.papers[2].last_opened = Some(200);
    lib
}

fn keys(lib: &Library, ids: &[u64]) -> Vec<String> {
    ids.iter().map(|id| lib.get(*id).unwrap().entry.key.clone()).collect()
}

#[test]
fn sorting() {
    let lib = lib();
    let mut ui = LibraryUi::default();
    let none = |_: &str| 0;
    ui.sort = SortBy::Title;
    assert_eq!(keys(&lib, &filter_papers(&lib, &ui, &none)), vec!["a2021", "b2019", "c2020"]);
    ui.sort = SortBy::Year;
    assert_eq!(keys(&lib, &filter_papers(&lib, &ui, &none)), vec!["a2021", "c2020", "b2019"]);
    ui.sort = SortBy::Author;
    assert_eq!(keys(&lib, &filter_papers(&lib, &ui, &none)), vec!["c2020", "a2021", "b2019"]);
    ui.sort = SortBy::RecentlyOpened;
    assert_eq!(keys(&lib, &filter_papers(&lib, &ui, &none)), vec!["c2020", "a2021", "b2019"]);
    ui.sort = SortBy::RecentlyAdded;
    // same timestamp: newest id first
    assert_eq!(keys(&lib, &filter_papers(&lib, &ui, &none))[0], "c2020");
}

#[test]
fn filtering() {
    let lib = lib();
    let mut ui = LibraryUi { status: Some(ReadStatus::Read), ..Default::default() };
    let none = |_: &str| 0;
    assert_eq!(keys(&lib, &filter_papers(&lib, &ui, &none)), vec!["b2019"]);
    ui.status = None;
    ui.tag = Some("ml".into());
    assert_eq!(keys(&lib, &filter_papers(&lib, &ui, &none)), vec!["b2019"]);
    ui.tag = None;
    ui.query = "gamma".into();
    assert_eq!(keys(&lib, &filter_papers(&lib, &ui, &none)), vec!["c2020"]);
    ui.query.clear();
    ui.cite_filter = CiteFilter::Cited;
    let cited = |k: &str| usize::from(k == "a2021");
    assert_eq!(keys(&lib, &filter_papers(&lib, &ui, &cited)), vec!["a2021"]);
    ui.cite_filter = CiteFilter::Uncited;
    assert_eq!(filter_papers(&lib, &ui, &cited).len(), 2);
}
