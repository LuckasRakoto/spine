//! Multi-tab LaTeX editor: syntax highlighting, line numbers, find/replace,
//! go-to-line, comment toggling, text formatting shortcuts and inline
//! completion of citation keys, labels and environments.

use crate::highlight::CachedHighlighter;
use egui::text::{CCursor, CCursorRange};
use egui::{Key, Modifiers};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

mod bars;
mod completion;
mod figure;
mod format;
mod indent;
mod paint;
mod show;
mod text;
mod vim_keys;

use completion::{Suggestions, snippet_tab_keys};
use format::SelectionEdit;
use indent::{TAB_COLUMNS, break_long_line, indent, indent_levels};
use vim_keys::vim_keys;

pub use figure::PastedImages;
pub(crate) use completion::COMMON_ENVIRONMENTS;
pub(crate) use indent::continue_item;
pub(crate) use text::{byte_to_char, char_to_byte, count_matches, find, line_of_byte, line_start_byte, replace_all};

// ---------------------------------------------------------------------------
// Documents
// ---------------------------------------------------------------------------

pub struct Document {
    pub path: PathBuf,
    pub rel: String,
    pub text: String,
    pub dirty: bool,
    pub last_edit: Option<Instant>,
    disk_mtime: Option<SystemTime>,
    highlighter: CachedHighlighter,
    /// Selection to apply (byte range) and scroll to on the next frame.
    pending_select: Option<Range<usize>>,
    /// Current cursor (byte offset), updated each frame.
    pub cursor: usize,
    /// The selection (bytes, start ≤ end), updated while the editor has the
    /// keyboard, so it is still known after clicking elsewhere.
    pub selection: Range<usize>,
    completion_index: usize,
    completion_dismissed_at: Option<usize>,
    /// A snippet whose tab stops are being filled in.
    pub snippet: Option<crate::snippets::Session>,
    /// Undo/redo for this file.
    pub history: crate::history::History,
    /// A 1-based line to highlight briefly (after a jump from the PDF), and since when.
    pub flash: Option<(usize, Instant)>,
    /// A change the chatbot just made, shown until it is kept or undone.
    pub review: Option<Review>,
}

/// A passage the chatbot changed: where, and what it was, to show the
/// change in the editor (added words highlighted, a mark where words went)
/// and undo it.
#[derive(Clone, Debug, PartialEq)]
pub struct Review {
    /// The new passage in the text (bytes).
    pub range: Range<usize>,
    pub original: String,
    /// Added words, in the text (bytes).
    pub added: Vec<Range<usize>>,
    /// Where words were taken out, and which.
    pub removed: Vec<(usize, String)>,
}

impl Review {
    /// The change from `original` to `new`, which now starts at `start`.
    pub fn new(start: usize, original: &str, new: &str) -> Self {
        use crate::assistant::Change;
        let (mut at, mut added, mut removed) = (start, Vec::new(), Vec::new());
        for (k, t) in crate::assistant::word_diff(original, new) {
            match k {
                Change::Same => at += t.len(),
                Change::Added => {
                    added.push(at..at + t.len());
                    at += t.len();
                }
                Change::Removed => removed.push((at, t)),
            }
        }
        Review { range: start..start + new.len(), original: original.to_string(), added, removed }
    }
}

impl Document {
    pub fn load(path: &Path, rel: String) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        log::debug!("opened {} ({} bytes)", path.display(), text.len());
        Ok(Self {
            path: path.to_path_buf(),
            rel,
            text: text.replace("\r\n", "\n"),
            dirty: false,
            last_edit: None,
            disk_mtime: mtime(path),
            highlighter: CachedHighlighter::default(),
            pending_select: None,
            cursor: 0,
            selection: 0..0,
            completion_index: 0,
            completion_dismissed_at: None,
            snippet: None,
            history: crate::history::History::new(&text.replace("\r\n", "\n")),
            flash: None,
            review: None,
        })
    }

    pub fn save(&mut self) -> Result<(), String> {
        crate::fsutil::write_atomic(&self.path, self.text.as_bytes()).map_err(|e| format!("{}: {e}", self.path.display()))?;
        log::debug!("saved {} ({} bytes)", self.path.display(), self.text.len());
        self.dirty = false;
        self.disk_mtime = mtime(&self.path);
        Ok(())
    }

    pub fn is_latex(&self) -> bool {
        self.path.extension().is_some_and(|e| matches!(e.to_str(), Some("tex" | "sty" | "cls" | "ltx" | "tikz" | "bib" | "def")))
    }

    pub(crate) fn id(&self) -> egui::Id {
        egui::Id::unique(("editor-doc", &self.path))
    }

    /// Reload from disk if the file changed there and has no unsaved edits.
    pub fn reload_if_changed(&mut self) -> bool {
        let m = mtime(&self.path);
        if self.dirty || m.is_none() || m == self.disk_mtime {
            return false;
        }
        if let Ok(t) = std::fs::read_to_string(&self.path) {
            log::info!("{} changed on disk, reloaded", self.path.display());
            self.text = t.replace("\r\n", "\n");
            self.history.reset(&self.text);
            self.cursor = self.cursor.min(self.text.len());
            while !self.text.is_char_boundary(self.cursor) {
                self.cursor -= 1;
            }
            self.disk_mtime = m;
            return true;
        }
        false
    }

    pub fn select(&mut self, range: Range<usize>) {
        self.pending_select = Some(range);
    }

    pub fn goto_line(&mut self, line: usize) {
        let b = line_start_byte(&self.text, line);
        self.pending_select = Some(b..b);
    }

    pub fn cursor_line(&self) -> usize {
        line_of_byte(&self.text, self.cursor)
    }
}

