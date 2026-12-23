//! Spell checking of LaTeX prose in English and French, offline: the
//! dictionaries are built into the app. [`prose`] finds the words, this
//! module looks them up, and [`words`] keeps the ones a project adds.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::ops::Range;
use std::sync::OnceLock;

mod prose;
#[cfg(test)]
mod tests;
mod words;

pub use words::{ProjectWords, WordEdit};

use prose::Letter;

/// The project's choice, in Settings > Project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SpellCheck {
    /// The languages the document loads (babel or polyglossia), else English.
    #[default]
    Auto,
    English,
    French,
    /// A word is right when either language has it.
    Both,
    Off,
}

impl SpellCheck {
    pub const ALL: [SpellCheck; 5] = [SpellCheck::Auto, SpellCheck::English, SpellCheck::French, SpellCheck::Both, SpellCheck::Off];

    pub fn label(self) -> &'static str {
        match self {
            SpellCheck::Auto => "Same as the document",
            SpellCheck::English => "English",
            SpellCheck::French => "French",
            SpellCheck::Both => "English and French",
            SpellCheck::Off => "Off",
        }
    }

    /// What to check in, given the languages of the document; None: nothing.
    pub fn languages(self, document: Languages) -> Option<Languages> {
        match self {
            SpellCheck::Auto => Some(document),
            SpellCheck::English => Some(Languages { english: true, french: false }),
            SpellCheck::French => Some(Languages { english: false, french: true }),
            SpellCheck::Both => Some(Languages { english: true, french: true }),
            SpellCheck::Off => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Languages {
    pub english: bool,
    pub french: bool,
}

impl Default for Languages {
    fn default() -> Self {
        Self { english: true, french: false }
    }
}

impl Languages {
    /// The languages a main file loads: options of babel or of the document
    /// class, and polyglossia's commands. English when it names neither.
    pub fn of_document(text: &str) -> Self {
        let (mut english, mut french) = (false, false);
        for line in text.lines().map(crate::texscan::strip_comment) {
            if line.contains("\\begin{document}") {
                break;
            }
            let language = ["\\documentclass", "setdefaultlanguage", "setmainlanguage", "setotherlanguage"].iter().any(|c| line.contains(c));
            if !language && !(line.contains("\\usepackage") && line.contains("babel")) {
                continue;
            }
            for word in line.split(|c: char| !c.is_ascii_alphanumeric()) {
                match word {
                    "english" | "american" | "british" | "canadian" | "australian" | "UKenglish" | "USenglish" => english = true,
                    "french" | "francais" | "frenchb" | "acadian" | "canadien" => french = true,
                    _ => {}
                }
            }
        }
        if english || french { Self { english, french } } else { Self::default() }
    }

    pub fn label(self) -> &'static str {
        match (self.english, self.french) {
            (true, true) => "English and French",
            (false, true) => "French",
            _ => "English",
        }
    }

    fn dictionaries(self) -> impl Iterator<Item = &'static spellbook::Dictionary> {
        [self.english.then(english), self.french.then(french)].into_iter().flatten()
    }

    fn accept(self, word: &str) -> bool {
        self.dictionaries().any(|d| d.check(word))
    }
}

/// A dictionary built into the app, unpacked the first time it is used
/// (which takes a moment: only ask for one on a background thread).
fn load(aff: &[u8], dic: &[u8]) -> spellbook::Dictionary {
    let unpack = |gz: &[u8]| {
        let mut s = String::new();
        flate2::read::GzDecoder::new(gz).read_to_string(&mut s).expect("bundled dictionary");
        s
    };
    spellbook::Dictionary::new(&unpack(aff), &unpack(dic)).expect("bundled dictionary")
}

/// American and British spellings (see scripts/dictionaries/build.py).
fn english() -> &'static spellbook::Dictionary {
    static D: OnceLock<spellbook::Dictionary> = OnceLock::new();
    D.get_or_init(|| load(include_bytes!("../assets/dictionaries/en.aff.gz"), include_bytes!("../assets/dictionaries/en.dic.gz")))
}

fn french() -> &'static spellbook::Dictionary {
    static D: OnceLock<spellbook::Dictionary> = OnceLock::new();
    D.get_or_init(|| load(include_bytes!("../assets/dictionaries/fr.aff.gz"), include_bytes!("../assets/dictionaries/fr.dic.gz")))
}

/// A word worth pointing out in a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// Where it is written (bytes).
    pub range: Range<usize>,
    /// The word as read, with its accents: `\'etude` is `étude`.
    pub word: String,
    /// It is one of the project's own words, not a mistake.
    pub added: bool,
}

