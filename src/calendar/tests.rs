use super::worklog::{Day, WorkLog, effort_text};
use super::*;
use jiff::civil::date;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

fn log(days: &[Date]) -> WorkLog {
    WorkLog { days: days.iter().map(|&d| (d, Day::default())).collect() }
}

#[test]
fn a_streak_waits_for_today_and_breaks_after_a_missed_day() {
    let l = log(&[date(2026, 2, 26), date(2026, 2, 27), date(2026, 2, 28), date(2026, 3, 1), date(2026, 3, 3)]);
    assert_eq!(l.streak(date(2026, 3, 1)), 4, "over the end of a month");
    assert_eq!(l.streak(date(2026, 3, 2)), 4, "not worked yet today: still standing");
    assert_eq!(l.streak(date(2026, 3, 3)), 1, "the 2nd was missed");
    assert_eq!(l.streak(date(2026, 3, 5)), 0);
    assert_eq!((l.best_streak(), l.days_in_month(date(2026, 3, 9))), (4, 2));
    assert_eq!((WorkLog::default().streak(date(2026, 1, 1)), WorkLog::default().best_streak()), (0, 0));
}

#[test]
fn the_work_log_is_saved_by_day_and_merges() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(".spine/worklog.json");
    assert_eq!(WorkLog::load(&path).unwrap(), WorkLog::default());
    let mut l = WorkLog::default();
    assert!(l.mark(date(2026, 5, 4)) && !l.mark(date(2026, 5, 4)));
    l.days.insert(date(2026, 5, 5), Day { effort: Some(7) });
    l.save(&path).unwrap();
    assert_eq!(WorkLog::load(&path).unwrap(), l);
    let text = std::fs::read_to_string(&path).unwrap();
    // The same project on another computer, with other days.
    let theirs = r#"{"days": {"2026-05-04": {"effort": 3}, "2026-05-06": {}}}"#;
    let merged: WorkLog = serde_json::from_str(&crate::json_merge::merge_text(None, &text, theirs).unwrap()).unwrap();
    assert_eq!((merged.streak(date(2026, 5, 6)), merged.effort(date(2026, 5, 4)), merged.effort(date(2026, 5, 5))), (3, Some(3), Some(7)));
    std::fs::write(&path, "{").unwrap();
    assert!(WorkLog::load(&path).is_err());
    assert_eq!(effort_text(2), "I showed up and did the minimum");
    assert_ne!(effort_text(1), effort_text(10));
}

fn starts(rule: &str, start: Date, last: Date) -> Vec<Date> {
    recur::starts(rule, start.at(9, 0, 0, 0), last, |_| true).into_iter().map(|d| d.date()).collect()
}

#[test]
fn repeating_rules() {
    let d = |m, day| date(2026, m, day);
    assert_eq!(starts("FREQ=DAILY;INTERVAL=2;COUNT=3", d(1, 30), d(12, 31)), [d(1, 30), d(2, 1), d(2, 3)]);
    // 2026-01-05 is a Monday.
    assert_eq!(starts("FREQ=WEEKLY;BYDAY=MO,WE", d(1, 5), d(1, 15)), [d(1, 5), d(1, 7), d(1, 12), d(1, 14)]);
    assert_eq!(starts("FREQ=WEEKLY;INTERVAL=2;BYDAY=SU;WKST=SU", d(1, 4), d(2, 5)), [d(1, 4), d(1, 18), d(2, 1)]);
    // The 31st only where there is one; the last day everywhere.
    assert_eq!(starts("FREQ=MONTHLY", d(1, 31), d(5, 31)), [d(1, 31), d(3, 31), d(5, 31)]);
    assert_eq!(starts("FREQ=MONTHLY;BYMONTHDAY=-1", d(1, 31), d(3, 31)), [d(1, 31), d(2, 28), d(3, 31)]);
    assert_eq!(starts("FREQ=MONTHLY;BYDAY=2TU", d(1, 13), d(3, 31)), [d(1, 13), d(2, 10), d(3, 10)]);
    // The last weekday of the month.
    assert_eq!(starts("FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1", d(1, 30), d(3, 31)), [d(1, 30), d(2, 27), d(3, 31)]);
    assert_eq!(starts("FREQ=YEARLY;BYMONTH=11;BYDAY=4TH", date(2024, 11, 28), d(12, 1)), [date(2024, 11, 28), date(2025, 11, 27), d(11, 26)]);
    assert_eq!(starts("FREQ=YEARLY", date(2024, 2, 29), date(2029, 1, 1)), [date(2024, 2, 29), date(2028, 2, 29)]);
    // Unknown ones show the first date only.
    assert_eq!(starts("FREQ=HOURLY", d(1, 1), d(1, 9)), [d(1, 1)]);
}

