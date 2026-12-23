//! Spell checking in the editor: each file is checked in the background when
//! typing pauses, misspelled words are underlined, and the right-click menu
//! corrects them or changes the project's dictionary.

use super::paint::wavy_line;
use super::*;
use crate::job::Job;
use crate::spell::{Found, Languages, ProjectWords, SpellCheck, WordEdit};
use egui::text_edit::TextEditOutput;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

/// How long typing has to pause before the text is checked.
const PAUSE: Duration = Duration::from_millis(400);

/// What to check, for all files of the project.
#[derive(Default)]
pub struct Spelling {
    pub choice: SpellCheck,
    /// The languages of the main file, for [`SpellCheck::Auto`].
    pub document: Languages,
    pub words: ProjectWords,
    /// Set when the project's dictionary couldn't be read: it isn't changed
    /// then, so it isn't overwritten.
    pub locked: Option<String>,
}

/// What a file is checked against.
#[derive(Clone)]
pub(super) struct Against {
    languages: Languages,
    words: Arc<HashSet<String>>,
}

impl PartialEq for Against {
    fn eq(&self, other: &Self) -> bool {
        self.languages == other.languages && Arc::ptr_eq(&self.words, &other.words)
    }
}

impl Spelling {
    /// What to check `doc` against; None when it isn't checked (only .tex
    /// files hold prose).
    pub(super) fn checked_in(&self, doc: &Document) -> Option<Against> {
        let tex = doc.path.extension().is_some_and(|e| e == "tex" || e == "ltx");
        let languages = self.choice.languages(self.document).filter(|_| tex)?;
        Some(Against { languages, words: self.words.lower().clone() })
    }
}

/// A word found by the check, also in characters, as egui places text.
struct Mark {
    found: Found,
    chars: Range<usize>,
}

fn marks(text: &str, found: Vec<Found>) -> Vec<Mark> {
    // One pass over the text: counting from the start for each is slow.
    let (mut byte, mut char) = (0, 0);
    let mut to_char = |b: usize| {
        char += text[byte..b].chars().count();
        byte = b;
        char
    };
    found.into_iter().map(|f| Mark { chars: to_char(f.range.start)..to_char(f.range.end), found: f }).collect()
}

/// The word that was right-clicked.
struct MenuWord {
    found: Found,
    /// None: being looked up.
    corrections: Option<Vec<String>>,
    job: Option<Job<Vec<String>>>,
}

/// What was chosen in the right-click menu.
pub(super) enum Pick {
    Correct(Range<usize>, String),
    Dictionary(WordEdit),
}

/// The state of one open file.
#[derive(Default)]
pub struct DocSpelling {
    /// The text `marks` belong to.
    text: String,
    marks: Vec<Mark>,
    /// The text changed since the last check started.
    changed: Option<Instant>,
    against: Option<Against>,
    job: Option<Job<Vec<Found>>>,
    menu: Option<MenuWord>,
}

impl DocSpelling {
    /// Called each frame: keeps the marks on their words while typing, and
    /// checks the text when it is time.
    pub(super) fn update(&mut self, ctx: &egui::Context, text: &str, against: Option<Against>, now: Instant) {
        let Some(against) = against else {
            if self.against.is_some() {
                *self = Self::default();
            }
            return;
        };
        if text != self.text {
            let found = std::mem::take(&mut self.marks).into_iter().map(|m| m.found).collect();
            self.marks = marks(text, moved(found, &self.text, text));
            self.text = text.to_string();
            self.changed = Some(now);
            // Its places would be those of the old text.
            self.job = None;
        }
        if let Some(result) = self.job.as_ref().and_then(Job::poll) {
            self.job = None;
            match result {
                Ok(found) => self.marks = marks(text, found),
                Err(e) => log::error!("spell check failed: {e}"),
            }
        }
        // Another language or dictionary: check at once.
        let stale = self.against.as_ref() != Some(&against);
        let wait = self.changed.map(|t| PAUSE.saturating_sub(now.duration_since(t)));
        if stale || wait.is_some_and(|w| w.is_zero()) {
            self.changed = None;
            self.against = Some(against.clone());
            let text = self.text.clone();
            self.job = Some(Job::spawn(ctx, move || Ok(crate::spell::check(&text, against.languages, &against.words))));
        } else if let Some(wait) = wait {
            ctx.request_repaint_after(wait);
        }
    }

