//! The project's own words: names and terms no dictionary has, stored with
//! the project in `.spine/dictionary.json` so they go into git with it.

use crate::app::WsState;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct WordsFile {
    version: u32,
    /// An object, not a list: words added on two computers are then merged
    /// one by one when git pulls (see `json_merge`).
    words: BTreeMap<String, bool>,
}

/// Add a word to the project's words, or take it out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WordEdit {
    Add(String),
    Remove(String),
}

#[derive(Default)]
pub struct ProjectWords {
    /// As they were added.
    list: Vec<String>,
    /// In lower case, to look words up: shared with the checking thread.
    lower: Arc<HashSet<String>>,
}

impl ProjectWords {
    fn new(mut list: Vec<String>) -> Self {
        list.sort_by_key(|w| w.to_lowercase());
        let lower = list.iter().map(|w| w.to_lowercase()).collect();
        Self { list, lower: Arc::new(lower) }
    }

    pub fn path(root: &Path) -> PathBuf {
        root.join(crate::workspace::META_DIR).join("dictionary.json")
    }

    /// The project's words; none if the file doesn't exist yet.
    pub fn load(root: &Path) -> Result<Self, String> {
        let p = Self::path(root);
        match std::fs::read_to_string(&p) {
            Ok(s) => {
                let f: WordsFile = serde_json::from_str(&s).map_err(|e| format!("{}: {e}", p.display()))?;
                Ok(Self::new(f.words.into_iter().filter(|(_, on)| *on).map(|(w, _)| w).collect()))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("{}: {e}", p.display())),
        }
    }

    pub fn save(&self, root: &Path) -> Result<(), String> {
        let f = WordsFile { version: 1, words: self.list.iter().map(|w| (w.clone(), true)).collect() };
        let json = serde_json::to_string_pretty(&f).map_err(|e| e.to_string())?;
        crate::fsutil::write_atomic(&Self::path(root), json.as_bytes()).map_err(|e| e.to_string())
    }

    pub fn list(&self) -> &[String] {
        &self.list
    }

    pub fn lower(&self) -> &Arc<HashSet<String>> {
        &self.lower
    }

    /// The words after `edit`; None when it changes nothing. Upper and lower
    /// case count as the same word.
    pub fn edited(&self, edit: &WordEdit) -> Option<Self> {
        let mut list = self.list.clone();
        match edit {
            WordEdit::Add(w) => {
                let w = w.trim().replace('’', "'");
                if w.is_empty() || self.lower.contains(&w.to_lowercase()) {
                    return None;
                }
                list.push(w);
            }
            WordEdit::Remove(w) => {
                let w = w.to_lowercase();
                list.retain(|x| x.to_lowercase() != w);
                if list.len() == self.list.len() {
                    return None;
                }
            }
        }
        Some(Self::new(list))
    }
}

impl WsState {
    /// Read the project's words (when it opens, and after git changed files).
    pub fn load_dictionary(&mut self) {
        let spelling = &mut self.editor.spelling;
        // The scan keeps this up to date; the first check doesn't wait for it.
        let main = std::fs::read_to_string(self.ws.main_path()).unwrap_or_default();
        spelling.document = super::Languages::of_document(&main);
        match ProjectWords::load(&self.ws.root) {
            Ok(w) => {
                spelling.words = w;
                spelling.locked = None;
            }
            Err(e) => {
                self.toasts.error(format!("Could not read the project's dictionary: {e}"));
                spelling.locked = Some(e);
            }
        }
    }

    /// Add or remove one of the project's words, and save them.
    pub fn edit_dictionary(&mut self, edit: &WordEdit) {
        if let Some(e) = &self.editor.spelling.locked {
            self.toasts.error(format!("The project's dictionary couldn't be read, so it can't be changed: {e}"));
            return;
        }
        let Some(words) = self.editor.spelling.words.edited(edit) else { return };
        if let Err(e) = words.save(&self.ws.root) {
            self.toasts.error(format!("Could not save the project's dictionary: {e}"));
            return;
        }
        self.editor.spelling.words = words;
        // The file may have just been made.
        self.keep_tracked();
        self.toasts.info(match edit {
            WordEdit::Add(w) => format!("Added “{}” to the dictionary", w.trim()),
            WordEdit::Remove(w) => format!("Removed “{w}” from the dictionary"),
        });
    }
}