/// The misspelled words of a LaTeX text, and the project's own words in it.
/// `words` are the project's, in lower case.
pub fn check(text: &str, languages: Languages, words: &HashSet<String>) -> Vec<Found> {
    let mut judge = Judge { languages, words, seen: HashMap::new() };
    let mut out = Vec::new();
    for w in prose::words(text) {
        let s = spelled(&w);
        // Most words come back many times: look each one up once.
        let verdicts = match judge.seen.get(&s) {
            Some(v) => v.clone(),
            None => {
                let mut v = Vec::new();
                judge.look_up(&w, 0, &mut v);
                judge.seen.insert(s, v.clone());
                v
            }
        };
        for (part, added) in verdicts {
            let letters = &w[part];
            out.push(Found { range: letters[0].at.start..letters[letters.len() - 1].at.end, word: spelled(letters), added });
        }
    }
    out
}

/// Corrections for a misspelled word, best first.
pub fn suggest(word: &str, languages: Languages) -> Vec<String> {
    const MOST: usize = 5;
    let lists: Vec<Vec<String>> = languages
        .dictionaries()
        .map(|d| {
            let mut v = Vec::new();
            d.suggest(word, &mut v);
            v
        })
        .collect();
    // Each dictionary's best first; with two, those closest to the word.
    let mut out: Vec<String> = Vec::new();
    for i in 0..MOST {
        for s in lists.iter().filter_map(|l| l.get(i)) {
            if !out.contains(s) {
                out.push(s.clone());
            }
        }
    }
    // A word cut in two ("re sluts") is rarely what was meant: last.
    let cut = |s: &str| [' ', '-'].iter().any(|c| s.contains(*c) && !word.contains(*c));
    out.sort_by_key(|s| (cut(s), if lists.len() > 1 { distance(word, s) } else { 0 }));
    out.truncate(MOST);
    out
}

/// How many letters to add, remove or change to go from `a` to `b`.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diagonal = std::mem::replace(&mut row[0], i + 1);
        for (j, cb) in b.iter().enumerate() {
            let change = diagonal + usize::from(ca != *cb);
            diagonal = row[j + 1];
            row[j + 1] = change.min(diagonal + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}

fn spelled(letters: &[Letter]) -> String {
    letters.iter().map(|l| l.c).collect()
}

/// What French puts before an apostrophe: l'équation, qu'il, jusqu'ici.
const ELISIONS: &[&str] = &["l", "d", "j", "m", "t", "s", "n", "c", "qu", "jusqu", "lorsqu", "puisqu", "quoiqu", "presqu"];

struct Judge<'a> {
    languages: Languages,
    words: &'a HashSet<String>,
    /// Words already looked up: the parts to point out, and whether each is
    /// one of the project's words.
    seen: HashMap<String, Vec<(Range<usize>, bool)>>,
}

impl Judge<'_> {
    /// Add the parts of `letters` to point out to `out`; `offset` is where
    /// `letters` starts in the whole word.
    fn look_up(&mut self, letters: &[Letter], offset: usize, out: &mut Vec<(Range<usize>, bool)>) {
        let word = spelled(letters);
        let all = offset..offset + letters.len();
        if self.words.contains(&word.to_lowercase()) {
            out.push((all, true));
            return;
        }
        if letters.len() < 2 || is_name_or_code(&word) || self.languages.accept(&word) {
            return;
        }
        // well-knwon: only the wrong part.
        if letters.iter().any(|l| l.c == '-') {
            let mut start = 0;
            for part in letters.split(|l| l.c == '-') {
                self.look_up(part, offset + start, out);
                start += part.len() + 1;
            }
            return;
        }
        // l'Occitanie, Vaswani's: what matters is the word itself.
        if let Some(i) = letters.iter().position(|l| l.c == '\'') {
            let (before, after) = (spelled(&letters[..i]).to_lowercase(), &letters[i + 1..]);
            let part = if self.languages.french && ELISIONS.contains(&before.as_str()) {
                Some((after, i + 1))
            } else if self.languages.english && spelled(after).eq_ignore_ascii_case("s") {
                Some((&letters[..i], 0))
            } else {
                None
            };
            if let Some((part, start)) = part {
                let n = out.len();
                self.look_up(part, offset + start, out);
                // The word exists but doesn't go with this (l'maison).
                if out.len() == n && start > 0 && !(self.languages.english && english().check(&spelled(part))) {
                    out.push((all, false));
                }
                return;
            }
        }
        out.push((all, false));
    }
}

/// Acronyms and names written with capitals inside (NLP, LaTeX, PhD) are
/// left alone: no dictionary has them.
fn is_name_or_code(word: &str) -> bool {
    word.split(['-', '\'']).any(|part| part.chars().skip(1).any(char::is_uppercase))
}