const PARIS_FILE: &str = "BEGIN:VCALENDAR\r\nX-WR-CALNAME:My\\, plans\r\nBEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Supervision\\, weekly\r\nDTSTART;TZID=Europe/Paris:20260323T100000\r\nDTEND;TZID=Europe/Paris:20260323T110000\r\nRRULE:FREQ=WEEKLY;UNTIL=20260413T080000Z\r\nEXDATE;TZID=Europe/Paris:20260406T100000\r\nBEGIN:VALARM\r\nDESCRIPTION:Not this\r\nEND:VALARM\r\nDESCRIPTION:A long li\r\n ne\\nand another\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:a\r\nRECURRENCE-ID;TZID=Europe/Paris:20260330T100000\r\nSUMMARY:Moved\r\nDTSTART;TZID=Europe/Paris:20260331T150000\r\nDURATION:PT30M\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:b\r\nSUMMARY:Trip\r\nDTSTART;VALUE=DATE:20260328\r\nDTEND;VALUE=DATE:20260330\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:c\r\nSTATUS:CANCELLED\r\nDTSTART:20260328T100000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

#[test]
fn a_file_with_time_zones_repeats_and_exceptions() {
    let zone = TimeZone::get("America/Toronto").unwrap();
    let place = Place { account: 1, calendar: "x".into() };
    let mut e = ical::events(PARIS_FILE, &place, "f", "t", date(2026, 3, 1), date(2026, 4, 30), &zone);
    e.sort_by_key(|e| e.details.start);
    let got: Vec<_> = e.iter().map(|e| (e.details.title.as_str(), e.details.start.to_string(), e.repeats)).collect();
    assert_eq!(
        got,
        [
            // Paris changes its clocks on the 29th, Toronto had already.
            ("Supervision, weekly", "2026-03-23T05:00:00".to_string(), true),
            ("Trip", "2026-03-28T00:00:00".into(), false),
            ("Moved", "2026-03-31T09:00:00".into(), true),
            ("Supervision, weekly", "2026-04-13T04:00:00".into(), true),
        ]
    );
    assert_eq!(e[0].details.notes, "A long line\nand another");
    assert_eq!(e[2].details.end, date(2026, 3, 31).at(9, 30, 0, 0));
    let trip = &e[1].details;
    assert!(trip.all_day && trip.on(date(2026, 3, 28)) && trip.on(date(2026, 3, 29)) && !trip.on(date(2026, 3, 30)));
    assert_eq!(ical::calendar_name(PARIS_FILE).as_deref(), Some("My, plans"));
}

fn details(title: &str) -> Details {
    Details { title: title.into(), location: "B; 12".into(), notes: "é".repeat(60) + "\nend", start: date(2026, 7, 1).at(9, 30, 0, 0), end: date(2026, 7, 1).at(11, 0, 0, 0), all_day: false }
}

#[test]
fn written_events_read_back_and_edits_keep_the_rest() {
    let zone = TimeZone::get("Europe/Paris").unwrap();
    let read = |text: &str| ical::events(text, &Place::default(), "", "", date(2026, 1, 1), date(2026, 12, 31), &zone);
    let d = details("Write, a lot");
    let text = ical::write("u1", &d, &zone).unwrap();
    assert!(text.lines().all(|l| l.len() <= 75) && text.contains("DTSTART:20260701T073000Z"));
    assert_eq!(read(&text)[0].details, d);
    // An alarm and a guest that Spine doesn't show survive an edit.
    let extra = "ATTENDEE:mailto:a@example.org\r\nBEGIN:VALARM\r\nDESCRIPTION:Ring\r\nEND:VALARM\r\nEND:VEVENT";
    let with_alarm = text.replace("END:VEVENT", extra);
    let day = Details { all_day: true, start: date(2026, 7, 2).at(0, 0, 0, 0), end: date(2026, 7, 4).at(0, 0, 0, 0), notes: String::new(), ..d };
    let edited = ical::rewrite(&with_alarm, &day, &zone).unwrap();
    assert!(edited.contains("ATTENDEE:mailto:a@example.org") && edited.contains("DESCRIPTION:Ring") && edited.contains("UID:u1"));
    assert_eq!(read(&edited)[0].details, day);
    assert!(ical::rewrite(PARIS_FILE, &day, &zone).is_err(), "a series isn't rewritten");
}

