//! Repeating events: the dates an iCalendar RRULE gives (RFC 5545).

use jiff::ToSpan;
use jiff::civil::{Date, DateTime, Weekday};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Debug)]
struct Rule {
    freq: Freq,
    interval: i64,
    count: Option<usize>,
    /// "2TU" is (2, Tuesday), "-1FR" (-1, Friday), "MO" (0, Monday).
    by_day: Vec<(i32, Weekday)>,
    by_month_day: Vec<i32>,
    by_month: Vec<i32>,
    by_set_pos: Vec<i32>,
    week_start: Weekday,
}

fn weekday(s: &str) -> Option<Weekday> {
    Some(match s {
        "MO" => Weekday::Monday,
        "TU" => Weekday::Tuesday,
        "WE" => Weekday::Wednesday,
        "TH" => Weekday::Thursday,
        "FR" => Weekday::Friday,
        "SA" => Weekday::Saturday,
        "SU" => Weekday::Sunday,
        _ => return None,
    })
}

/// One part of a rule, such as "UNTIL".
pub fn part<'a>(rule: &'a str, name: &str) -> Option<&'a str> {
    rule.split(';').filter_map(|p| p.split_once('=')).find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim())
}

impl Rule {
    /// None for rules Spine doesn't know (hourly ones, by week number…).
    fn parse(rule: &str) -> Option<Rule> {
        let numbers = |name| -> Option<Vec<i32>> { part(rule, name).map_or(Some(vec![]), |v| v.split(',').map(|n| n.trim().parse().ok()).collect()) };
        if ["BYWEEKNO", "BYYEARDAY"].iter().any(|n| part(rule, n).is_some()) {
            return None;
        }
        let by_day = part(rule, "BYDAY").map_or(Some(vec![]), |v| {
            v.split(',')
                .map(|d| {
                    let d = d.trim();
                    let at = d.len().checked_sub(2).filter(|&i| d.is_char_boundary(i))?;
                    let (n, day) = d.split_at(at);
                    Some((if n.is_empty() { 0 } else { n.parse().ok()? }, weekday(day)?))
                })
                .collect()
        })?;
        Some(Rule {
            freq: match part(rule, "FREQ")? {
                "DAILY" => Freq::Daily,
                "WEEKLY" => Freq::Weekly,
                "MONTHLY" => Freq::Monthly,
                "YEARLY" => Freq::Yearly,
                _ => return None,
            },
            interval: part(rule, "INTERVAL").map_or(Some(1), |v| v.parse().ok())?.clamp(1, 10_000),
            count: part(rule, "COUNT").map_or(Some(None), |v| v.parse().ok().map(Some))?,
            by_day,
            by_month_day: numbers("BYMONTHDAY")?,
            by_month: numbers("BYMONTH")?,
            by_set_pos: numbers("BYSETPOS")?,
            week_start: part(rule, "WKST").and_then(weekday).unwrap_or(Weekday::Monday),
        })
    }

    fn month_allowed(&self, d: Date) -> bool {
        self.by_month.is_empty() || self.by_month.contains(&(d.month() as i32))
    }

    /// The days of `period` (a month, or a year) the rule picks. "2TU"
    /// counts Tuesdays within the period.
    fn pick(&self, period: &[Date], start: Date) -> Vec<Date> {
        let picked = |d: &Date| {
            let day = d.day() as i32;
            let from_end = day - d.days_in_month() as i32 - 1;
            if !self.by_month_day.is_empty() && !self.by_month_day.iter().any(|&n| n == day || n == from_end) {
                return false;
            }
            if !self.by_day.is_empty() {
                let same = || period.iter().filter(|x| x.weekday() == d.weekday());
                let nth = same().filter(|x| *x <= d).count() as i32;
                let from_last = -(same().filter(|x| *x >= d).count() as i32);
                return self.by_day.iter().any(|&(n, w)| w == d.weekday() && (n == 0 || n == nth || n == from_last));
            }
            !self.by_month_day.is_empty() || d.day() == start.day()
        };
        period.iter().copied().filter(picked).collect()
    }