    /// Underline the misspelled words in view, except the one being typed
    /// (`caret` at its end).
    pub(super) fn underline(&self, ui: &egui::Ui, out: &TextEditOutput, text: &str, caret: Option<usize>) {
        if text != self.text {
            return; // typed this very frame: the marks follow in the next one
        }
        let clip = ui.clip_rect();
        let char_at = |pos: egui::Pos2| -> usize { out.galley.cursor_from_pos(pos - out.galley_pos).index.into() };
        let (first, last) = (char_at(clip.left_top()), char_at(clip.right_bottom()));
        let color = crate::theme::current(ui).error;
        let from = self.marks.partition_point(|m| m.chars.end < first);
        for m in self.marks[from..].iter().take_while(|m| m.chars.start <= last) {
            if !m.found.added && caret != Some(m.found.range.end) {
                for r in word_rects(out, &m.chars) {
                    wavy_line(ui, r, color);
                }
            }
        }
    }

    /// A right-click: remember the word under the pointer for the menu, and
    /// look for corrections in the background (French ones take a moment).
    pub(super) fn open_menu(&mut self, ui: &egui::Ui, out: &TextEditOutput, text: &str) {
        self.menu = None;
        let (Some(pos), Some(against), true) = (ui.ctx().pointer_interact_pos(), &self.against, text == self.text) else { return };
        let Some(m) = self.marks.iter().find(|m| word_rects(out, &m.chars).iter().any(|r| r.contains(pos))) else { return };
        let (word, languages) = (m.found.word.clone(), against.languages);
        let job = (!m.found.added).then(|| Job::spawn(ui.ctx(), move || Ok(crate::spell::suggest(&word, languages))));
        self.menu = Some(MenuWord { found: m.found.clone(), corrections: None, job });
    }

    /// The word's part of the right-click menu; nothing when the click
    /// wasn't on a misspelled word or one of the project's.
    pub(super) fn menu(&mut self, ui: &mut egui::Ui) -> Option<Pick> {
        let m = self.menu.as_mut()?;
        let word = &m.found.word;
        let mut pick = None;
        if m.found.added {
            if ui.button(format!("Remove “{word}” from dictionary")).clicked() {
                pick = Some(Pick::Dictionary(WordEdit::Remove(word.clone())));
            }
        } else {
            if let Some(result) = m.job.as_ref().and_then(Job::poll) {
                m.job = None;
                m.corrections = Some(result.unwrap_or_default());
            }
            match &m.corrections {
                None => {
                    ui.weak("Looking for corrections…");
                }
                Some(list) if list.is_empty() => {
                    ui.weak("No corrections found");
                }
                Some(list) => {
                    for c in list {
                        if ui.button(egui::RichText::new(c).strong()).clicked() {
                            pick = Some(Pick::Correct(m.found.range.clone(), c.clone()));
                        }
                    }
                }
            }
            ui.separator();
            if ui.button(format!("Add “{word}” to dictionary")).clicked() {
                pick = Some(Pick::Dictionary(WordEdit::Add(word.clone())));
            }
        }
        ui.separator();
        pick
    }

    /// The misspelled words, or the project's own ones, in the text.
    #[cfg(test)]
    pub fn found(&self, added: bool) -> Vec<&str> {
        self.marks.iter().filter(|m| m.found.added == added).map(|m| m.found.word.as_str()).collect()
    }
}

/// Where a word is drawn: one rectangle, or two when it is cut at the edge.
fn word_rects(out: &TextEditOutput, chars: &Range<usize>) -> Vec<egui::Rect> {
    let at = |index: usize, prefer_next_row| {
        out.galley.pos_from_cursor(CCursor { index: index.into(), prefer_next_row }).translate(out.galley_pos.to_vec2())
    };
    // At the start of a wrapped row, the word starts there and not at the
    // end of the row before.
    let (a, b) = (at(chars.start, true), at(chars.end, false));
    if (a.min.y - b.min.y).abs() < 1.0 {
        return vec![egui::Rect::from_min_max(a.left_top(), b.right_bottom())];
    }
    let (left, right) = (out.galley_pos.x, out.galley_pos.x + out.galley.rect.width());
    vec![
        egui::Rect::from_min_max(a.left_top(), egui::pos2(right, a.max.y)),
        egui::Rect::from_min_max(egui::pos2(left, b.min.y), b.right_bottom()),
    ]
}