fn mtime(p: &Path) -> Option<SystemTime> {
    p.metadata().and_then(|m| m.modified()).ok()
}

#[derive(Default)]
pub struct FindBar {
    pub open: bool,
    pub query: String,
    pub replacement: String,
    pub case_sensitive: bool,
    focus: bool,
}

/// Sources for inline completion.
#[derive(Default)]
pub struct Completions {
    /// (key, description)
    pub cite: Vec<(String, String)>,
    /// (label, file:line)
    pub labels: Vec<(String, String)>,
    /// LaTeX's commands, those of the imported packages and the project's own.
    pub commands: Vec<crate::packages::Command>,
    /// (environment, where it comes from); empty: the common ones.
    pub environments: Vec<(String, String)>,
    /// Known packages, for `\usepackage{…}`: (name, description).
    pub packages: Vec<(String, String)>,
}

#[derive(Default)]
pub struct EditorResponse {
    pub changed: bool,
    /// `:w` / `:wq` in vim mode: save like ⌘S.
    pub save_requested: bool,
    /// Something to tell the user (unsupported vim command, …).
    pub message: Option<String>,
    /// A LaTeX line was double-clicked: show the cursor's position in the PDF.
    pub sync_to_pdf: bool,
    /// "Add to Chatbot" was chosen in the editor's menu.
    pub add_to_assistant: bool,
    /// "Add whole file to Chatbot": the file, relative to the thesis folder.
    pub add_file_to_assistant: Option<String>,
    /// "Rename…" was chosen in the editor's menu.
    pub rename: bool,
    /// "Ask the Chatbot to…" on the selection.
    pub quick_action: Option<crate::assistant::QuickAction>,
    /// Pictures were pasted: they become figures.
    pub pasted_images: Option<PastedImages>,
}

pub struct Editor {
    pub docs: Vec<Document>,
    pub active: Option<usize>,
    pub find: FindBar,
    pub font_size: f32,
    pub wrap: bool,
    pub line_numbers: bool,
    /// Typing past the editor's width starts a new line (in .tex files).
    pub hard_wrap: bool,
    /// What Tab inserts: this many spaces, or a tab when `None`.
    pub indent_spaces: Option<usize>,
    /// Vertical lines at each level of indentation.
    pub indent_guides: bool,
    /// Tab the user asked to close while it has unsaved changes.
    pub confirm_close: Option<usize>,
    env_items: Vec<(String, String)>,
    /// Vim emulation, when enabled in the settings.
    pub vim: Option<crate::vim::Vim>,
    confirm_close_pending: Option<usize>,
    focused_last_frame: bool,
    /// The frame the editor was last shown in, and whether the keyboard was
    /// in it then: to give it back after a trip to another view.
    last_shown_frame: Option<u64>,
    focused_when_shown: bool,
    /// Caret position (char index) we last gave the text box for vim.
    vim_caret: Option<usize>,
    /// The thesis's snippets (Settings > Snippets).
    pub snippets: Vec<crate::snippets::Snippet>,
}

