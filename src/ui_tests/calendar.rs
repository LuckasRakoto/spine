//! The calendar: the streak, the wheel, and events of a linked calendar.

use super::*;
use crate::calendar::worklog::{Day, WorkLog};
use crate::calendar::{Account, CalendarInfo, Kind, today};
use egui::vec2;
use jiff::ToSpan;

type H = Harness<'static, ThesisApp>;

fn worklog(h: &H) -> &WorkLog {
    &h.state().ws.as_ref().unwrap().worklog
}

/// Yesterday and the two days before, one of them with how much was done.
fn past_days(root: &Path) {
    let mut log = WorkLog::default();
    for i in 1..=3i64 {
        log.days.insert(today().checked_sub(i.days()).unwrap(), Day { effort: (i == 2).then_some(4) });
    }
    log.save(&root.join(".spine/worklog.json")).unwrap();
}

#[test]
fn working_keeps_the_streak_and_the_wheel_logs_how_much() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    past_days(&root);
    let mut h = harness(dir.path(), root.clone());
    h.run_steps(3);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Num6);
    h.run_steps(3);
    assert_eq!(h.state().ws.as_ref().unwrap().view, View::Calendar);
    h.get_by_label("3 days in a row");
    assert!(!worklog(&h).worked(today()), "opening the project isn't work");

    // Typing in the editor is.
    h.get_by_label("Write").click();
    h.run_steps(2);
    h.get_by_label("Editor: main.tex").click();
    h.run_steps(2);
    h.event(egui::Event::Text("x".into()));
    h.run_steps(2);
    assert!(worklog(&h).worked(today()));
    h.get_by_label("Calendar").click();
    h.run_steps(3);
    h.get_by_label("4 days in a row");
    h.get_by_label("How much did you work today?");

    // Click on the wheel: the top is the middle, the right end the most.
    let wheel = h.get_by_label("Work done: not set").rect();
    let c = egui::pos2(wheel.center().x, wheel.top() + 95.0);
    mouse_click(&mut h, c + vec2(58.0, 58.0));
    assert_eq!(worklog(&h).effort(today()), Some(10));
    h.get_by_label("I gave it everything!");
    mouse_click(&mut h, c + vec2(-58.0, 58.0));
    assert_eq!(worklog(&h).effort(today()), Some(1));
    h.key_press(egui::Key::ArrowRight);
    h.run_steps(2);
    assert_eq!(worklog(&h).effort(today()), Some(2));
    h.get_by_label("I showed up and did the minimum");

    // Saved with the project, not in the preferences.
    let path = root.join(".spine/worklog.json");
    assert!(step_until(&mut h, Duration::from_secs(5), |_| WorkLog::load(&path).is_ok_and(|l| l.effort(today()) == Some(2))));
    assert!(!std::fs::read_to_string(dir.path().join("config.json")).unwrap().contains("effort"));
    h.get_by_label("Clear").click();
    h.run_steps(2);
    assert!(worklog(&h).worked(today()) && worklog(&h).effort(today()).is_none());
}

#[test]
fn events_of_a_linked_calendar_show_on_their_day() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    // A calendar on a server that isn't there: its error shows, and the
    // page still works.
    let calendar = CalendarInfo { key: "http://127.0.0.1:9/cal/".into(), name: "Home".into(), color: [255, 41, 104], writable: true, shown: true };
    let account = Account { id: 1, kind: Kind::Apple, user: "me@example.org".into(), secret: "pw".into(), server: "http://127.0.0.1:9/".into(), calendars: vec![calendar] };
    let mut config = crate::config::AppConfig { tour_seen: true, ..Default::default() };
    config.calendar.accounts.push(account);
    let mut h = harness_with(dir.path(), root, config);
    h.run_steps(3);
    h.get_by_label("Calendar").click();
    assert!(step_until(&mut h, Duration::from_secs(20), |_| true));
    let start = Instant::now();
    while h.query_by_label_contains("Couldn't reach").is_none() {
        assert!(start.elapsed() < Duration::from_secs(20), "the error shows");
        std::thread::sleep(Duration::from_millis(50));
        h.step();
    }
    h.get_by_label("Add an event").click();
    h.run_steps(2);
    h.get_by_label("Save event").click();
    h.run_steps(2);
    h.get_by_label("Give the event a title.");
    {
        let f = h.state_mut().ws.as_mut().unwrap().cal_ui.form.as_mut().unwrap();
        f.title = "Defence".into();
        f.from.1 = "14:00".into();
        f.to.1 = "9:00".into();
        assert!(f.details().unwrap_err().contains("ends before"));
        f.to.1 = "15:30".into();
        assert!(f.details().is_ok());
        f.from.0 = "tomorrow".into();
        assert!(f.details().unwrap_err().contains("isn't a date"));
    }
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    assert!(h.state().ws.as_ref().unwrap().cal_ui.form.is_none());

    // Unlinking forgets the account.
    h.get_by_label("Calendars").click();
    h.run_steps(2);
    h.get_by_label("Unlink").click();
    h.run_steps(2);
    assert!(h.state().config.calendar.accounts.is_empty());
    for (button, title) in [("Link Apple Calendar…", "Link Apple Calendar"), ("Link Google Calendar…", "Link Google Calendar"), ("Add a calendar by its address…", "Add a calendar by its address")] {
        if h.query_by_label(button).is_none() {
            h.get_by_label("Calendars").click();
            h.run_steps(2);
        }
        h.get_by_label(button).click();
        h.run_steps(3);
        assert!(h.query_all_by_label(title).next().is_some());
        assert!(h.state().ws.as_ref().unwrap().cal_ui.link.is_some(), "{title}");
        h.get_by_label("Cancel").click();
        h.run_steps(3);
    }
}

