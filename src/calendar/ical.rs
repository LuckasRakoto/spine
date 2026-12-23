//! iCalendar files (RFC 5545): reading the events between two dates, and
//! writing one.

use super::{Details, Event, Place, recur};
use jiff::ToSpan;
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

/// One line, "NAME;PARAM=x:value".
struct Prop {
    name: String,
    params: Vec<(String, String)>,
    value: String,
}

impl Prop {
    fn parse(line: &str) -> Option<Prop> {
        let mut quoted = false;
        let colon = line.char_indices().find(|&(_, c)| {
            quoted ^= c == '"';
            c == ':' && !quoted
        })?;
        let (head, value) = (&line[..colon.0], &line[colon.0 + 1..]);
        let mut parts = head.split(';');
        let name = parts.next()?.to_ascii_uppercase();
        let params = parts.filter_map(|p| p.split_once('=')).map(|(k, v)| (k.to_ascii_uppercase(), v.trim_matches('"').to_string())).collect();
        Some(Prop { name, params, value: value.to_string() })
    }

    fn param(&self, name: &str) -> Option<&str> {
        self.params.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
}

/// A date, or a wall clock time in a time zone.
#[derive(Clone, Debug)]
struct Stamp {
    at: DateTime,
    zone: TimeZone,
    day: bool,
}

impl Stamp {
    /// `local` stands in for times without a zone and for zones that aren't
    /// in the time zone database.
    fn parse(value: &str, zone: Option<&str>, local: &TimeZone) -> Option<Stamp> {
        let v = value.trim();
        let number = |r: std::ops::Range<usize>| v.get(r)?.parse::<i16>().ok();
        let date = Date::new(number(0..4)?, number(4..6)? as i8, number(6..8)? as i8).ok()?;
        if v.len() == 8 {
            return Some(Stamp { at: date.at(0, 0, 0, 0), zone: local.clone(), day: true });
        }
        // Second 60 is a leap second.
        let time = Time::new(number(9..11)? as i8, number(11..13)? as i8, number(13..15).unwrap_or(0).min(59) as i8, 0).ok()?;
        let zone = if v.ends_with('Z') { TimeZone::UTC } else { zone.and_then(|z| TimeZone::get(z).ok()).unwrap_or_else(|| local.clone()) };
        Some(Stamp { at: date.to_datetime(time), zone, day: false })
    }

    fn of(p: &Prop, local: &TimeZone) -> Option<Stamp> {
        Self::parse(&p.value, p.param("TZID"), local)
    }

    fn moment(&self) -> Option<Timestamp> {
        self.zone.to_timestamp(self.at).ok()
    }

    fn moved_to(&self, at: DateTime) -> Stamp {
        Stamp { at, ..self.clone() }
    }
}

/// The lines of a file, with folded ones joined.
fn lines(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in text.trim_start_matches('\u{feff}').split('\n') {
        let l = l.strip_suffix('\r').unwrap_or(l);
        match (l.strip_prefix([' ', '\t']), out.last_mut()) {
            (Some(rest), Some(last)) => last.push_str(rest),
            _ if l.is_empty() => {}
            _ => out.push(l.to_string()),
        }
    }
    out
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => out.push('\n'),
            Some(c) => out.push(c),
            None => {}
        }
    }
    out
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace("\r\n", "\n").replace('\n', "\\n")
}

/// The properties of each event, without those of its alarms.
fn blocks(text: &str) -> Vec<Vec<Prop>> {
    let mut out = Vec::new();
    let mut event: Option<Vec<Prop>> = None;
    let mut inside = 0;
    for p in lines(text).iter().filter_map(|l| Prop::parse(l)) {
        match (p.name.as_str(), &mut event) {
            ("BEGIN", None) if p.value.eq_ignore_ascii_case("VEVENT") => event = Some(Vec::new()),
            ("BEGIN", Some(_)) => inside += 1,
            ("END", Some(_)) if inside > 0 => inside -= 1,
            ("END", Some(_)) => out.extend(event.take()),
            (_, Some(e)) if inside == 0 => e.push(p),
            _ => {}
        }
    }
    out
}

pub fn calendar_name(text: &str) -> Option<String> {
    let p = lines(text).iter().filter_map(|l| Prop::parse(l)).find(|p| p.name == "X-WR-CALNAME")?;
    Some(unescape(&p.value)).filter(|n| !n.trim().is_empty())
}