impl Editor {
    pub fn new(font_size: f32, wrap: bool, line_numbers: bool) -> Self {
        Self {
            docs: Vec::new(),
            active: None,
            find: FindBar::default(),
            font_size,
            wrap,
            line_numbers,
            hard_wrap: false,
            indent_spaces: None,
            indent_guides: true,
            confirm_close: None,
            vim: None,
            confirm_close_pending: None,
            focused_last_frame: false,
            last_shown_frame: None,
            focused_when_shown: false,
            vim_caret: None,
            snippets: Vec::new(),
            env_items: COMMON_ENVIRONMENTS.iter().map(|e| (e.to_string(), String::new())).collect(),
        }
    }

    /// Tab and the indentation guides as set in Settings > Editor.
    pub fn set_indent(&mut self, cfg: &crate::config::AppConfig) {
        self.indent_spaces = cfg.indent_with_spaces.then_some(cfg.indent_spaces.clamp(1, 8) as usize);
        self.indent_guides = cfg.indent_guides;
    }

    /// Turn vim emulation on or off (keeps the state while unchanged).
    pub fn set_vim(&mut self, on: bool) {
        match (on, self.vim.is_some()) {
            (true, false) => self.vim = Some(crate::vim::Vim::new()),
            (false, true) => self.vim = None,
            _ => {}
        }
    }

    /// Insert `snippet` at the cursor of the active file.
    pub fn insert_snippet(&mut self, snippet: &crate::snippets::Snippet) {
        let Some(doc) = self.active.and_then(|i| self.docs.get_mut(i)) else { return };
        let at = doc.cursor.min(doc.text.len());
        let (text, sel, session) = crate::snippets::insert(&doc.text, at..at, snippet);
        doc.text = text;
        doc.pending_select = Some(sel);
        doc.cursor = doc.pending_select.as_ref().map(|r| r.end).unwrap_or(at);
        doc.dirty = true;
        doc.last_edit = Some(Instant::now());
        track(doc, Instant::now());
        doc.snippet = session;
        if let Some(v) = self.vim.as_mut() {
            v.start_insert();
        }
    }

    /// Vim mode / pending keys, as one line (for tests).
    #[cfg(test)]
    pub fn vim_status(&self) -> Option<String> {
        self.vim.as_ref().map(|v| v.status())
    }

    pub fn active_doc(&self) -> Option<&Document> {
        self.active.and_then(|i| self.docs.get(i))
    }

    pub fn active_doc_mut(&mut self) -> Option<&mut Document> {
        self.active.and_then(|i| self.docs.get_mut(i))
    }

    pub fn find_doc(&self, path: &Path) -> Option<usize> {
        let norm = crate::fsutil::normalize(path);
        self.docs.iter().position(|d| crate::fsutil::normalize(&d.path) == norm)
    }

    pub fn open(&mut self, path: &Path, rel: String) -> Result<usize, String> {
        if let Some(i) = self.find_doc(path) {
            self.active = Some(i);
            return Ok(i);
        }
        let doc = Document::load(path, rel)?;
        self.docs.push(doc);
        let i = self.docs.len() - 1;
        self.active = Some(i);
        Ok(i)
    }

    pub fn open_at(&mut self, path: &Path, rel: String, line: usize) -> Result<(), String> {
        let i = self.open(path, rel)?;
        self.docs[i].goto_line(line);
        Ok(())
    }

    pub fn close(&mut self, idx: usize) {
        if idx >= self.docs.len() {
            return;
        }
        self.docs.remove(idx);
        self.active = match self.active {
            _ if self.docs.is_empty() => None,
            Some(a) if a > idx => Some(a - 1),
            Some(a) if a == idx => Some(idx.min(self.docs.len() - 1)),
            other => other,
        };
    }

    /// Files at or under `from` were moved to `to`: their tabs follow.
    pub fn paths_moved(&mut self, from: &Path, to: &Path, rel: impl Fn(&Path) -> String) {
        for d in &mut self.docs {
            if let Ok(rest) = d.path.strip_prefix(from) {
                let p = if rest.as_os_str().is_empty() { to.to_path_buf() } else { to.join(rest) };
                d.rel = rel(&p);
                d.path = p;
            }
        }
    }

    /// Open files at or under `path` with unsaved changes.
    pub fn unsaved_under(&self, path: &Path) -> Vec<String> {
        self.docs.iter().filter(|d| d.dirty && d.path.starts_with(path)).map(|d| d.rel.clone()).collect()
    }

    /// Close the tabs of files at or under `path`, without asking: the
    /// files are gone.
    pub fn close_under(&mut self, path: &Path) {
        for i in (0..self.docs.len()).rev() {
            if self.docs[i].path.starts_with(path) {
                self.confirm_close = None;
                self.close(i);
            }
        }
    }

