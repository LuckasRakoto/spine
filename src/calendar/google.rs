//! Google's calendars, through the Calendar API (v3).

use super::http::{Auth, send};
use super::{Account, CalendarInfo, Details, Event, GoogleClient, Kind, Place, oauth};
use jiff::Timestamp;
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use serde_json::{Value, json};

const API: &str = "https://www.googleapis.com/calendar/v3";

fn call(token: &str, server: &str, method: &str, path: &str, headers: &[(&str, &str)], body: Option<&Value>) -> Result<Value, String> {
    let base = if server.is_empty() { API } else { server };
    let mut h = vec![("Content-Type", "application/json")];
    h.extend(headers);
    let text = body.map(Value::to_string).unwrap_or_default();
    let r = send(method, &format!("{base}{path}"), &Auth::Bearer(token), &h, &text)?;
    let v: Value = serde_json::from_str(&r.body).unwrap_or_default();
    let said = v.pointer("/error/message").and_then(Value::as_str).unwrap_or("");
    match r.status {
        200..=299 => Ok(v),
        401 => Err(oauth::EXPIRED.into()),
        404 | 410 => Err("It isn't there any more. Refresh the calendar.".into()),
        412 => Err("It was changed somewhere else meanwhile. Refresh and try again.".into()),
        s => Err(format!("Google answered with error {s}. {said}")),
    }
}

/// An id or a query value inside an address.
fn enc(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>().replace('+', "%20")
}

fn color(s: &str) -> Option<[u8; 3]> {
    let n = u32::from_str_radix(s.strip_prefix('#')?, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

/// The account behind a new sign-in, with its calendars.
pub fn connect(client: &GoogleClient, refresh_token: String, server: &str) -> Result<Account, String> {
    let mut a = Account { id: 0, kind: Kind::Google, user: "Google".into(), secret: refresh_token, server: server.into(), calendars: vec![] };
    let token = oauth::access_token(Some(client), &a)?;
    let v = call(&token, server, "GET", "/users/me/calendarList?maxResults=250", &[], None)?;
    for c in v["items"].as_array().into_iter().flatten() {
        let Some(id) = c["id"].as_str() else { continue };
        // The main calendar's id is the account's address.
        if c["primary"].as_bool() == Some(true) {
            a.user = id.to_string();
        }
        a.calendars.push(CalendarInfo {
            key: id.into(),
            name: c["summaryOverride"].as_str().or(c["summary"].as_str()).unwrap_or(id).into(),
            color: c["backgroundColor"].as_str().and_then(color).unwrap_or([90, 150, 240]),
            writable: matches!(c["accessRole"].as_str(), Some("owner" | "writer")),
            shown: c["selected"].as_bool().unwrap_or(false) || c["primary"].as_bool().unwrap_or(false),
        });
    }
    if a.calendars.is_empty() { Err("The account has no calendars.".into()) } else { Ok(a) }
}

/// `{"date": …}` or `{"dateTime": …}`: the local time, and whether it's a day.
fn time_of(v: &Value, local: &TimeZone) -> Option<(DateTime, bool)> {
    if let Some(d) = v["date"].as_str() {
        return Some((d.parse::<Date>().ok()?.at(0, 0, 0, 0), true));
    }
    Some((local.to_datetime(v["dateTime"].as_str()?.parse::<Timestamp>().ok()?), false))
}

pub fn events(client: Option<&GoogleClient>, a: &Account, place: &Place, from: Date, to: Date) -> Result<Vec<Event>, String> {
    let token = oauth::access_token(client, a)?;
    let local = TimeZone::system();
    let moment = |d: Date| local.to_timestamp(d.at(0, 0, 0, 0)).map(|t| t.to_string()).map_err(|e| e.to_string());
    let (start, end) = (moment(from)?, moment(to.tomorrow().unwrap_or(to))?);
    let mut out = Vec::new();
    let mut page = String::new();
    loop {
        // singleEvents: repeating events come as their separate dates.
        let path = format!("/calendars/{}/events?singleEvents=true&orderBy=startTime&maxResults=2500&timeMin={}&timeMax={}{page}", enc(&place.calendar), enc(&start), enc(&end));
        let v = call(&token, &a.server, "GET", &path, &[], None)?;
        for e in v["items"].as_array().into_iter().flatten() {
            let Some(((start, all_day), (end, _))) = time_of(&e["start"], &local).zip(time_of(&e["end"], &local)) else { continue };
            let text = |k: &str| e[k].as_str().unwrap_or("").to_string();
            out.push(Event {
                place: place.clone(),
                id: text("id"),
                etag: text("etag"),
                repeats: e["recurringEventId"].is_string(),
                details: Details { title: text("summary"), location: text("location"), notes: text("description"), start, end, all_day },
            });
        }
        match v["nextPageToken"].as_str() {
            Some(t) => page = format!("&pageToken={}", enc(t)),
            None => return Ok(out),
        }
    }
}

fn body(d: &Details) -> Result<Value, String> {
    let local = TimeZone::system();
    // The unused kind of time is cleared, for events that change kind.
    let time = |at: DateTime| -> Result<Value, String> {
        if d.all_day {
            return Ok(json!({"date": at.date().to_string(), "dateTime": null}));
        }
        let t = local.to_timestamp(at).map_err(|_| "That date can't be used.")?;
        Ok(json!({"date": null, "dateTime": t.to_string()}))
    };
    Ok(json!({"summary": d.title, "location": d.location, "description": d.notes, "start": time(d.start)?, "end": time(d.end)?}))
}

pub fn save(client: Option<&GoogleClient>, a: &Account, place: &Place, old: Option<&Event>, d: &Details) -> Result<(), String> {
    let token = oauth::access_token(client, a)?;
    let path = format!("/calendars/{}/events", enc(&place.calendar));
    match old {
        None => call(&token, &a.server, "POST", &path, &[], Some(&body(d)?)),
        Some(e) => call(&token, &a.server, "PATCH", &format!("{path}/{}", enc(&e.id)), &if_match(e), Some(&body(d)?)),
    }
    .map(|_| ())
}

pub fn delete(client: Option<&GoogleClient>, a: &Account, e: &Event) -> Result<(), String> {
    let token = oauth::access_token(client, a)?;
    call(&token, &a.server, "DELETE", &format!("/calendars/{}/events/{}", enc(&e.place.calendar), enc(&e.id)), &if_match(e), None).map(|_| ())
}

fn if_match(e: &Event) -> Vec<(&str, &str)> {
    if e.etag.is_empty() { vec![] } else { vec![("If-Match", &e.etag)] }
}