#[test]
fn passwords_stay_on_the_same_site() {
    use http::same_site;
    assert!(same_site("https://caldav.icloud.com/", "https://p42-caldav.icloud.com:443/1/"));
    assert!(!same_site("https://caldav.icloud.com/", "https://icloud.com.example.org/"));
    assert!(!same_site("https://caldav.icloud.com/", "http://p42-caldav.icloud.com/"));
    assert!(!same_site("http://127.0.0.1:1/", "http://127.0.0.1:2/"));
    assert_eq!(link_address(" webcal://example.org/a.ics ").unwrap(), "https://example.org/a.ics");
    assert!(link_address("file:///etc/passwd").is_err() && link_address("nonsense").is_err());
}

type Seen = Arc<Mutex<Vec<String>>>;

/// A server on this computer: `answer` gets each whole request and gives a
/// status and a body.
fn server(answer: impl Fn(&str) -> (u16, String) + Send + 'static) -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let seen = Seen::default();
    let all = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let (mut buf, mut piece) = (Vec::new(), [0; 4096]);
            let request = loop {
                let n = stream.read(&mut piece).unwrap_or(0);
                buf.extend_from_slice(&piece[..n]);
                let text = String::from_utf8_lossy(&buf).to_string();
                let Some((head, body)) = text.split_once("\r\n\r\n") else {
                    assert!(n > 0);
                    continue;
                };
                let length = head.lines().filter_map(|l| l.split_once(':')).find(|(k, _)| k.eq_ignore_ascii_case("content-length")).map_or(0, |(_, v)| v.trim().parse().unwrap());
                if body.len() >= length || n == 0 {
                    break text;
                }
            };
            let (status, body) = answer(&request);
            all.lock().unwrap().push(request);
            let more = if status == 301 { format!("Location: {body}\r\n") } else { String::new() };
            let _ = write!(stream, "HTTP/1.1 {status} X\r\n{more}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    (address, seen)
}

fn multistatus(inner: &str) -> (u16, String) {
    (207, format!(r#"<?xml version="1.0"?><multistatus xmlns="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav" xmlns:A="http://apple.com/ns/ical/">{inner}</multistatus>"#))
}

fn settings_with(account: Account) -> CalendarSettings {
    let mut s = CalendarSettings { google_client: GoogleClient { id: "id".into(), secret: "s".into() }, ..Default::default() };
    s.add(account);
    s
}

#[test]
fn apple_calendars_are_found_read_and_written() {
    let (address, seen) = server(|r| {
        let line = r.lines().next().unwrap();
        // "me:pw" in base64.
        if !r.to_lowercase().contains("authorization: basic bwu6chc=") {
            return (401, String::new());
        }
        match line.split(' ').take(2).collect::<Vec<_>>()[..] {
            ["PROPFIND", "/"] => (301, "/start/".into()),
            ["PROPFIND", "/start/"] => multistatus("<response><href>/start/</href><propstat><prop><current-user-principal><href>/me/</href></current-user-principal></prop></propstat></response>"),
            ["PROPFIND", "/me/"] => multistatus("<response><href>/me/</href><propstat><prop><C:calendar-home-set><href>/me/cal/</href></C:calendar-home-set></prop></propstat></response>"),
            ["PROPFIND", "/me/cal/"] => multistatus(
                r#"<response><href>/me/cal/</href><propstat><prop><resourcetype><collection/></resourcetype></prop></propstat></response>
                <response><href>/me/cal/home/</href><propstat><prop><resourcetype><collection/><C:calendar/></resourcetype><displayname>Home</displayname><A:calendar-color>#FF2968FF</A:calendar-color><C:supported-calendar-component-set><C:comp name="VEVENT"/></C:supported-calendar-component-set></prop></propstat></response>
                <response><href>/me/cal/todo/</href><propstat><prop><resourcetype><collection/><C:calendar/></resourcetype><displayname>Reminders</displayname><C:supported-calendar-component-set><C:comp name="VTODO"/></C:supported-calendar-component-set></prop></propstat></response>
                <response><href>/me/cal/shared/</href><propstat><prop><resourcetype><collection/><C:calendar/></resourcetype><displayname>Shared</displayname><current-user-privilege-set><privilege><read/></privilege></current-user-privilege-set></prop></propstat></response>"#,
            ),
            ["REPORT", "/me/cal/home/"] => multistatus(
                "<response><href>/me/cal/home/1.ics</href><propstat><prop><getetag>\"v1\"</getetag><C:calendar-data>BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:1\nSUMMARY:Lab &amp; tea\nDTSTART;VALUE=DATE:20260704\nEND:VEVENT\nEND:VCALENDAR</C:calendar-data></prop></propstat></response>",
            ),
            ["REPORT", _] => (500, String::new()),
            ["GET", _] => (200, "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:1\nSUMMARY:Lab\nDTSTART;VALUE=DATE:20260704\nEND:VEVENT\nEND:VCALENDAR".into()),
            ["PUT", "/me/cal/home/1.ics"] if !r.contains("\"v1\"") => (412, String::new()),
            ["PUT" | "DELETE", _] => (204, String::new()),
            _ => (404, String::new()),
        }
    });
    assert!(caldav::connect("me", "wrong", &address).unwrap_err().contains("app-specific password"));
    let a = caldav::connect("me", "pw", &address).unwrap();
    let found: Vec<_> = a.calendars.iter().map(|c| (c.name.as_str(), c.color, c.writable)).collect();
    assert_eq!(found, [("Home", [255, 41, 104], true), ("Shared", [90, 150, 240], false)]);
    assert!(!format!("{a:?}").contains("pw"), "no password in the logs");

    let s = settings_with(a);
    let f = fetch(&s, date(2026, 7, 1), date(2026, 7, 31));
    assert_eq!((f.events.len(), f.errors.len()), (1, 1), "one calendar failing doesn't hide the other: {:?}", f.errors);
    let e = &f.events[0];
    assert_eq!((e.details.title.as_str(), e.etag.as_str()), ("Lab & tea", "\"v1\""));

    let writable = s.writable();
    assert_eq!(writable.len(), 1);
    save(&s, &writable[0].0, None, &details("New")).unwrap();
    save(&s, &e.place, Some(e), &details("Changed")).unwrap();
    let stale = Event { etag: "\"v0\"".into(), ..e.clone() };
    assert!(save(&s, &e.place, Some(&stale), &details("Late")).unwrap_err().contains("changed somewhere else"));
    delete(&s, e).unwrap();
    let all = seen.lock().unwrap();
    assert!(all.iter().any(|r| r.starts_with("PUT /me/cal/home/") && r.contains("SUMMARY:New") && r.to_lowercase().contains("if-none-match: *")));
    assert!(all.iter().any(|r| r.starts_with("PUT /me/cal/home/1.ics") && r.contains("SUMMARY:Changed") && r.contains("UID:1")));
    assert!(all.last().unwrap().starts_with("DELETE /me/cal/home/1.ics"));
}

#[test]
fn google_calendars_are_found_read_and_written() {
    let (address, seen) = server(|r| {
        let line = r.lines().next().unwrap().to_string();
        if line.starts_with("POST /token") {
            return if r.contains("refresh_token=good") { (200, r#"{"access_token": "at", "expires_in": 3600}"#.into()) } else { (400, r#"{"error": "invalid_grant"}"#.into()) };
        }
        if !r.to_lowercase().contains("authorization: bearer at") {
            return (401, "{}".into());
        }
        if line.starts_with("GET /users/me/calendarList") {
            return (200, r##"{"items": [{"id": "me@example.org", "summary": "Me", "primary": true, "backgroundColor": "#9fe1e7", "accessRole": "owner"}, {"id": "hol#1", "summary": "Holidays", "accessRole": "reader", "selected": true}]}"##.into());
        }
        if line.starts_with("GET /calendars/hol%231/events") {
            return (403, r#"{"error": {"message": "Calendar API has not been used"}}"#.into());
        }
        if line.starts_with("GET") && !line.contains("pageToken=p2") {
            return (200, r#"{"items": [{"id": "e1", "etag": "\"1\"", "summary": "Meet", "start": {"dateTime": "2026-07-03T10:00:00+02:00"}, "end": {"dateTime": "2026-07-03T11:00:00+02:00"}}], "nextPageToken": "p2"}"#.into());
        }
        if line.starts_with("GET") {
            return (200, r#"{"items": [{"id": "e2_1", "recurringEventId": "e2", "start": {"date": "2026-07-01"}, "end": {"date": "2026-07-02"}}]}"#.into());
        }
        if line.starts_with("DELETE") { (204, String::new()) } else { (200, "{}".into()) }
    });
    let client = GoogleClient { id: "id".into(), secret: "s".into() };
    assert_eq!(google::connect(&client, "bad".into(), &address).unwrap_err(), oauth::EXPIRED);
    let a = google::connect(&client, "good".into(), &address).unwrap();
    assert_eq!((a.user.as_str(), a.calendars.len(), a.calendars[1].writable), ("me@example.org", 2, false));
    let s = settings_with(a);
    let f = fetch(&s, date(2026, 7, 1), date(2026, 7, 31));
    assert!(f.errors.len() == 1 && f.errors[0].contains("has not been used"), "{:?}", f.errors);
    assert_eq!(f.events.iter().map(|e| (e.id.as_str(), e.repeats, e.details.all_day)).collect::<Vec<_>>(), [("e2_1", true, true), ("e1", false, false)]);
    let start: jiff::Timestamp = "2026-07-03T08:00:00Z".parse().unwrap();
    let e = &f.events[1];
    assert_eq!(e.details.start, TimeZone::system().to_datetime(start));

    save(&s, &e.place, None, &details("New")).unwrap();
    save(&s, &e.place, Some(e), &details("Changed")).unwrap();
    delete(&s, e).unwrap();
    let all = seen.lock().unwrap();
    assert!(all.iter().any(|r| r.starts_with("POST /calendars/me%40example.org/events ") && r.contains(r#""summary":"New""#)));
    assert!(all.iter().any(|r| r.starts_with("PATCH /calendars/me%40example.org/events/e1 ") && r.contains(r#""date":null"#) && r.to_lowercase().contains("if-match: \"1\"")));
    assert!(all.last().unwrap().starts_with("DELETE /calendars/me%40example.org/events/e1 "));
}

#[test]
fn an_ical_address_is_checked_and_only_read() {
    let (address, _) = server(|r| if r.starts_with("GET /a.ics") { (200, PARIS_FILE.into()) } else { (200, "<html>".into()) });
    assert!(subscribe(&format!("{address}/page"), "").unwrap_err().contains("isn't a calendar"));
    let a = subscribe(&format!("{address}/a.ics"), " ").unwrap();
    assert_eq!(a.user, "My, plans");
    let mut s = settings_with(a.clone());
    assert_eq!(fetch(&s, date(2026, 3, 1), date(2026, 4, 30)).events.len(), 4);
    assert!(s.writable().is_empty());
    let place = Place { account: s.accounts[0].id, calendar: s.accounts[0].calendars[0].key.clone() };
    assert!(save(&s, &place, None, &details("No")).is_err());
    s.add(a);
    assert_eq!(s.accounts.len(), 1, "added again: replaced");
}

#[test]
fn googles_answer_comes_back_to_this_computer() {
    let client = GoogleClient { id: "my id".into(), secret: String::new() };
    let s = oauth::SignIn::start(client).unwrap();
    let page = url::Url::parse(&s.address).unwrap();
    let get = |k: &str| page.query_pairs().find(|(n, _)| n == k).unwrap().1.to_string();
    assert_eq!((get("client_id"), get("code_challenge_method")), ("my id".into(), "S256".into()));
    let (back, state) = (get("redirect_uri"), get("state"));
    let browser = std::thread::spawn(move || {
        let ask = |q: &str| http::send("GET", &format!("{back}/{q}"), &http::Auth::None, &[], "").unwrap();
        // Neither a favicon nor an answer from another page counts.
        let ignored = (ask("favicon.ico").status, ask("?code=evil&state=guess").status);
        (ignored, ask(&format!("?state={state}&code=4%2Fabc")).body)
    });
    assert_eq!(s.wait_for_code(&Default::default()).unwrap(), "4/abc");
    let (ignored, body) = browser.join().unwrap();
    assert_eq!(ignored, (404, 404));
    assert!(body.contains("go back to Spine"));

    let s = oauth::SignIn::start(GoogleClient::default()).unwrap();
    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(true));
    assert!(s.wait_for_code(&cancel).is_err());
}
