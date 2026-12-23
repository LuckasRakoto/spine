//! The habit of working on the project: the days it was worked on and how
//! much on each, saved with the project in `.spine/worklog.json`, and the streak they make.

use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

pub const MAX_EFFORT: u8 = 10;

/// What each step of the wheel says, from 1.
const EFFORTS: [&str; MAX_EFFORT as usize] = [
    "I opened the project",
    "I showed up and did the minimum",
    "A bit",
    "A fair bit",
    "A solid session",
    "A good chunk",
    "A lot",
    "A whole lot",
    "I was on fire",
    "I gave it everything!",
];

pub fn effort_text(effort: u8) -> &'static str {
    EFFORTS[effort.clamp(1, MAX_EFFORT) as usize - 1]
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Day {
    /// 1 to 10; None: worked, without saying how much.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<u8>,
}

/// One entry per day worked, keyed by date, so that git merges the days of
/// two computers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkLog {
    pub days: BTreeMap<Date, Day>,
}

impl WorkLog {
    pub fn load(path: &Path) -> Result<Self, String> {
        match std::fs::read_to_string(path) {
            Ok(s) => serde_json::from_str(&s).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        crate::fsutil::write_atomic(path, json.as_bytes()).map_err(|e| e.to_string())
    }

    pub fn worked(&self, day: Date) -> bool {
        self.days.contains_key(&day)
    }

    /// Note that `day` was worked on; false when it was known already.
    pub fn mark(&mut self, day: Date) -> bool {
        if self.worked(day) {
            return false;
        }
        self.days.insert(day, Day::default());
        true
    }

    pub fn effort(&self, day: Date) -> Option<u8> {
        self.days.get(&day)?.effort.map(|m| m.clamp(1, MAX_EFFORT))
    }

    /// Days in a row up to today. Until today is worked on, the streak up to
    /// yesterday still stands.
    pub fn streak(&self, today: Date) -> u32 {
        let mut day = today;
        if !self.worked(day) {
            let Ok(d) = day.yesterday() else { return 0 };
            day = d;
        }
        let mut n = 0;
        while self.worked(day) {
            n += 1;
            let Ok(d) = day.yesterday() else { break };
            day = d;
        }
        n
    }

    pub fn best_streak(&self) -> u32 {
        let (mut best, mut run, mut last) = (0, 0, None::<Date>);
        for &d in self.days.keys() {
            run = if last.and_then(|l| l.tomorrow().ok()) == Some(d) { run + 1 } else { 1 };
            best = best.max(run);
            last = Some(d);
        }
        best
    }

    pub fn days_in_month(&self, month: Date) -> usize {
        self.days.range(month.first_of_month()..=month.last_of_month()).count()
    }
}
