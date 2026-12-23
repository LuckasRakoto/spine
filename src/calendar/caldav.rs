//! Apple's calendars, through CalDAV (RFC 4791) with an app-specific password.

use super::http::{Auth, Reply, join, same_site, send};
use super::{Account, CalendarInfo, Details, Event, Kind, Place, ical};
use jiff::ToSpan;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use roxmltree::{Document, Node};

const APPLE: &str = "https://caldav.icloud.com/";
const XML: (&str, &str) = ("Content-Type", "application/xml; charset=utf-8");

fn child<'a>(n: Node<'a, 'a>, name: &str) -> Option<Node<'a, 'a>> {
    n.descendants().find(|d| d.tag_name().name() == name)
}

fn text_in<'a>(n: Node<'a, 'a>, name: &str) -> Option<&'a str> {
    child(n, name).and_then(|c| c.text()).map(str::trim).filter(|t| !t.is_empty())
}

fn check(status: u16) -> Result<(), String> {
    match status {
        200..=299 => Ok(()),
        401 | 403 => Err("Apple didn't accept the sign-in. Use your Apple Account's e-mail address and an app-specific password (not your usual password). Changing the account's password cancels the app-specific ones.".into()),
        404 | 410 => Err("It isn't there any more. Refresh the calendar.".into()),
        409 | 412 => Err("It was changed somewhere else meanwhile. Refresh and try again.".into()),
        s => Err(format!("The calendar's server answered with error {s}.")),
    }
}

/// Ask a WebDAV server, and give back its XML.
fn ask(a: &Account, method: &str, address: &str, depth: &str, body: &str) -> Result<Reply, String> {
    let r = send(method, address, &Auth::Basic(&a.user, &a.secret), &[XML, ("Depth", depth)], body)?;
    check(r.status)?;
    Ok(r)
}

fn parse(r: &Reply) -> Result<Document<'_>, String> {
    Document::parse(&r.body).map_err(|e| {
        log::warn!("calendar: unreadable XML: {e}");
        "The calendar's server sent a reply Spine couldn't read.".to_string()
    })
}

/// An address the server gave. The password goes there next, so it has to be
/// the same site.
fn follow(from: &str, href: &str) -> Result<String, String> {
    let to = join(from, href)?;
    if same_site(from, &to) { Ok(to) } else { Err("The server points to another site, so Spine stopped there.".into()) }
}

