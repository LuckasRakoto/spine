//! Undo/redo history for a text buffer. Edits are stored as small diffs
//! (what was removed and inserted where), found by comparing the buffer
//! with a shadow copy, so every kind of change is captured: typing,
//! completions, comment toggling, replace-all, vim commands.

use std::time::{Duration, Instant};

/// One change: at byte `at`, `removed` was replaced by `inserted`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub at: usize,
    pub removed: String,
    pub inserted: String,
    pub cursor_before: usize,
    pub cursor_after: usize,
}

/// The single edit that turns `old` into `new`, via common prefix/suffix.
pub fn diff(old: &str, new: &str) -> Option<Edit> {
    if old == new {
        return None;
    }
    let mut prefix = old.bytes().zip(new.bytes()).take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(prefix) || !new.is_char_boundary(prefix) {
        prefix -= 1;
    }
    let max_suffix = old.len().min(new.len()) - prefix;
    let mut suffix = old.bytes().rev().zip(new.bytes().rev()).take(max_suffix).take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(old.len() - suffix) || !new.is_char_boundary(new.len() - suffix) {
        suffix -= 1;
    }
    Some(Edit {
        at: prefix,
        removed: old[prefix..old.len() - suffix].to_string(),
        inserted: new[prefix..new.len() - suffix].to_string(),
        cursor_before: 0,
        cursor_after: 0,
    })
}

/// Edits closer together than this, continuing each other, undo together.
const GROUP_WINDOW: Duration = Duration::from_millis(1200);
/// Keep at most this many undo steps per document.
const MAX_STEPS: usize = 1000;

#[derive(Debug, Clone)]
struct Step {
    edit: Edit,
    time: Instant,
}

#[derive(Debug, Clone, Default)]
pub struct History {
    undo: Vec<Step>,
    redo: Vec<Edit>,
    /// The buffer as of the last recorded state.
    shadow: String,
    shadow_cursor: usize,
    /// Start a new undo step even if the next edit continues the last one.
    break_group: bool,
}

impl History {
    pub fn new(text: &str) -> Self {
        History { shadow: text.to_string(), ..Default::default() }
    }

    /// Forget everything (e.g. after reloading the file from disk).
    pub fn reset(&mut self, text: &str) {
        *self = History::new(text);
    }

    #[cfg(test)]
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    #[cfg(test)]
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// The next edit starts its own undo step (e.g. leaving vim insert mode).
    pub fn break_group(&mut self) {
        self.break_group = true;
    }

    /// Record whatever changed since last time. `cursor` is the cursor now.
    /// Returns the change as (byte, removed length, inserted length).
    pub fn record(&mut self, text: &str, cursor: usize, now: Instant) -> Option<(usize, usize, usize)> {
        let Some(mut edit) = diff(&self.shadow, text) else {
            self.shadow_cursor = cursor;
            return None;
        };
        let change = (edit.at, edit.removed.len(), edit.inserted.len());
        edit.cursor_before = self.shadow_cursor;
        edit.cursor_after = cursor;
        self.redo.clear();
        let merged = !self.break_group
            && self.undo.last_mut().is_some_and(|last| {
                if now.duration_since(last.time) > GROUP_WINDOW {
                    return false;
                }
                let l = &mut last.edit;
                let typing = l.removed.is_empty() && edit.removed.is_empty() && edit.at == l.at + l.inserted.len() && !edit.inserted.contains('\n');
                let backspacing = l.inserted.is_empty() && edit.inserted.is_empty() && edit.at + edit.removed.len() == l.at;
                if typing {
                    l.inserted.push_str(&edit.inserted);
                    l.cursor_after = edit.cursor_after;
                    true
                } else if backspacing {
                    l.removed.insert_str(0, &edit.removed);
                    l.at = edit.at;
                    l.cursor_after = edit.cursor_after;
                    true
                } else {
                    false
                }
            });
        if merged {
            if let Some(last) = self.undo.last_mut() {
                last.time = now;
            }
        } else {
            self.undo.push(Step { edit, time: now });
            if self.undo.len() > MAX_STEPS {
                self.undo.remove(0);
            }
        }
        self.break_group = false;
        self.shadow = text.to_string();
        self.shadow_cursor = cursor;
        Some(change)
    }

    /// Undo the last step in `text`; returns the cursor to restore.
    pub fn undo(&mut self, text: &mut String) -> Option<usize> {
        let step = self.undo.pop()?;
        let e = step.edit;
        let end = e.at + e.inserted.len();
        if end > text.len() || text[e.at..end] != e.inserted {
            // The buffer changed without being recorded: give up safely.
            self.reset(text);
            return None;
        }
        text.replace_range(e.at..end, &e.removed);
        let cursor = e.cursor_before.min(text.len());
        self.redo.push(e);
        self.shadow = text.clone();
        self.shadow_cursor = cursor;
        self.break_group = true;
        Some(cursor)
    }

