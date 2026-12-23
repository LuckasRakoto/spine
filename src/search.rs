//! Search and replace across the project: finding the matches in every text
//! file, and which of them the user left out of the replacement.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::PathBuf;

/// Bigger files are data, not writing: they aren't searched.
const MAX_FILE: u64 = 5_000_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Query {
    pub text: String,
    pub case_sensitive: bool,
    pub whole_word: bool,
}

/// A file to search: its text when it's open in the editor (unsaved edits
/// included), else it is read from disk.
pub struct Source {
    pub path: PathBuf,
    /// Relative to the project folder.
    pub rel: String,
    pub open: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    /// In the file's text (bytes).
    pub range: Range<usize>,
    /// 1-based.
    pub line: usize,
    /// Where its line starts (byte).
    pub line_start: usize,
}

pub struct FileHits {
    pub path: PathBuf,
    pub rel: String,
    /// The text that was searched.
    pub text: String,
    pub hits: Vec<Hit>,
    /// The .bib made from the library: a replacement there would be lost.
    pub generated: bool,
}

pub struct Results {
    pub query: Query,
    /// Only files with matches.
    pub files: Vec<FileHits>,
    /// Files that couldn't be searched, with the reason.
    pub skipped: Vec<String>,
}

/// Search `sources` for `query`.
pub fn run(query: Query, sources: Vec<Source>) -> Results {
    let (mut files, mut skipped) = (Vec::new(), Vec::new());
    for Source { path, rel, open } in sources {
        let text = match open {
            Some(t) => t,
            None if path.metadata().is_ok_and(|m| m.len() > MAX_FILE) => {
                skipped.push(format!("{rel}: larger than {} MB", MAX_FILE / 1_000_000));
                continue;
            }
            None => match std::fs::read(&path).map(String::from_utf8) {
                Ok(Ok(t)) => t,
                Ok(Err(_)) => {
                    skipped.push(format!("{rel}: not UTF-8 text"));
                    continue;
                }
                Err(e) => {
                    skipped.push(format!("{rel}: {e}"));
                    continue;
                }
            },
        };
        let hits = locate(&text, matches(&text, &query));
        if !hits.is_empty() {
            let generated = crate::library::is_generated_bib(&text);
            files.push(FileHits { path, rel, text, hits, generated });
        }
    }
    Results { query, files, skipped }
}

/// The matches of `query` in `text`, in order, none overlapping.
pub fn matches(text: &str, query: &Query) -> Vec<Range<usize>> {
    if query.text.is_empty() {
        return Vec::new();
    }
    // Without case: search a lower-case copy, knowing which character of the
    // text each of its bytes comes from (some change length: İ).
    let folded = (!query.case_sensitive).then(|| {
        let (mut low, mut from) = (String::with_capacity(text.len()), Vec::with_capacity(text.len() + 1));
        for (i, c) in text.char_indices() {
            low.extend(c.to_lowercase());
            from.resize(low.len(), i);
        }
        from.push(text.len());
        (low, from)
    });
    let (hay, needle) = match &folded {
        Some((low, _)) => (low.as_str(), query.text.chars().flat_map(char::to_lowercase).collect()),
        None => (text, query.text.clone()),
    };
    // Where `at` in the searched copy is in the text, if between characters.
    let origin = |at: usize| match &folded {
        Some((_, from)) => (at == 0 || from[at - 1] != from[at]).then(|| from[at]),
        None => Some(at),
    };
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let edges = (word(query.text.chars().next()), word(query.text.chars().next_back()));
    let whole = |r: &Range<usize>| {
        let inside_word = (edges.0 && word(text[..r.start].chars().next_back())) || (edges.1 && word(text[r.end..].chars().next()));
        !inside_word
    };
    let mut found = Vec::new();
    let mut pos = 0;
    while let Some(i) = hay[pos..].find(&needle) {
        let start = pos + i;
        let end = start + needle.len();
        match (origin(start), origin(end)) {
            (Some(a), Some(b)) if !query.whole_word || whole(&(a..b)) => {
                found.push(a..b);
                pos = end;
            }
            _ => pos = start + hay[start..].chars().next().map_or(1, char::len_utf8),
        }
    }
    found
}

/// Add the lines the matches are on.
fn locate(text: &str, ranges: Vec<Range<usize>>) -> Vec<Hit> {
    let (mut line, mut line_start, mut at) = (1, 0, 0);
    ranges
        .into_iter()
        .map(|range| {
            for (i, _) in text[at..range.start].match_indices('\n') {
                line += 1;
                line_start = at + i + 1;
            }
            at = range.start;
            Hit { range, line, line_start }
        })
        .collect()
}

/// The matches left out of the replacement: for each file (relative path),
/// where they start in its text.
#[derive(Clone, Default)]
pub struct LeftOut {
    files: BTreeMap<String, (String, BTreeSet<usize>)>,
}

impl LeftOut {
    pub fn clear(&mut self) {
        self.files.clear();
    }

    pub fn contains(&self, file: &FileHits, hit: &Hit) -> bool {
        self.files.get(&file.rel).is_some_and(|(_, starts)| starts.contains(&hit.range.start))
    }

    pub fn set(&mut self, file: &FileHits, hits: &[Hit], out: bool) {
        let (_, starts) = self.files.entry(file.rel.clone()).or_insert_with(|| (file.text.clone(), BTreeSet::new()));
        for h in hits {
            if out {
                starts.insert(h.range.start);
            } else {
                starts.remove(&h.range.start);
            }
        }
        if starts.is_empty() {
            self.files.remove(&file.rel);
        }
    }

    /// The matches of `file` to replace.
    pub fn chosen<'a>(&'a self, file: &'a FileHits) -> impl Iterator<Item = &'a Hit> {
        file.hits.iter().filter(move |h| !file.generated && !self.contains(file, h))
    }

    /// Replace the chosen matches of `file` by `with`: the new text. The
    /// ones left out stay so, at their new places.
    pub fn replace(&mut self, file: &FileHits, with: &str) -> String {
        let mut text = String::with_capacity(file.text.len());
        let mut starts = BTreeSet::new();
        let mut at = 0;
        for h in &file.hits {
            text += &file.text[at..h.range.start];
            if self.contains(file, h) {
                starts.insert(text.len());
                text += &file.text[h.range.clone()];
            } else {
                text += with;
            }
            at = h.range.end;
        }
        text += &file.text[at..];
        if !starts.is_empty() {
            self.files.insert(file.rel.clone(), (text.clone(), starts));
        }
        text
    }

    /// New results: matches left out stay so when the text around them was
    /// edited, and are forgotten when they are gone.
    pub fn follow(&mut self, results: &Results) {
        self.files.retain(|rel, (text, starts)| {
            let Some(file) = results.files.iter().find(|f| f.rel == *rel) else { return false };
            if let Some(e) = crate::history::diff(text, &file.text) {
                let shifted = |&s: &usize| {
                    if s >= e.at + e.removed.len() {
                        Some(s - e.removed.len() + e.inserted.len())
                    } else {
                        (s < e.at).then_some(s)
                    }
                };
                *starts = starts.iter().filter_map(shifted).collect();
                text.clone_from(&file.text);
            }
            starts.retain(|s| file.hits.iter().any(|h| h.range.start == *s));
            !starts.is_empty()
        });
    }
}

#[cfg(test)]
mod tests;