/// The address inside `prop` in the reply to a PROPFIND.
fn find_address(a: &Account, address: &str, prop: &str, ns: &str) -> Result<String, String> {
    let body = format!(r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:" xmlns:x="{ns}"><d:prop><x:{prop}/></d:prop></d:propfind>"#);
    let r = ask(a, "PROPFIND", address, "0", &body)?;
    let doc = parse(&r)?;
    let href = child(doc.root(), prop).and_then(|n| text_in(n, "href")).ok_or("The server didn't say where the calendars are.")?;
    follow(&r.url, href)
}

fn color(s: &str) -> Option<[u8; 3]> {
    let h = s.trim().strip_prefix('#')?;
    let two = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    Some([two(0)?, two(2)?, two(4)?])
}

/// Sign in and list the account's calendars. `server` is empty for Apple's.
pub fn connect(user: &str, password: &str, server: &str) -> Result<Account, String> {
    let mut a = Account { id: 0, kind: Kind::Apple, user: user.trim().into(), secret: password.trim().into(), server: server.into(), calendars: vec![] };
    let start = if server.is_empty() { APPLE } else { server };
    let principal = find_address(&a, start, "current-user-principal", "DAV:")?;
    let home = find_address(&a, &principal, "calendar-home-set", "urn:ietf:params:xml:ns:caldav")?;
    let body = r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:i="http://apple.com/ns/ical/"><d:prop><d:resourcetype/><d:displayname/><d:current-user-privilege-set/><c:supported-calendar-component-set/><i:calendar-color/></d:prop></d:propfind>"#;
    let r = ask(&a, "PROPFIND", &home, "1", body)?;
    let doc = parse(&r)?;
    for resp in doc.descendants().filter(|n| n.tag_name().name() == "response") {
        let is_calendar = child(resp, "resourcetype").is_some_and(|t| t.children().any(|c| c.tag_name().name() == "calendar"));
        let holds_events = child(resp, "supported-calendar-component-set")
            .is_none_or(|s| s.children().filter(|c| c.is_element()).all(|c| c.attribute("name").is_none()) || s.children().any(|c| c.attribute("name") == Some("VEVENT")));
        let Some(href) = text_in(resp, "href").filter(|_| is_calendar && holds_events) else { continue };
        let writable = child(resp, "current-user-privilege-set").filter(|s| s.children().any(|c| c.is_element())).is_none_or(|s| ["write", "write-content", "all"].iter().any(|w| child(s, w).is_some()));
        a.calendars.push(CalendarInfo {
            key: follow(&r.url, href)?,
            name: text_in(resp, "displayname").unwrap_or("Calendar").to_string(),
            color: text_in(resp, "calendar-color").and_then(color).unwrap_or([90, 150, 240]),
            writable,
            shown: true,
        });
    }
    if a.calendars.is_empty() { Err("The account has no calendars.".into()) } else { Ok(a) }
}

pub fn events(a: &Account, place: &Place, from: Date, to: Date) -> Result<Vec<Event>, String> {
    // A day more on each side: the dates are this computer's, the query's UTC.
    let day = |d: Date| d.strftime("%Y%m%dT000000Z").to_string();
    let (start, end) = (day(from.checked_sub(1.day()).unwrap_or(from)), day(to.checked_add(2.days()).unwrap_or(to)));
    let body = format!(
        r#"<?xml version="1.0" encoding="utf-8"?><c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><d:getetag/><c:calendar-data/></d:prop><c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT"><c:time-range start="{start}" end="{end}"/></c:comp-filter></c:comp-filter></c:filter></c:calendar-query>"#
    );
    let r = ask(a, "REPORT", &place.calendar, "1", &body)?;
    let doc = parse(&r)?;
    let mut out = Vec::new();
    for resp in doc.descendants().filter(|n| n.tag_name().name() == "response") {
        let (Some(href), Some(data)) = (text_in(resp, "href"), text_in(resp, "calendar-data")) else { continue };
        let etag = text_in(resp, "getetag").unwrap_or("");
        out.extend(ical::events(data, place, &join(&r.url, href)?, etag, from, to, &TimeZone::system()));
    }
    Ok(out)
}

const ICS: (&str, &str) = ("Content-Type", "text/calendar; charset=utf-8");

pub fn save(a: &Account, place: &Place, old: Option<&Event>, d: &Details) -> Result<(), String> {
    let auth = Auth::Basic(&a.user, &a.secret);
    let local = TimeZone::system();
    let r = match old {
        None => {
            let uid = super::oauth::random_text(18)?;
            let address = join(&format!("{}/", place.calendar.trim_end_matches('/')), &format!("{uid}.ics"))?;
            send("PUT", &address, &auth, &[ICS, ("If-None-Match", "*")], &ical::write(&uid, d, &local)?)?
        }
        Some(old) => {
            let address = follow(&place.calendar, &old.id)?;
            let current = send("GET", &address, &auth, &[], "")?;
            check(current.status)?;
            let text = ical::rewrite(&current.body, d, &local)?;
            send("PUT", &address, &auth, &if_match(old, &[ICS]), &text)?
        }
    };
    check(r.status)
}

pub fn delete(a: &Account, event: &Event) -> Result<(), String> {
    let address = follow(&event.place.calendar, &event.id)?;
    check(send("DELETE", &address, &Auth::Basic(&a.user, &a.secret), &if_match(event, &[]), "")?.status)
}

/// Only if nobody changed the event since Spine read it.
fn if_match<'a>(event: &'a Event, more: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
    let mut h = more.to_vec();
    if !event.etag.is_empty() {
        h.push(("If-Match", &event.etag));
    }
    h
}