/// "P1DT2H30M" in seconds.
fn duration(s: &str) -> Option<i64> {
    let s = s.trim().trim_start_matches('+').strip_prefix('P')?;
    let (mut total, mut n) = (0i64, 0i64);
    for c in s.chars() {
        let unit = match c {
            '0'..='9' => {
                n = n.checked_mul(10)?.checked_add(c as i64 - '0' as i64)?;
                continue;
            }
            'T' => continue,
            'W' => 604_800,
            'D' => 86_400,
            'H' => 3_600,
            'M' => 60,
            'S' => 1,
            _ => return None,
        };
        total = total.checked_add(n.checked_mul(unit)?)?;
        n = 0;
    }
    Some(total)
}

/// The events of an iCalendar file on the days from `from` to `to`, with
/// repeating events on each of their dates. `id` and `etag` are the file's.
#[allow(clippy::too_many_arguments)]
pub fn events(text: &str, place: &Place, id: &str, etag: &str, from: Date, to: Date, local: &TimeZone) -> Vec<Event> {
    let blocks = blocks(text);
    let get = |b: &'_ [Prop], name: &str| b.iter().position(|p| p.name == name);
    let text_of = |b: &[Prop], name: &str| get(b, name).map(|i| unescape(&b[i].value)).unwrap_or_default();
    let stamp_of = |b: &[Prop], name: &str| get(b, name).and_then(|i| Stamp::of(&b[i], local));
    // Dates of a series that were moved or edited have a block of their own.
    let moved: Vec<(String, Option<Timestamp>)> =
        blocks.iter().filter_map(|b| stamp_of(b, "RECURRENCE-ID").map(|s| (text_of(b, "UID"), s.moment()))).collect();
    let mut out = Vec::new();
    for b in &blocks {
        let Some(start) = stamp_of(b, "DTSTART") else { continue };
        if text_of(b, "STATUS").eq_ignore_ascii_case("CANCELLED") {
            continue;
        }
        let length = match (stamp_of(b, "DTEND"), get(b, "DURATION").and_then(|i| duration(&b[i].value))) {
            (Some(end), _) if start.day => end.at.duration_since(start.at).as_secs().max(86_400),
            (Some(end), _) => end.moment().zip(start.moment()).map_or(0, |(e, s)| e.duration_since(s).as_secs().max(0)),
            (None, Some(d)) => d,
            (None, None) => if start.day { 86_400 } else { 0 },
        };
        let own_date = get(b, "RECURRENCE-ID").is_some();
        let rule = get(b, "RRULE").map(|i| b[i].value.clone());
        let list = |name: &str| -> Vec<Stamp> {
            let props = b.iter().filter(|p| p.name == name);
            props.flat_map(|p| p.value.split(',').filter_map(|v| Stamp::parse(v, p.param("TZID"), local)).collect::<Vec<_>>()).collect()
        };
        let extra = list("RDATE");
        let repeats = own_date || rule.is_some() || !extra.is_empty();
        let mut starts = vec![start.at];
        if let (Some(rule), false) = (&rule, own_date) {
            let until = recur::part(rule, "UNTIL").and_then(|u| Stamp::parse(u, None, &start.zone));
            let goes_on = |at: DateTime| match &until {
                None => true,
                Some(u) if u.day || start.day => at.date() <= u.at.date(),
                Some(u) => start.moved_to(at).moment() <= u.moment(),
            };
            // A day more: its zone may be ahead of this computer's.
            starts = recur::starts(rule, start.at, to.checked_add(1.day()).unwrap_or(to), goes_on);
        }
        let mut starts: Vec<Stamp> = starts.into_iter().map(|at| start.moved_to(at)).collect();
        starts.extend(extra);
        let skipped: Vec<Stamp> = list("EXDATE");
        let uid = text_of(b, "UID");
        for s in starts {
            let moment = s.moment();
            let gone = skipped.iter().any(|x| if x.day { x.at.date() == s.at.date() } else { x.moment() == moment })
                || (!own_date && moved.iter().any(|(u, m)| *u == uid && *m == moment));
            if gone {
                continue;
            }
            let (start_at, end_at) = if s.day {
                (Some(s.at), s.at.checked_add(SignedDuration::from_secs(length)).ok())
            } else {
                let end = moment.and_then(|m| m.checked_add(SignedDuration::from_secs(length)).ok());
                (moment.map(|m| local.to_datetime(m)), end.map(|m| local.to_datetime(m)))
            };
            let (Some(start), Some(end)) = (start_at, end_at) else { continue };
            if start.date() > to || end.date() < from {
                continue;
            }
            let details = Details { title: text_of(b, "SUMMARY"), location: text_of(b, "LOCATION"), notes: text_of(b, "DESCRIPTION"), start, end, all_day: s.day };
            out.push(Event { place: place.clone(), id: id.to_string(), etag: etag.to_string(), repeats, details });
        }
    }
    out
}

