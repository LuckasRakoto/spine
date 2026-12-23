//! Searching inside the library's papers. The text of every attached PDF is
//! read on background threads the first time it's needed, and kept in a file
//! next to the preferences (not in the project: it can be made again, and it
//! would only weigh on git). Later searches read only new or changed PDFs.

use crate::pdfview::{fold, next_match, normalize};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

mod read;

/// How long one frame may spend searching; the rest waits for the next.
const FRAME_BUDGET: Duration = Duration::from_millis(8);
/// Matches kept per paper. More are only counted.
const MAX_HITS: usize = 100;
/// Characters shown before and after a match.
const BEFORE: usize = 32;
const AFTER: usize = 110;

/// Tells whether a PDF changed since its text was read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Stamp {
    bytes: u64,
    /// Nanoseconds since 1970.
    modified: u64,
}

/// The text of one PDF, page by page, with `\n` between lines.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct PaperText {
    /// `None` when the file couldn't be read: tried again next time.
    stamp: Option<Stamp>,
    pages: Vec<String>,
}

/// A passage around a match, on one line.
#[derive(Debug, Clone, PartialEq)]
pub struct Snippet {
    pub before: String,
    pub found: String,
    pub after: String,
}

/// One match in a PDF's text.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub page: usize,
    /// Which match on the page it is.
    pub nth: usize,
    pub snippet: Snippet,
}

/// The matches in one PDF, in reading order.
#[derive(Debug, Default, PartialEq)]
pub struct Hits {
    /// The first [`MAX_HITS`].
    pub list: Vec<Hit>,
    pub total: usize,
}

/// The text of the library's PDFs and what the last query found in it. PDFs
/// go by their path in the project.
#[derive(Default)]
pub struct PaperIndex {
    texts: HashMap<String, Arc<PaperText>>,
    /// The PDFs the texts were last read for.
    pdfs: Option<Vec<String>>,
    reading: Option<Receiver<(String, Arc<PaperText>)>>,
    query: Vec<char>,
    found: HashMap<String, Hits>,
}

/// Where the text of the project at `root` is kept, next to `config`.
pub fn cache_file(config: &Path, root: &Path) -> PathBuf {
    use sha2::{Digest, Sha256};
    let name: String = Sha256::digest(root.to_string_lossy().as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect();
    config.with_file_name("paper-text").join(format!("{name}.json"))
}

impl PaperIndex {
    /// Look at the files again, in case a PDF changed on disk.
    pub fn refresh(&mut self) {
        self.pdfs = None;
    }

    /// Takes in what was read since the last frame, and starts reading when
    /// `pdfs` aren't the ones read last.
    pub fn poll(&mut self, ctx: &egui::Context, root: &Path, cache: &Path, pdfs: Vec<String>) {
        if self.pdfs.as_ref() != Some(&pdfs) {
            // Dropping the previous receiver stops its threads.
            self.reading = Some(read::start(ctx, root, cache, &pdfs, self.texts.clone()));
            self.pdfs = Some(pdfs);
        }
        let Some(rx) = &self.reading else { return };
        loop {
            match rx.try_recv() {
                Ok((pdf, text)) => {
                    self.found.remove(&pdf);
                    self.texts.insert(pdf, text);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.reading = None;
                    break;
                }
            }
        }
    }

    /// While PDFs are being read: how many are done, and of how many.
    pub fn reading(&self) -> Option<(usize, usize)> {
        self.reading.as_ref()?;
        let pdfs = self.pdfs.as_deref().unwrap_or_default();
        Some((pdfs.iter().filter(|p| self.texts.contains_key(*p)).count(), pdfs.len()))
    }

    /// Searches `pdfs` for `query`, for as long as a frame allows. Returns
    /// whether all that has been read is searched.
    pub fn search<'a>(&mut self, query: &str, pdfs: impl Iterator<Item = &'a str>) -> bool {
        let query = normalize(query, false);
        if query != self.query {
            self.query = query;
            self.found.clear();
        }
        let start = Instant::now();
        for pdf in pdfs {
            if self.found.contains_key(pdf) {
                continue;
            }
            let Some(text) = self.texts.get(pdf) else { continue };
            if start.elapsed() > FRAME_BUDGET {
                return false;
            }
            self.found.insert(pdf.to_string(), find(text, &self.query));
        }
        true
    }

    /// What the last search found in a PDF.
    pub fn hits(&self, pdf: &str) -> Option<&Hits> {
        self.found.get(pdf)
    }

    /// Read, but there was no text in it: scanned pages, or a broken file.
    pub fn has_no_text(&self, pdf: &str) -> bool {
        self.texts.get(pdf).is_some_and(|t| t.pages.iter().all(|p| p.trim().is_empty()))
    }
}

fn find(text: &PaperText, query: &[char]) -> Hits {
    let mut hits = Hits::default();
    let (mut chars, mut folded) = (Vec::new(), Vec::new());
    for (page, text) in text.pages.iter().enumerate() {
        chars.clear();
        chars.extend(text.chars());
        folded.clear();
        folded.extend(chars.iter().map(|&c| fold(c, false)));
        let (mut from, mut nth) = (0, 0);
        while let Some(m) = next_match(&folded, query, from) {
            from = m.end;
            if hits.list.len() < MAX_HITS {
                hits.list.push(Hit { page, nth, snippet: snippet(&chars, m) });
            }
            hits.total += 1;
            nth += 1;
        }
    }
    hits
}

/// The first match of `query` in a comment or a post-it.
pub fn find_in_note(note: &str, query: &str) -> Option<Snippet> {
    let chars: Vec<char> = note.split_whitespace().collect::<Vec<_>>().join(" ").chars().collect();
    let folded: Vec<char> = chars.iter().map(|&c| fold(c, false)).collect();
    next_match(&folded, &normalize(query, false), 0).map(|m| snippet(&chars, m))
}

/// The passage around `m`, from and to a whole word.
fn snippet(chars: &[char], m: std::ops::Range<usize>) -> Snippet {
    let mut start = m.start.saturating_sub(BEFORE);
    if start > 0 {
        start = (start..m.start).find(|&i| chars[i - 1].is_whitespace()).unwrap_or(start);
    }
    let mut end = (m.end + AFTER).min(chars.len());
    if end < chars.len() {
        end = (m.end..end).rev().find(|&i| chars[i].is_whitespace()).unwrap_or(end);
    }
    let one_line = |part: &[char]| {
        let mut out = String::new();
        for &c in part {
            // A word broken over two lines stays in one piece.
            if c == '\n' && out.ends_with('-') {
                continue;
            }
            out.push(if c.is_whitespace() { ' ' } else { c });
        }
        out
    };
    let dots = |cut: bool| if cut { "…" } else { "" };
    Snippet {
        before: format!("{}{}", dots(start > 0), one_line(&chars[start..m.start])),
        found: one_line(&chars[m.clone()]),
        after: format!("{}{}", one_line(&chars[m.end..end]), dots(end < chars.len())),
    }
}

#[cfg(test)]
mod tests;