    pub fn request_close(&mut self, idx: usize) {
        if self.docs.get(idx).is_some_and(|d| d.dirty) {
            self.confirm_close = Some(idx);
        } else {
            self.close(idx);
        }
    }

    pub fn any_dirty(&self) -> bool {
        self.docs.iter().any(|d| d.dirty)
    }

    /// Save all modified documents. Returns errors (if any).
    pub fn save_all(&mut self) -> Vec<String> {
        self.docs.iter_mut().filter(|d| d.dirty).filter_map(|d| d.save().err()).collect()
    }

    /// Text of an open document (unsaved edits included).
    pub fn text_of(&self, path: &Path) -> Option<&str> {
        self.find_doc(path).map(|i| self.docs[i].text.as_str())
    }

    /// Put `s` in place of the selection, or at the cursor when nothing is
    /// selected, and select it. False when no file is open.
    pub fn replace_selection(&mut self, s: &str) -> bool {
        let Some(doc) = self.active_doc_mut() else { return false };
        let len = doc.text.len();
        let mut range = doc.selection.start.min(len)..doc.selection.end.min(len);
        if range.is_empty() || !doc.text.is_char_boundary(range.start) || !doc.text.is_char_boundary(range.end) {
            let at = doc.cursor.min(len);
            range = at..at;
        }
        if !doc.text.is_char_boundary(range.start) {
            return false;
        }
        doc.text.replace_range(range.clone(), s);
        let end = range.start + s.len();
        doc.cursor = end;
        doc.selection = range.start..end;
        doc.dirty = true;
        doc.last_edit = Some(Instant::now());
        doc.pending_select = Some(range.start..end);
        true
    }

    /// Put `new` in place of the passage `old` in the active document (the
    /// occurrence nearest the selection) and select it. False when the
    /// passage isn't there (any more).
    pub fn replace_passage(&mut self, old: &str, new: &str) -> bool {
        let Some(doc) = self.active_doc_mut() else { return false };
        if old.is_empty() {
            return false;
        }
        let near = doc.selection.start;
        let Some(start) = doc.text.match_indices(old).map(|(i, _)| i).min_by_key(|i| i.abs_diff(near)) else { return false };
        doc.selection = start..start + old.len();
        if !self.replace_selection(new) {
            return false;
        }
        if let Some(doc) = self.active_doc_mut() {
            doc.review = Some(Review::new(start, old, new));
        }
        true
    }

    /// Keep the chatbot's change (stop showing it) or undo it.
    pub fn end_review(&mut self, undo: bool) {
        let Some(doc) = self.active_doc_mut() else { return };
        let Some(r) = doc.review.take() else { return };
        if undo && r.range.end <= doc.text.len() && doc.text.is_char_boundary(r.range.start) && doc.text.is_char_boundary(r.range.end) {
            doc.selection = r.range.clone();
            self.replace_selection(&r.original);
        }
    }

    /// Insert text at the active document's cursor.
    pub fn insert_at_cursor(&mut self, s: &str) {
        if let Some(doc) = self.active_doc_mut() {
            let at = doc.cursor.min(doc.text.len());
            doc.text.insert_str(at, s);
            doc.dirty = true;
            doc.last_edit = Some(Instant::now());
            doc.pending_select = Some(at + s.len()..at + s.len());
        }
    }

    pub fn reload_changed_files(&mut self) -> Vec<String> {
        self.docs.iter_mut().filter_map(|d| d.reload_if_changed().then(|| d.rel.clone())).collect()
    }
}

/// Record the latest change in the undo history and keep an active
/// snippet's tab stops in place (or end it if the change broke it).
fn track(doc: &mut Document, now: Instant) {
    if let Some(change) = doc.history.record(&doc.text, doc.cursor, now)
        && let Some(s) = &mut doc.snippet
        && !s.adjust(change.0, change.1, change.2)
    {
        doc.snippet = None;
    }
}

/// Apply undo (or redo) to `doc`.
fn undo_redo(doc: &mut Document, undo: bool, resp: &mut EditorResponse) {
    let cursor = if undo { doc.history.undo(&mut doc.text) } else { doc.history.redo(&mut doc.text) };
    doc.snippet = None;
    if let Some(c) = cursor {
        doc.cursor = c;
        doc.pending_select = Some(c..c);
        doc.dirty = true;
        doc.last_edit = Some(Instant::now());
        resp.changed = true;
    }
}

#[cfg(test)]
mod tests;