/// A line cut into pieces of at most 75 bytes, as the format asks.
fn fold(line: &str) -> String {
    let mut out = String::new();
    let mut room = 75;
    for c in line.chars() {
        if c.len_utf8() > room {
            out.push_str("\r\n ");
            room = 74;
        }
        room -= c.len_utf8();
        out.push(c);
    }
    out + "\r\n"
}

fn utc(t: Timestamp) -> String {
    t.strftime("%Y%m%dT%H%M%SZ").to_string()
}

/// The lines Spine writes for an event's details.
fn detail_lines(d: &Details, local: &TimeZone) -> Result<Vec<String>, String> {
    let mut out = vec![format!("SUMMARY:{}", escape(&d.title))];
    if d.all_day {
        out.push(format!("DTSTART;VALUE=DATE:{}", d.start.date().strftime("%Y%m%d")));
        out.push(format!("DTEND;VALUE=DATE:{}", d.end.date().strftime("%Y%m%d")));
    } else {
        for (name, at) in [("DTSTART", d.start), ("DTEND", d.end)] {
            let t = local.to_timestamp(at).map_err(|_| "That date can't be used.")?;
            out.push(format!("{name}:{}", utc(t)));
        }
    }
    for (name, text) in [("LOCATION", &d.location), ("DESCRIPTION", &d.notes)] {
        if !text.trim().is_empty() {
            out.push(format!("{name}:{}", escape(text)));
        }
    }
    Ok(out)
}

/// A new file with one event.
pub fn write(uid: &str, d: &Details, local: &TimeZone) -> Result<String, String> {
    let now = utc(Timestamp::now());
    let mut all = vec!["BEGIN:VCALENDAR".to_string(), "VERSION:2.0".into(), "PRODID:-//Spine//Calendar//EN".into(), "BEGIN:VEVENT".into()];
    all.push(format!("UID:{uid}"));
    all.push(format!("DTSTAMP:{now}"));
    all.extend(detail_lines(d, local)?);
    all.extend(["END:VEVENT".to_string(), "END:VCALENDAR".into()]);
    Ok(all.iter().map(|l| fold(l)).collect())
}

/// `text`, a file with one event, with new details: everything Spine doesn't
/// edit (alarms, guests, colours) stays.
pub fn rewrite(text: &str, d: &Details, local: &TimeZone) -> Result<String, String> {
    const OURS: [&str; 7] = ["SUMMARY", "DTSTART", "DTEND", "DURATION", "LOCATION", "DESCRIPTION", "LAST-MODIFIED"];
    let (mut out, mut path) = (String::new(), Vec::<String>::new());
    let mut written = false;
    for line in lines(text) {
        let name = Prop::parse(&line).map(|p| (p.name, p.value.to_ascii_uppercase()));
        let in_event = path.last().is_some_and(|c| c == "VEVENT");
        match &name {
            Some((n, v)) if n == "BEGIN" => path.push(v.clone()),
            Some((n, _)) if n == "END" => {
                if in_event {
                    if written {
                        return Err("This event has several parts. Change it in its own app.".into());
                    }
                    detail_lines(d, local)?.iter().for_each(|l| out += &fold(l));
                    out += &fold(&format!("LAST-MODIFIED:{}", utc(Timestamp::now())));
                    written = true;
                }
                path.pop();
            }
            Some((n, _)) if in_event && OURS.contains(&n.as_str()) => continue,
            _ => {}
        }
        out += &fold(&line);
    }
    if written { Ok(out) } else { Err("The server's copy of this event couldn't be read.".into()) }
}
