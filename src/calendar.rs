//! The calendar: the habit of working on the project (see [`worklog`]) and
//! the user's own calendars. Google is reached through its Calendar API,
//! Apple through CalDAV, and any other calendar through its iCal link (read
//! only). Linked accounts are the user's, kept in the app's preferences,
//! never in the project; the work log is the project's, never sent anywhere.

use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

pub mod caldav;
pub mod google;
mod http;
pub mod ical;
pub mod oauth;
mod recur;
pub mod worklog;

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Google,
    Apple,
    /// An iCal address: read only.
    Link,
}

/// One calendar of an account.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalendarInfo {
    /// Google's id, or the address for CalDAV and iCal links.
    pub key: String,
    pub name: String,
    pub color: [u8; 3],
    pub writable: bool,
    pub shown: bool,
}

/// A linked account, kept in the preferences.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub id: u64,
    pub kind: Kind,
    /// The e-mail address, or the name given to a link.
    pub user: String,
    /// Google's refresh token or Apple's app-specific password.
    #[serde(default)]
    pub secret: String,
    /// Another server than the provider's (tests); empty otherwise.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub server: String,
    pub calendars: Vec<CalendarInfo>,
}

/// Written by hand so that a log can't give the secrets away. An iCal
/// address is one too.
impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Account({:?} {}, {} calendar(s))", self.kind, self.id, self.calendars.len())
    }
}

/// Spine's identity with Google, needed to sign in there.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GoogleClient {
    pub id: String,
    pub secret: String,
}

impl GoogleClient {
    /// The user's own, else the one built into the app (if any).
    pub fn or_built_in(&self) -> Option<GoogleClient> {
        if !self.id.trim().is_empty() {
            return Some(GoogleClient { id: self.id.trim().into(), secret: self.secret.trim().into() });
        }
        Self::built_in()
    }

    pub fn built_in() -> Option<GoogleClient> {
        let id = option_env!("SPINE_GOOGLE_CLIENT_ID").filter(|s| !s.is_empty())?;
        Some(GoogleClient { id: id.into(), secret: option_env!("SPINE_GOOGLE_CLIENT_SECRET").unwrap_or("").into() })
    }
}

/// The calendar's part of the preferences.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CalendarSettings {
    pub accounts: Vec<Account>,
    pub google_client: GoogleClient,
    /// Where the last event was added: offered first for the next one.
    pub last_used: Option<Place>,
}

impl CalendarSettings {
    pub fn add(&mut self, mut account: Account) {
        // Linking the same account again replaces it.
        let same = |a: &Account| a.kind == account.kind && a.user == account.user && (a.kind != Kind::Link || a.calendars[0].key == account.calendars[0].key);
        self.accounts.retain(|a| !same(a));
        account.id = self.accounts.iter().map(|a| a.id).max().unwrap_or(0) + 1;
        self.accounts.push(account);
    }

    /// Calendars events can be added to, the last one used first.
    pub fn writable(&self) -> Vec<(Place, &CalendarInfo)> {
        let mut v: Vec<_> = self
            .accounts
            .iter()
            .flat_map(|a| a.calendars.iter().filter(|c| c.writable && c.shown).map(|c| (Place { account: a.id, calendar: c.key.clone() }, c)))
            .collect();
        v.sort_by_key(|(p, _)| Some(p) != self.last_used.as_ref());
        v
    }

    pub fn find(&self, place: &Place) -> Option<(&Account, &CalendarInfo)> {
        let a = self.accounts.iter().find(|a| a.id == place.account)?;
        Some((a, a.calendars.iter().find(|c| c.key == place.calendar)?))
    }
}

/// A calendar of one of the accounts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub account: u64,
    pub calendar: String,
}

/// What the user can write in an event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Details {
    pub title: String,
    pub location: String,
    pub notes: String,
    /// In this computer's time zone.
    pub start: DateTime,
    /// The moment it ends; for all-day events, midnight after the last day.
    pub end: DateTime,
    pub all_day: bool,
}

impl Details {
    pub fn on(&self, day: Date) -> bool {
        let start = self.start.date();
        let end = self.end.date();
        // An event ending at midnight isn't on the next day.
        let ends_before = end < day || (end == day && self.end == day.at(0, 0, 0, 0) && start < day);
        start <= day && !ends_before
    }
}

/// An event of a linked calendar, on one of its dates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub place: Place,
    /// Google's id, or the address of its file on a CalDAV server.
    pub id: String,
    pub etag: String,
    /// One date of a repeating event: changed only in its own app, where
    /// the choice between one date and all of them is offered.
    pub repeats: bool,
    pub details: Details,
}