/// The words found in `old` where they are in `new`: those after the change
/// move along, and those it touches are dropped until the next check.
fn moved(found: Vec<Found>, old: &str, new: &str) -> Vec<Found> {
    let (a, b) = (old.as_bytes(), new.as_bytes());
    // Back to the start of a character, should they differ inside one.
    let mut before = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    while !new.is_char_boundary(before) {
        before -= 1;
    }
    let most = a.len().min(b.len()) - before;
    let after = a.iter().rev().zip(b.iter().rev()).take(most).take_while(|(x, y)| x == y).count();
    let (old_end, new_end) = (a.len() - after, b.len() - after);
    found
        .into_iter()
        .filter_map(|mut f| {
            if f.range.end < before || (f.range.end == before && !new[before..].starts_with(char::is_alphanumeric)) {
                Some(f)
            } else if f.range.start >= old_end {
                f.range = f.range.start - old_end + new_end..f.range.end - old_end + new_end;
                Some(f)
            } else {
                None
            }
        })
        .collect()
}

/// Put `word` in place of the one at `range`, with the caret after it.
pub(super) fn correct(doc: &mut Document, range: Range<usize>, word: &str) {
    let Some(old) = doc.text.get(range.clone()) else { return };
    // Keep the apostrophe the text uses.
    let word = if old.contains('’') { word.replace('\'', "’") } else { word.to_string() };
    doc.text.replace_range(range.clone(), &word);
    doc.cursor = range.start + word.len();
    doc.selection = doc.cursor..doc.cursor;
    doc.pending_select = Some(doc.cursor..doc.cursor);
    doc.dirty = true;
    doc.last_edit = Some(Instant::now());
    // As when typing: the places of the chatbot's change would shift.
    doc.review = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str, words: &[&str]) -> Vec<Found> {
        words
            .iter()
            .map(|w| {
                let at = text.find(w).unwrap();
                Found { range: at..at + w.len(), word: w.to_string(), added: false }
            })
            .collect()
    }

    /// The words still marked after the text changed, checked against it.
    fn after(old: &str, words: &[&str], new: &str) -> Vec<String> {
        moved(found(old, words), old, new)
            .into_iter()
            .map(|f| {
                assert_eq!(&new[f.range.clone()], f.word);
                f.word
            })
            .collect()
    }

    #[test]
    fn marks_follow_their_words_while_typing() {
        let old = "éa wrogn b mistke c";
        assert_eq!(after(old, &["wrogn", "mistke"], "éa wrogn b and mistke c"), ["wrogn", "mistke"]);
        assert_eq!(after(old, &["wrogn", "mistke"], "wrogn b mistke c"), ["wrogn", "mistke"]);
        // A word being changed loses its mark, also when letters are added at its end.
        assert_eq!(after(old, &["wrogn", "mistke"], "éa wrong b mistke c"), ["mistke"]);
        assert_eq!(after(old, &["wrogn", "mistke"], "éa wrogns b mistke c"), ["mistke"]);
        assert_eq!(after(old, &["wrogn", "mistke"], "éa wrogn, b mistke c"), ["wrogn", "mistke"]);
        assert!(after(old, &["wrogn", "mistke"], "").is_empty());
        // A change inside a character doesn't cut it.
        assert_eq!(after("wrogn é", &["wrogn"], "wrogn è"), ["wrogn"]);
        assert_eq!(after("wrogné", &["wrogn"], "wrognè"), Vec::<String>::new());
    }

    #[test]
    fn marks_count_characters() {
        let text = "été wrogn là mistke";
        let m = marks(text, found(text, &["wrogn", "mistke"]));
        assert_eq!(m.iter().map(|m| m.chars.clone()).collect::<Vec<_>>(), [4..9, 13..19]);
    }
}