    /// Redo the last undone step; returns the cursor to restore.
    pub fn redo(&mut self, text: &mut String) -> Option<usize> {
        let e = self.redo.pop()?;
        let end = e.at + e.removed.len();
        if end > text.len() || text[e.at..end] != e.removed {
            self.reset(text);
            return None;
        }
        text.replace_range(e.at..end, &e.inserted);
        let cursor = e.cursor_after.min(text.len());
        self.undo.push(Step { edit: e, time: Instant::now() });
        self.shadow = text.clone();
        self.shadow_cursor = cursor;
        self.break_group = true;
        Some(cursor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_finds_the_changed_middle() {
        let e = diff("hello world", "hello brave world").unwrap();
        assert_eq!((e.at, e.removed.as_str(), e.inserted.as_str()), (6, "", "brave "));
        let e = diff("abc", "ac").unwrap();
        assert_eq!((e.at, e.removed.as_str(), e.inserted.as_str()), (1, "b", ""));
        assert!(diff("same", "same").is_none());
        // repeated characters: prefix wins, still a valid edit
        let e = diff("aaa", "aaaa").unwrap();
        assert_eq!((e.at, e.inserted.as_str()), (3, "a"));
    }

    #[test]
    fn diff_respects_utf8_boundaries() {
        let e = diff("café au lait", "cafè au lait").unwrap();
        assert_eq!((e.removed.as_str(), e.inserted.as_str()), ("é", "è"));
        let e = diff("ü", "üü").unwrap();
        assert_eq!(e.inserted, "ü");
    }

    fn type_text(h: &mut History, buf: &mut String, s: &str, t: Instant) {
        for c in s.chars() {
            buf.push(c);
            h.record(buf, buf.len(), t);
        }
    }

    #[test]
    fn typing_is_grouped_and_undone_together() {
        let t0 = Instant::now();
        let mut buf = String::new();
        let mut h = History::new(&buf);
        type_text(&mut h, &mut buf, "hello", t0);
        type_text(&mut h, &mut buf, "\nworld", t0);
        assert_eq!(buf, "hello\nworld");
        // "\nworld" starts a new step at the newline
        assert_eq!(h.undo(&mut buf), Some(5));
        assert_eq!(buf, "hello");
        assert_eq!(h.undo(&mut buf), Some(0));
        assert_eq!(buf, "");
        assert_eq!(h.undo(&mut buf), None);
        assert_eq!(h.redo(&mut buf), Some(5));
        assert_eq!(h.redo(&mut buf), Some(11));
        assert_eq!(buf, "hello\nworld");
        assert!(!h.can_redo());
    }

    #[test]
    fn pauses_and_breaks_split_steps() {
        let t0 = Instant::now();
        let mut buf = String::new();
        let mut h = History::new(&buf);
        type_text(&mut h, &mut buf, "ab", t0);
        type_text(&mut h, &mut buf, "cd", t0 + Duration::from_secs(3));
        h.break_group();
        type_text(&mut h, &mut buf, "ef", t0 + Duration::from_secs(3));
        h.undo(&mut buf);
        assert_eq!(buf, "abcd");
        h.undo(&mut buf);
        assert_eq!(buf, "ab");
    }

    #[test]
    fn backspacing_is_grouped() {
        let t0 = Instant::now();
        let mut buf = "hello".to_string();
        let mut h = History::new(&buf);
        h.record(&buf, 5, t0); // cursor at the end
        for _ in 0..3 {
            buf.pop();
            h.record(&buf, buf.len(), t0);
        }
        assert_eq!(buf, "he");
        assert_eq!(h.undo(&mut buf), Some(5));
        assert_eq!(buf, "hello");
    }

    #[test]
    fn programmatic_replacements_are_one_step_and_redo_clears_on_new_edit() {
        let t0 = Instant::now();
        let mut buf = "see \\cite{va".to_string();
        let mut h = History::new(&buf);
        h.record(&buf, 12, t0);
        buf = "see \\cite{vaswani2017}".into();
        h.record(&buf, buf.len(), t0);
        assert_eq!(h.undo(&mut buf), Some(12));
        assert_eq!(buf, "see \\cite{va");
        assert!(h.can_redo());
        buf.push('x');
        h.record(&buf, buf.len(), t0);
        assert!(!h.can_redo(), "a new edit drops the redo branch");
    }

    #[test]
    fn unrecorded_changes_reset_instead_of_corrupting() {
        let t0 = Instant::now();
        let mut buf = "abc".to_string();
        let mut h = History::new(&buf);
        buf.push('d');
        h.record(&buf, 4, t0);
        buf = "totally different".into(); // not recorded
        assert_eq!(h.undo(&mut buf), None);
        assert_eq!(buf, "totally different");
        assert!(!h.can_undo());
    }

    #[test]
    fn history_is_bounded() {
        let t0 = Instant::now();
        let mut buf = String::new();
        let mut h = History::new(&buf);
        for i in 0..(MAX_STEPS + 50) {
            buf.push('x');
            h.break_group();
            h.record(&buf, buf.len(), t0 + Duration::from_secs(i as u64 * 10));
        }
        assert_eq!(h.undo.len(), MAX_STEPS);
    }
}