/// A calendar behind an iCal address on this computer, with events around
/// today.
fn ical_server() -> String {
    use std::io::{Read, Write};
    let day = |n: i64| today().checked_add(n.days()).unwrap().strftime("%Y%m%d").to_string();
    let event = |i: usize, title: &str, start: String, end: String| format!("BEGIN:VEVENT\r\nUID:{i}\r\nSUMMARY:{title}\r\nDTSTART{start}\r\nDTEND{end}\r\nEND:VEVENT\r\n");
    let timed = |n: i64, h: u8, title: &str, i| event(i, title, format!(":{}T{h:02}0000", day(n)), format!(":{}T{:02}3000", day(n), h + 1));
    let events = [
        timed(0, 9, "Supervision meeting", 1),
        timed(0, 14, "Write the methods section", 2),
        timed(0, 17, "Climbing with Sam", 3),
        timed(-6, 11, "Reading group", 4),
        timed(3, 13, "Dentist", 5),
        event(6, "Conference in Lyon", format!(";VALUE=DATE:{}", day(5)), format!(";VALUE=DATE:{}", day(8))),
    ];
    let body = format!("BEGIN:VCALENDAR\r\n{}END:VCALENDAR\r\n", events.concat());
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/a.ics", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let _ = s.read(&mut [0; 4096]);
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    address
}

#[test]
#[ignore = "needs a GPU; writes target/ui-screenshots/calendar-*.png"]
fn calendar_screenshots() {
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/ui-screenshots");
    std::fs::create_dir_all(&out).unwrap();
    let address = ical_server();
    for (name, theme) in [("dark", crate::theme::ThemeChoice::Dark), ("light", crate::theme::ThemeChoice::Light)] {
        let dir = tempfile::tempdir().unwrap();
        let root = demo_workspace(dir.path());
        let mut log = WorkLog::default();
        for (i, effort) in [8, 0, 5, 10, 3, 7, 1, 0, 0, 6, 4, 9, 2].into_iter().enumerate().filter(|(i, _)| *i != 7) {
            log.days.insert(today().checked_sub((i as i64).days()).unwrap(), Day { effort: (effort > 0).then_some(effort) });
        }
        log.save(&root.join(".spine/worklog.json")).unwrap();
        let calendar = CalendarInfo { key: address.clone(), name: "Personal".into(), color: [90, 150, 240], writable: true, shown: true };
        let mut config = crate::config::AppConfig { theme, tour_seen: true, ..Default::default() };
        config.calendar.accounts.push(Account { id: 1, kind: Kind::Link, user: "Personal".into(), secret: String::new(), server: String::new(), calendars: vec![calendar] });
        let mut h = harness_with(dir.path(), root, config);
        h.run_steps(3);
        h.get_by_label("Calendar").click();
        step_until(&mut h, Duration::from_secs(1), |_| false);
        h.render().unwrap().save(out.join(format!("calendar-{name}.png"))).unwrap();
        h.get_by_label("Add an event").click();
        h.run_steps(3);
        h.render().unwrap().save(out.join(format!("calendar-event-{name}.png"))).unwrap();
        h.get_by_label("Cancel").click();
        h.run_steps(2);
        for (kind, label) in [("google", "Link Google Calendar…"), ("apple", "Link Apple Calendar…")] {
            if h.query_by_label(label).is_none() {
                h.get_by_label("Calendars").click();
                h.run_steps(3);
            }
            h.get_by_label(label).click();
            h.run_steps(4);
            h.render().unwrap().save(out.join(format!("calendar-{kind}-{name}.png"))).unwrap();
            h.get_by_label("Cancel").click();
            h.run_steps(3);
        }
    }
}