    /// The dates of the `k`th period from `start`'s, and the period's first
    /// day. None past the calendar's end.
    fn period(&self, start: Date, k: i64) -> Option<(Date, Vec<Date>)> {
        let step = k * self.interval;
        let days = |from: Date, n: i32| -> Vec<Date> { (0..n).filter_map(|i| from.checked_add(i.days()).ok()).collect() };
        let (first, mut dates) = match self.freq {
            Freq::Daily => {
                let d = start.checked_add(step.days()).ok()?;
                let ok = (self.by_day.is_empty() || self.by_day.iter().any(|(_, w)| *w == d.weekday()))
                    && (self.by_month_day.is_empty() || self.by_month_day.iter().any(|&n| n == d.day() as i32 || n == d.day() as i32 - d.days_in_month() as i32 - 1));
                (d, if ok && self.month_allowed(d) { vec![d] } else { vec![] })
            }
            Freq::Weekly => {
                let back = start.weekday().since(self.week_start) as i32;
                let first = start.checked_sub(back.days()).ok()?.checked_add(step.weeks()).ok()?;
                let on = |d: &Date| if self.by_day.is_empty() { d.weekday() == start.weekday() } else { self.by_day.iter().any(|(_, w)| *w == d.weekday()) };
                (first, days(first, 7).into_iter().filter(|d| on(d) && self.month_allowed(*d)).collect())
            }
            Freq::Monthly => {
                let first = start.first_of_month().checked_add(step.months()).ok()?;
                let month = days(first, first.days_in_month() as i32);
                (first, if self.month_allowed(first) { self.pick(&month, start) } else { vec![] })
            }
            Freq::Yearly => {
                let first = start.first_of_year().checked_add(step.years()).ok()?;
                let year = days(first, first.days_in_year() as i32);
                let by_whole_year = self.by_month.is_empty() && !self.by_day.is_empty() && self.by_month_day.is_empty();
                let dates = if by_whole_year {
                    self.pick(&year, start)
                } else {
                    let months: Vec<i32> = match (&self.by_month[..], self.by_month_day.is_empty()) {
                        ([], true) => vec![start.month() as i32],
                        ([], false) => (1..=12).collect(),
                        (m, _) => m.to_vec(),
                    };
                    let mut out = Vec::new();
                    for m in 1..=12 {
                        if months.contains(&m) {
                            let month: Vec<Date> = year.iter().copied().filter(|d| d.month() as i32 == m).collect();
                            out.extend(self.pick(&month, start));
                        }
                    }
                    out
                };
                (first, dates)
            }
        };
        if !self.by_set_pos.is_empty() {
            let n = dates.len() as i32;
            let keep = |i: usize| self.by_set_pos.iter().any(|&p| p == i as i32 + 1 || p == i as i32 - n);
            dates = dates.into_iter().enumerate().filter(|(i, _)| keep(*i)).map(|(_, d)| d).collect();
        }
        Some((first, dates))
    }
}

/// The starts `rule` gives from `start` up to the day `last`, while `goes_on`
/// (the rule's UNTIL) holds. A rule Spine doesn't know gives only `start`.
pub fn starts(rule: &str, start: DateTime, last: Date, goes_on: impl Fn(DateTime) -> bool) -> Vec<DateTime> {
    let mut out = vec![start];
    let Some(rule) = Rule::parse(rule) else { return out };
    let max = rule.count.unwrap_or(usize::MAX);
    for k in 0..40_000 {
        let Some((first, dates)) = rule.period(start.date(), k) else { break };
        if first > last {
            break;
        }
        for d in dates {
            let at = d.to_datetime(start.time());
            if at <= start {
                continue;
            }
            if out.len() >= max || !goes_on(at) {
                return out;
            }
            out.push(at);
        }
    }
    out
}