pub fn today() -> Date {
    jiff::ZonedDateTime::now().date()
}

/// The events between two dates, and what went wrong per calendar.
#[derive(Debug, Default)]
pub struct Fetched {
    pub events: Vec<Event>,
    pub errors: Vec<String>,
}

/// Read every calendar shown, each on its own thread.
pub fn fetch(settings: &CalendarSettings, from: Date, to: Date) -> Fetched {
    let client = settings.google_client.or_built_in();
    let mut out = Fetched::default();
    std::thread::scope(|s| {
        let mut work = Vec::new();
        for a in &settings.accounts {
            for c in a.calendars.iter().filter(|c| c.shown) {
                let client = &client;
                work.push((c, s.spawn(move || fetch_one(client.as_ref(), a, c, from, to))));
            }
        }
        for (c, job) in work {
            match job.join().unwrap_or_else(|_| Err("it could not be read".into())) {
                Ok(events) => out.events.extend(events),
                Err(e) => out.errors.push(format!("{}: {e}", c.name)),
            }
        }
    });
    out.events.sort_by(|a, b| (!a.details.all_day, a.details.start, &a.details.title).cmp(&(!b.details.all_day, b.details.start, &b.details.title)));
    out
}

fn fetch_one(client: Option<&GoogleClient>, a: &Account, c: &CalendarInfo, from: Date, to: Date) -> Result<Vec<Event>, String> {
    let place = Place { account: a.id, calendar: c.key.clone() };
    match a.kind {
        Kind::Google => google::events(client, a, &place, from, to),
        Kind::Apple => caldav::events(a, &place, from, to),
        Kind::Link => {
            let text = read_link(&c.key)?;
            Ok(ical::events(&text, &place, "", "", from, to, &TimeZone::system()))
        }
    }
}

/// Add an event (`old` is None) or change one.
pub fn save(settings: &CalendarSettings, place: &Place, old: Option<&Event>, d: &Details) -> Result<(), String> {
    let (a, _) = settings.find(place).ok_or("That calendar isn't linked any more.")?;
    let client = settings.google_client.or_built_in();
    match a.kind {
        Kind::Google => google::save(client.as_ref(), a, place, old, d),
        Kind::Apple => caldav::save(a, place, old, d),
        Kind::Link => Err("This calendar can only be read.".into()),
    }
}

pub fn delete(settings: &CalendarSettings, event: &Event) -> Result<(), String> {
    let (a, _) = settings.find(&event.place).ok_or("That calendar isn't linked any more.")?;
    let client = settings.google_client.or_built_in();
    match a.kind {
        Kind::Google => google::delete(client.as_ref(), a, event),
        Kind::Apple => caldav::delete(a, event),
        Kind::Link => Err("This calendar can only be read.".into()),
    }
}

/// An iCal address as pasted: calendars also share it as webcal://.
pub fn link_address(pasted: &str) -> Result<String, String> {
    let s = pasted.trim();
    let s = match s.split_once("://") {
        Some(("webcal" | "webcals", rest)) => format!("https://{rest}"),
        _ => s.to_string(),
    };
    match url::Url::parse(&s) {
        Ok(u) if matches!(u.scheme(), "https" | "http") && u.host().is_some() => Ok(s),
        _ => Err("Paste the whole address, starting with https:// or webcal://.".into()),
    }
}

fn read_link(address: &str) -> Result<String, String> {
    let r = http::send("GET", address, &http::Auth::None, &[], "")?;
    match r.status {
        200..=299 if r.body.trim_start_matches('\u{feff}').trim_start().starts_with("BEGIN:VCALENDAR") => Ok(r.body),
        200..=299 => Err("That address isn't a calendar. Copy the iCal address (it usually ends in .ics), not the web page's.".into()),
        s => Err(format!("The calendar's server answered with error {s}. Check the address.")),
    }
}

/// Check an iCal address and make an account of it.
pub fn subscribe(pasted: &str, name: &str) -> Result<Account, String> {
    let key = link_address(pasted)?;
    let text = read_link(&key)?;
    let name = match name.trim() {
        "" => ical::calendar_name(&text).unwrap_or_else(|| "Calendar".into()),
        n => n.to_string(),
    };
    let calendar = CalendarInfo { key, name: name.clone(), color: [130, 170, 110], writable: false, shown: true };
    Ok(Account { id: 0, kind: Kind::Link, user: name, secret: String::new(), server: String::new(), calendars: vec![calendar] })
}
