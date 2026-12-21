//! Multi-tab LaTeX editor: syntax highlighting, line numbers, find/replace,
//! go-to-line, comment toggling and inline completion of citation keys,
//! labels and environments.

use crate::highlight::CachedHighlighter;
use egui::text::{CCursor, CCursorRange};
use egui::{Key, Modifiers};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

// ---------------------------------------------------------------------------
// Pure text helpers
// ---------------------------------------------------------------------------

pub fn char_to_byte(text: &str, char_idx: usize) -> usize {
    text.char_indices().nth(char_idx).map(|(b, _)| b).unwrap_or(text.len())
}

pub fn byte_to_char(text: &str, byte_idx: usize) -> usize {
    text[..byte_idx.min(text.len())].chars().count()
}

/// Byte offset of the start of 1-based `line` (clamped to the end).
pub fn line_start_byte(text: &str, line: usize) -> usize {
    if line <= 1 {
        return 0;
    }
    let mut n = 1;
    for (i, b) in text.bytes().enumerate() {
        if b == b'\n' {
            n += 1;
            if n == line {
                return i + 1;
            }
        }
    }
    text.len()
}

/// 1-based line of a byte offset.
pub fn line_of_byte(text: &str, byte: usize) -> usize {
    text.as_bytes()[..byte.min(text.len())].iter().filter(|&&b| b == b'\n').count() + 1
}

/// Find the next (or previous) match of `query` starting at byte `from`.
/// Wraps around the document.
pub fn find(text: &str, query: &str, from: usize, case_sensitive: bool, backwards: bool) -> Option<Range<usize>> {
    if query.is_empty() {
        return None;
    }
    let (hay, needle) = if case_sensitive {
        (text.to_string(), query.to_string())
    } else {
        (text.to_lowercase(), query.to_lowercase())
    };
    // Lower-casing can change byte lengths for some scripts; fall back to exact search then.
    let (hay, needle) = if hay.len() == text.len() { (hay, needle) } else { (text.to_string(), query.to_string()) };
    let from = from.min(hay.len());
    let found = if backwards {
        hay[..from].rfind(&needle).or_else(|| hay.rfind(&needle))
    } else {
        hay[from..].find(&needle).map(|i| i + from).or_else(|| hay.find(&needle))
    }?;
    Some(found..found + needle.len())
}

pub fn count_matches(text: &str, query: &str, case_sensitive: bool) -> usize {
    if query.is_empty() {
        return 0;
    }
    if case_sensitive { text.matches(query).count() } else { text.to_lowercase().matches(&query.to_lowercase()).count() }
}

pub fn replace_all(text: &str, query: &str, replacement: &str, case_sensitive: bool) -> (String, usize) {
    if query.is_empty() {
        return (text.to_string(), 0);
    }
    let mut out = String::with_capacity(text.len());
    let mut count = 0;
    let mut pos = 0;
    // Searching from offset 0 of the remaining slice never wraps around.
    while let Some(r) = find(&text[pos..], query, 0, case_sensitive, false) {
        out.push_str(&text[pos..pos + r.start]);
        out.push_str(replacement);
        pos += r.end;
        count += 1;
        if pos >= text.len() {
            break;
        }
    }
    out.push_str(&text[pos..]);
    (out, count)
}

/// Toggle `% ` comments on all lines touched by the byte range.
/// Returns the new text and the new byte range covering the same lines.
pub fn toggle_comment(text: &str, sel: Range<usize>) -> (String, Range<usize>) {
    let start = text[..sel.start.min(text.len())].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let mut end = sel.end.max(sel.start).min(text.len());
    if end > start && text.as_bytes().get(end - 1) == Some(&b'\n') && end > sel.start {
        end -= 1;
    }
    let end = text[end..].find('\n').map(|i| i + end).unwrap_or(text.len());
    let block = &text[start..end];
    let lines: Vec<&str> = block.split('\n').collect();
    let all_commented = lines.iter().filter(|l| !l.trim().is_empty()).all(|l| l.trim_start().starts_with('%'));
    let new_lines: Vec<String> = lines
        .iter()
        .map(|l| {
            if l.trim().is_empty() {
                l.to_string()
            } else if all_commented {
                let indent = l.len() - l.trim_start().len();
                let rest = &l[indent..];
                let rest = rest.strip_prefix("% ").or_else(|| rest.strip_prefix('%')).unwrap_or(rest);
                format!("{}{}", &l[..indent], rest)
            } else {
                format!("% {l}")
            }
        })
        .collect();
    let new_block = new_lines.join("\n");
    let mut out = String::with_capacity(text.len() + lines.len() * 2);
    out.push_str(&text[..start]);
    out.push_str(&new_block);
    out.push_str(&text[end..]);
    (out, start..start + new_block.len())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionKind {
    Cite,
    Ref,
    Environment,
    /// `\usepackage{…`
    Package,
}

/// If the cursor is inside `\cite{…`, `\ref{…` or `\begin{…`, return the kind,
/// the byte where the current key starts and the typed prefix.
pub fn completion_context(text: &str, cursor: usize) -> Option<(CompletionKind, usize, String)> {
    let cursor = cursor.min(text.len());
    let line_start = text[..cursor].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let before = &text[line_start..cursor];
    let brace = before.rfind('{')?;
    let inside = &before[brace + 1..];
    if inside.contains('}') {
        return None;
    }
    // Walk back over optional [..] arguments and a star to the command name.
    let mut head = before[..brace].trim_end();
    while head.ends_with(']') {
        let open = head.rfind('[')?;
        head = head[..open].trim_end();
    }
    head = head.strip_suffix('*').unwrap_or(head);
    let name_start = head.rfind('\\')?;
    let name = &head[name_start + 1..];
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let lower = name.to_ascii_lowercase();
    let kind = if name == "usepackage" || name == "RequirePackage" {
        CompletionKind::Package
    } else if lower.contains("cite") {
        CompletionKind::Cite
    } else if lower.ends_with("ref") {
        CompletionKind::Ref
    } else if name == "begin" || name == "end" {
        CompletionKind::Environment
    } else {
        return None;
    };
    let key_start_in_inside = if matches!(kind, CompletionKind::Cite | CompletionKind::Package) { inside.rfind(',').map(|i| i + 1).unwrap_or(0) } else { 0 };
    let raw = &inside[key_start_in_inside..];
    let trimmed = raw.trim_start();
    let start = line_start + brace + 1 + key_start_in_inside + (raw.len() - trimmed.len());
    Some((kind, start, trimmed.to_string()))
}

/// Replace the typed `prefix` (starting at byte `start`) with `key`, closing
/// the brace if needed; `\begin{env}` also gets a matching `\end{env}`.
/// Returns the new text and the cursor position.
pub fn apply_completion(text: &str, kind: CompletionKind, start: usize, prefix: &str, key: &str) -> (String, usize) {
    let end = (start + prefix.len()).min(text.len());
    let next = text[end..].chars().next();
    let mut insert = key.to_string();
    let close = next != Some('}') && next != Some(',');
    if close {
        insert.push('}');
    }
    let mut out = String::with_capacity(text.len() + insert.len() + 16);
    out.push_str(&text[..start]);
    out.push_str(&insert);
    let mut cursor = start + insert.len();
    if kind == CompletionKind::Environment && text[..start].ends_with("\\begin{") && close {
        let line_start = text[..start].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let indent: String = text[line_start..start].chars().take_while(|c| c.is_whitespace()).collect();
        out.push_str(&format!("\n{indent}  \n{indent}\\end{{{key}}}"));
        cursor += 1 + indent.len() + 2;
    }
    out.push_str(&text[end..]);
    (out, cursor)
}

/// A command being typed: `\fr` right before the cursor (not inside a word,
/// not escaped as in `\\fr`, not in a comment). Returns the byte of its
/// backslash and what was typed, backslash included.
pub fn command_context(text: &str, cursor: usize) -> Option<(usize, String)> {
    let cursor = cursor.min(text.len());
    if text[cursor..].chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let before = &text[..cursor];
    let letters = before.bytes().rev().take_while(|b| b.is_ascii_alphabetic()).count();
    let start = cursor - letters;
    if letters == 0 || !before[..start].ends_with('\\') {
        return None;
    }
    // An even run of backslashes is `\\` (a line break) and then letters.
    let slashes = before[..start].bytes().rev().take_while(|&b| b == b'\\').count();
    if slashes % 2 == 0 {
        return None;
    }
    let line_start = before.rfind('\n').map(|i| i + 1).unwrap_or(0);
    let line = &before[line_start..];
    if crate::texscan::strip_comment(line).len() < line.len() {
        return None;
    }
    Some((start - 1, before[start - 1..].to_string()))
}

/// Commands starting with `typed` (`\fr`), as (signature, detail), those
/// that match its case first. None when `typed` is already a whole command
/// name, so Enter after `\alpha` is just a new line.
pub fn command_candidates<'a>(commands: &'a [crate::packages::Command], typed: &str, limit: usize) -> Vec<&'a crate::packages::Command> {
    if commands.iter().any(|c| c.name == typed) {
        return Vec::new();
    }
    let lower = typed.to_lowercase();
    let mut exact: Vec<&crate::packages::Command> = Vec::new();
    let mut other: Vec<&crate::packages::Command> = Vec::new();
    for c in commands {
        if c.name.starts_with(typed) {
            exact.push(c);
        } else if c.name.to_lowercase().starts_with(&lower) {
            other.push(c);
        }
    }
    exact.sort_by_key(|c| c.name.len());
    exact.extend(other);
    exact.truncate(limit);
    exact
}

pub const COMMON_ENVIRONMENTS: &[&str] = &[
    "figure", "table", "equation", "equation*", "align", "align*", "itemize", "enumerate", "description", "tabular",
    "center", "abstract", "quote", "verbatim", "minipage", "theorem", "lemma", "proof", "definition", "subfigure",
];

/// Filter completion candidates: prefix matches first, then substring matches.
pub fn filter_candidates<'a>(items: &'a [(String, String)], prefix: &str, limit: usize) -> Vec<&'a (String, String)> {
    let p = prefix.to_lowercase();
    let mut starts: Vec<&(String, String)> = Vec::new();
    let mut contains: Vec<&(String, String)> = Vec::new();
    for it in items {
        let k = it.0.to_lowercase();
        if k.starts_with(&p) {
            starts.push(it);
        } else if k.contains(&p) || it.1.to_lowercase().contains(&p) {
            contains.push(it);
        }
    }
    starts.extend(contains);
    starts.truncate(limit);
    starts
}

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
    /// "Ask the Chatbot to…" on the selection.
    pub quick_action: Option<crate::assistant::QuickAction>,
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

    fn tabs(&mut self, ui: &mut egui::Ui) {
        let mut activate = None;
        let mut close = None;
        egui::ScrollArea::horizontal().id_salt("editor-tabs").show(ui, |ui| {
            ui.horizontal(|ui| {
                for (i, d) in self.docs.iter().enumerate() {
                    let name = Path::new(&d.rel).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let label = if d.dirty { format!("• {name}") } else { name };
                    let selected = self.active == Some(i);
                    ui.scope(|ui| {
                        let r = ui.selectable_label(selected, label).on_hover_text(&d.rel);
                        if r.clicked() {
                            activate = Some(i);
                        }
                        if r.middle_clicked() {
                            close = Some(i);
                        }
                        if ui.small_button("×").on_hover_text(crate::keymap::hint(ui.ctx(), "Close", crate::keymap::Command::CloseTab)).clicked() {
                            close = Some(i);
                        }
                    });
                    ui.separator();
                }
            });
        });
        if let Some(i) = activate {
            self.active = Some(i);
        }
        if let Some(i) = close {
            self.request_close(i);
        }
    }

    /// Keep or Undo the chatbot's change, while it is shown in the text.
    fn review_bar(&mut self, ui: &mut egui::Ui) {
        let Some(r) = self.active_doc().and_then(|d| d.review.as_ref()) else { return };
        let p = crate::theme::current(ui);
        let what = match (r.added.len(), r.removed.len()) {
            (0, _) => "red marks: words taken out",
            (_, 0) => "green: added",
            _ => "green: added, red marks: taken out",
        };
        let mut end = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("Chatbot change").strong().color(p.success)).on_hover_text(what);
            if ui.small_button("Keep").on_hover_text("Keep the change and stop showing it").clicked() {
                end = Some(false);
            }
            if ui.small_button("Undo").on_hover_text("Put the passage back as it was").clicked() {
                end = Some(true);
            }
            ui.weak(egui::RichText::new(what).small());
        });
        if let Some(undo) = end {
            self.end_review(undo);
        }
    }

    fn find_bar(&mut self, ui: &mut egui::Ui) {
        let Some(idx) = self.active else { return };
        let mut select = None;
        let mut close = false;
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut self.find.query).hint_text("Find").desired_width(180.0));
            if self.find.focus {
                r.request_focus();
                self.find.focus = false;
            }
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let shift = ui.input(|i| i.modifiers.shift);
            let doc = &self.docs[idx];
            let n = count_matches(&doc.text, &self.find.query, self.find.case_sensitive);
            ui.weak(format!("{n} found"));
            if ui.button("⏶").on_hover_text(crate::keymap::hint(ui.ctx(), "Previous", crate::keymap::Command::FindPrevious)).clicked() || (enter && shift) {
                select = find(&doc.text, &self.find.query, doc.cursor.saturating_sub(1), self.find.case_sensitive, true);
            }
            if ui.button("⏷").on_hover_text(crate::keymap::hint(ui.ctx(), "Next (Enter)", crate::keymap::Command::FindNext)).clicked() || (enter && !shift) {
                select = find(&doc.text, &self.find.query, doc.cursor, self.find.case_sensitive, false);
            }
            if enter {
                r.request_focus();
            }
            ui.toggle_value(&mut self.find.case_sensitive, "Aa").on_hover_text("Match case");
            ui.separator();
            ui.add(egui::TextEdit::singleline(&mut self.find.replacement).hint_text("Replace").desired_width(140.0));
            if ui.button("Replace").clicked() {
                let doc = &mut self.docs[idx];
                if let Some(r) = find(&doc.text, &self.find.query, doc.cursor.saturating_sub(self.find.query.len()), self.find.case_sensitive, false) {
                    doc.text.replace_range(r.clone(), &self.find.replacement);
                    doc.dirty = true;
                    doc.last_edit = Some(Instant::now());
                    let end = r.start + self.find.replacement.len();
                    select = find(&doc.text, &self.find.query, end, self.find.case_sensitive, false).or(Some(end..end));
                }
            }
            if ui.button("All").on_hover_text("Replace all").clicked() {
                let doc = &mut self.docs[idx];
                let (t, n) = replace_all(&doc.text, &self.find.query, &self.find.replacement, self.find.case_sensitive);
                if n > 0 {
                    doc.text = t;
                    doc.dirty = true;
                    doc.last_edit = Some(Instant::now());
                }
            }
            if ui.button("✖").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                close = true;
            }
        });
        if let Some(r) = select {
            self.docs[idx].select(r);
        }
        if close {
            self.find.open = false;
        }
    }

    pub fn open_find(&mut self) {
        self.find.open = true;
        self.find.focus = true;
        // Pre-fill with the current selection-free word? keep the last query.
    }

    pub fn find_next(&mut self, backwards: bool) {
        let q = self.find.query.clone();
        let cs = self.find.case_sensitive;
        if let Some(doc) = self.active_doc_mut() {
            let from = if backwards { doc.cursor.saturating_sub(1) } else { doc.cursor };
            if let Some(r) = find(&doc.text, &q, from, cs, backwards) {
                doc.select(r);
            }
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, dark: bool, completions: &Completions) -> EditorResponse {
        let mut resp = EditorResponse::default();
        if self.docs.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.weak("Open a file from the project panel on the left.");
            });
            return resp;
        }
        self.tabs(ui);
        if self.find.open {
            self.find_bar(ui);
        }
        self.review_bar(ui);
        ui.separator();
        let Some(idx) = self.active else { return resp };
        let font_size = self.font_size;
        let wrap = self.wrap;
        let line_numbers = self.line_numbers;
        let hard_wrap = self.hard_wrap;
        let indent_spaces = self.indent_spaces;
        let indent_guides = self.indent_guides;
        let env_items = &self.env_items;
        let doc = &mut self.docs[idx];
        let id = doc.id();
        let latex = doc.is_latex();
        let now = Instant::now();
        // Changes made outside the editor (citation picker, replace all)
        // become their own undo step.
        track(doc, now);
        // Back from another view (Library, Settings…): if the keyboard was in
        // the editor when it was last shown, it goes back there, with the
        // caret and selection as they were, so typing goes on without a click
        // (which would move the caret).
        // The focus comes back before the text box runs (one drawn without it
        // collapses its selection), and again after it, in case the click
        // that brought the view back took it away.
        let frame = ui.ctx().cumulative_frame_nr();
        let was_hidden = self.last_shown_frame.is_some_and(|f| frame > f + 1);
        self.last_shown_frame = Some(frame);
        let refocus = was_hidden && self.focused_when_shown;
        if refocus {
            restore_caret(ui.ctx(), id, doc);
            ui.memory_mut(|m| m.request_focus(id));
        }
        let has_focus = ui.memory(|m| m.has_focus(id));
        // Whether the editor had the keyboard as this frame began: a click on
        // the sidebar takes it away during the frame that leaves the view.
        self.focused_when_shown = has_focus;

        // Undo / redo with our own history (egui's undo can't see changes
        // the app makes, so its shortcuts are taken first).
        if has_focus {
            let redo = crate::keymap::pressed(ui.ctx(), crate::keymap::Command::Redo);
            let undo = crate::keymap::pressed(ui.ctx(), crate::keymap::Command::Undo);
            // In vim mode u / Ctrl+R replace these; the keys are swallowed.
            if self.vim.is_none() {
                if undo {
                    undo_redo(doc, true, &mut resp);
                }
                if redo {
                    undo_redo(doc, false, &mut resp);
                }
            }
        }

        // Vim: normal / visual mode keys never reach the text box. egui
        // drops focus on Escape before we run, so remember last frame's.
        let escape = ui.input(|i| i.key_pressed(Key::Escape));
        let vim_focus = has_focus || (escape && self.focused_last_frame);
        if let Some(vim) = self.vim.as_mut()
            && vim_focus
        {
            if !has_focus {
                ui.memory_mut(|m| m.request_focus(id));
            }
            let keys = take_vim_keys(ui, vim);
            if !keys.is_empty() {
                let before = doc.text.len();
                let mut changed = false;
                // Set once vim yanks this frame: the system clipboard only
                // gets that text at the end of the frame.
                let mut yanked = false;
                for k in keys {
                    if !yanked
                        && vim.wants_put(k)
                        && let Some(t) = read_clipboard()
                    {
                        vim.set_clipboard(&t);
                    }
                    let old = doc.text.clone();
                    let mut buf = crate::vim::Buffer { text: &mut doc.text, cursor: doc.cursor };
                    let effects = vim.key(&mut buf, k);
                    doc.cursor = buf.cursor;
                    if doc.text != old {
                        changed = true;
                        track(doc, now);
                    }
                    for e in effects {
                        match e {
                            crate::vim::Effect::Undo => undo_redo(doc, true, &mut resp),
                            crate::vim::Effect::Redo => undo_redo(doc, false, &mut resp),
                            crate::vim::Effect::Save => resp.save_requested = true,
                            crate::vim::Effect::Close => self.confirm_close_pending = Some(idx),
                            crate::vim::Effect::SaveAndClose => {
                                resp.save_requested = true;
                                self.confirm_close_pending = Some(idx);
                            }
                            crate::vim::Effect::Yanked(t) => {
                                yanked = true;
                                ui.ctx().copy_text(t)
                            }
                            crate::vim::Effect::Message(m) => resp.message = Some(m),
                            crate::vim::Effect::BreakUndo => doc.history.break_group(),
                        }
                    }
                }
                let _ = before;
                if changed {
                    doc.dirty = true;
                    doc.last_edit = Some(now);
                    resp.changed = true;
                }
                doc.pending_select = Some(vim.selection(&doc.text, doc.cursor).unwrap_or(doc.cursor..doc.cursor));
            }
        }
        let vim_mode = self.vim.as_ref().map(|v| (v.mode, v.selection(&doc.text, doc.cursor).is_some()));
        let insert_like = vim_mode.is_none_or(|(m, _)| m == crate::vim::Mode::Insert);

        // A snippet session ends when the cursor leaves its stops or vim
        // leaves insert mode; otherwise Tab / Shift+Tab move between stops.
        if let Some(sn) = &doc.snippet
            && (!insert_like || !sn.stops.iter().any(|r| r.start <= doc.cursor && doc.cursor <= r.end))
        {
            doc.snippet = None;
        }

        // Comment toggling (⌘/) works on the selection.
        let toggle = has_focus && crate::keymap::pressed(ui.ctx(), crate::keymap::Command::ToggleComment);

        // Completion popup state (computed from last frame's cursor).
        let ctx_info = if latex { completion_context(&doc.text, doc.cursor) } else { None };
        // Otherwise, a command being typed (`\fr` → `\frac{}{}`).
        let cmd_ctx = if latex && ctx_info.is_none() { command_context(&doc.text, doc.cursor) } else { None };
        // Otherwise, a snippet trigger before the cursor (at a word's end).
        let snippet_ctx = if ctx_info.is_none() && !self.snippets.is_empty() {
            crate::snippets::trigger_before(&doc.text, doc.cursor)
                .filter(|_| !doc.text[doc.cursor.min(doc.text.len())..].chars().next().is_some_and(|c| c.is_alphanumeric()))
                .map(|(start, w)| (start, w.to_string()))
        } else {
            None
        };
        let mut candidates: Vec<(String, String)> = match &ctx_info {
            Some((kind, start, prefix)) if doc.completion_dismissed_at != Some(*start) => {
                let items: &[(String, String)] = match kind {
                    CompletionKind::Cite => &completions.cite,
                    CompletionKind::Ref => &completions.labels,
                    CompletionKind::Environment if !completions.environments.is_empty() => &completions.environments,
                    CompletionKind::Environment => env_items,
                    CompletionKind::Package => &completions.packages,
                };
                filter_candidates(items, prefix, 8).into_iter().cloned().collect()
            }
            _ => Vec::new(),
        };
        if let Some((start, word)) = &snippet_ctx
            && doc.completion_dismissed_at != Some(*start)
            && (word.chars().count() >= 2 || self.snippets.iter().any(|s| s.trigger == *word))
        {
            let mut seen = std::collections::HashSet::new();
            let mut list: Vec<(String, String)> = self
                .snippets
                .iter()
                .filter(|s| !s.trigger.is_empty() && s.trigger.starts_with(word.as_str()) && seen.insert(s.trigger.clone()))
                .map(|s| (s.trigger.clone(), if s.description.is_empty() { "snippet".to_string() } else { format!("snippet · {}", s.description) }))
                .collect();
            list.sort_by_key(|(t, _)| (t != word, t.len()));
            list.truncate(8);
            candidates = list;
        }
        // Commands come after the snippets that match.
        if let Some((start, typed)) = &cmd_ctx
            && doc.completion_dismissed_at != Some(*start)
            && candidates.len() < 8
        {
            let room = 8 - candidates.len();
            let more: Vec<(String, String)> = command_candidates(&completions.commands, typed, room)
                .into_iter()
                .filter(|c| !candidates.iter().any(|(k, _)| *k == c.signature))
                .map(|c| (c.signature.clone(), c.detail.clone()))
                .collect();
            candidates.extend(more);
        }
        // Tab-stop navigation (when no popup wants Tab).
        if has_focus && candidates.is_empty() && doc.snippet.is_some() {
            // Shift+Tab first: consume_key(NONE, Tab) also takes Shift+Tab.
            let (prev, next, esc) = ui.input_mut(|i| {
                (
                    i.consume_key(Modifiers::SHIFT, Key::Tab),
                    i.consume_key(Modifiers::NONE, Key::Tab),
                    self.vim.is_none() && i.consume_key(Modifiers::NONE, Key::Escape),
                )
            });
            if let Some(sn) = &mut doc.snippet {
                if esc {
                    doc.snippet = None;
                } else if next || prev {
                    if next {
                        sn.current += 1;
                    } else {
                        sn.current = sn.current.saturating_sub(1);
                    }
                    let r = sn.stops[sn.current.min(sn.stops.len() - 1)].clone();
                    doc.pending_select = Some(r.clone());
                    doc.cursor = r.end;
                    if sn.current + 1 >= sn.stops.len() {
                        doc.snippet = None; // reached $0
                    }
                }
            }
        }
        let popup_active = !candidates.is_empty() && has_focus && insert_like;
        let mut accept: Option<String> = None;
        if popup_active {
            let n = candidates.len();
            doc.completion_index = doc.completion_index.min(n - 1);
            ui.input_mut(|i| {
                if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                    doc.completion_index = (doc.completion_index + 1) % n;
                }
                if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                    doc.completion_index = (doc.completion_index + n - 1) % n;
                }
                // Tab or Enter takes the highlighted suggestion (snippets
                // too); Shift+Enter is a plain new line (consume_key ignores
                // Shift, hence the explicit check), and so is Enter after Esc.
                // Shift+Tab is left to outdent.
                let plain = |i: &egui::InputState, k| i.modifiers.is_none() && i.key_pressed(k);
                let (tab, enter) = (plain(i, Key::Tab), plain(i, Key::Enter));
                if (tab && i.consume_key(Modifiers::NONE, Key::Tab)) || (enter && i.consume_key(Modifiers::NONE, Key::Enter)) {
                    accept = Some(candidates[doc.completion_index].0.clone());
                }
                if i.consume_key(Modifiers::NONE, Key::Escape) {
                    doc.completion_dismissed_at =
                        ctx_info.as_ref().map(|c| c.1).or(snippet_ctx.as_ref().map(|c| c.0)).or(cmd_ctx.as_ref().map(|c| c.0));
                }
            });
        } else {
            doc.completion_index = 0;
        }

        // Enter in a list item starts the next `\item` (unless completion took
        // the Enter above). Shift+Enter still gives a plain new line.
        // (consume_key ignores Shift, hence the explicit check.)
        if latex && has_focus && insert_like && ui.input(|i| i.key_pressed(Key::Enter) && i.modifiers.is_none()) {
            let caret = egui::text_edit::TextEditState::load(ui.ctx(), id)
                .and_then(|s| s.cursor.char_range())
                .filter(|r| r.primary.index == r.secondary.index)
                .map(|r| char_to_byte(&doc.text, r.primary.index.into()));
            if let Some(caret) = caret
                && let Some((text, cursor)) = continue_item(&doc.text, caret)
                && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
            {
                track(doc, now);
                doc.text = text;
                doc.cursor = cursor;
                doc.pending_select = Some(cursor..cursor);
                doc.dirty = true;
                doc.last_edit = Some(now);
                resp.changed = true;
                track(doc, now);
            }
        }

        // Tab / Shift+Tab (when no suggestion or snippet took it above):
        // indent with a tab or spaces as set in Settings > Editor, and the
        // selected lines all at once.
        if has_focus && insert_like && ui.input(|i| i.key_pressed(Key::Tab) && !i.modifiers.command && !i.modifiers.alt) {
            let outdent = ui.input(|i| i.modifiers.shift);
            let sel = egui::text_edit::TextEditState::load(ui.ctx(), id).and_then(|s| s.cursor.char_range()).map(|r| {
                let (p, s): (usize, usize) = (r.primary.index.into(), r.secondary.index.into());
                char_to_byte(&doc.text, p.min(s))..char_to_byte(&doc.text, p.max(s))
            });
            if let Some(sel) = sel
                && ui.input_mut(|i| i.consume_key(if outdent { Modifiers::SHIFT } else { Modifiers::NONE }, Key::Tab))
            {
                let (text, new_sel) = indent(&doc.text, sel, outdent, indent_spaces);
                if text != doc.text {
                    track(doc, now);
                    doc.text = text;
                    doc.dirty = true;
                    doc.last_edit = Some(now);
                    resp.changed = true;
                    track(doc, now);
                }
                doc.cursor = new_sel.end;
                doc.pending_select = Some(new_sel);
            }
        }

        let highlighter = &mut doc.highlighter;
        let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| {
            let mut job = highlighter.job(buf.as_str(), font_size, dark, latex);
            job.wrap.max_width = if wrap { wrap_width } else { f32::INFINITY };
            ui.fonts_mut(|f| f.layout_job(job))
        };

        let digits = doc.text.bytes().filter(|&b| b == b'\n').count().max(1).to_string().len().max(3) as f32;
        let gutter = if line_numbers { digits * font_size * 0.62 + 14.0 } else { 4.0 };

        // Apply a programmatic selection (find, go-to, completion, vim, undo)
        // before the text box runs, so it shows this frame.
        let pending = doc.pending_select.take();
        if let Some(sel) = &pending {
            let a = byte_to_char(&doc.text, sel.start.min(doc.text.len()));
            let b = byte_to_char(&doc.text, sel.end.min(doc.text.len()));
            let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
            // A selection backwards from the vim cursor keeps the caret at its start.
            let backwards = vim_mode.is_some_and(|(_, visual)| visual) && doc.cursor <= sel.start && sel.end > sel.start;
            let (from, to) = if backwards { (b, a) } else { (a, b) };
            state.cursor.set_char_range(Some(CCursorRange { primary: CCursor::new(to), secondary: CCursor::new(from), h_pos: None }));
            state.store(ui.ctx(), id);
            // The text box's caret is now `to`; vim's own cursor may differ
            // (in visual mode it sits on the last selected character).
            self.vim_caret = Some(to);
            ui.memory_mut(|m| m.request_focus(id));
        }
        // A right-click keeps the selection (the text box would move the caret
        // to it), so the editor's menu can add the selection to the chatbot.
        let right_button = ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Secondary) || i.pointer.button_down(egui::PointerButton::Secondary));
        let kept = right_button
            .then(|| egui::text_edit::TextEditState::load(ui.ctx(), id))
            .flatten()
            .filter(|s| s.cursor.char_range().is_some_and(|r| r.primary != r.secondary));
        let mut scroll_to: Option<usize> = None;
        let mut output = None;
        let mut add_to_assistant = false;
        let mut add_file_to_assistant = false;
        let mut quick_action = None;
        // How many characters fit on a line, for the automatic line break.
        let cols = {
            let char_w = ui.fonts_mut(|f| f.glyph_width(&egui::FontId::monospace(font_size), 'x')).max(1.0);
            ((ui.available_width() - gutter - 6.0 - 14.0) / char_w).floor().max(20.0) as usize
        };
        egui::ScrollArea::both().id_salt(("editor-scroll", idx, &doc.path)).auto_shrink([false, false]).show(ui, |ui| {
            // Vim normal / visual mode shows a block cursor (drawn below)
            // instead of the text box's thin, blinking caret.
            let caret_color = ui.visuals().text_cursor.stroke.color;
            if vim_mode.is_some_and(|(mode, _)| mode != crate::vim::Mode::Insert) {
                ui.visuals_mut().text_cursor.stroke = egui::Stroke::NONE;
            }
            let te = egui::TextEdit::multiline(&mut doc.text)
                .id(id)
                .code_editor()
                .lock_focus(true)
                .desired_width(if wrap { ui.available_width() } else { f32::INFINITY })
                .desired_rows(40)
                // The margin goes in the frame: egui ignores .margin() when a
                // frame is given, and the line numbers are drawn in it.
                .frame(egui::Frame::NONE.inner_margin(egui::Margin { left: gutter.min(127.0) as i8, right: 6, top: 4, bottom: 120 }))
                .layouter(&mut layouter);
            let mut out = te.show(ui);
            if refocus {
                ui.memory_mut(|m| m.request_focus(id));
            }
            if let Some(state) = kept
                && out.response.response.hovered()
            {
                out.cursor_range = state.cursor.char_range();
                state.store(ui.ctx(), id);
            }
            let _ = out.response.response.clone().accessible_name(format!("Editor: {}", doc.rel));
            // Right-click: send the selection to the chat, like VS Code.
            let selected = !doc.selection.is_empty();
            out.response.response.context_menu(|ui| {
                let shortcut = crate::keymap::label(ui.ctx(), crate::keymap::Command::AddToAssistant);
                let item = egui::Button::new("Add to Chatbot").shortcut_text(shortcut);
                if ui.add_enabled(selected, item).on_disabled_hover_text("Select some text first").clicked() {
                    add_to_assistant = true;
                    ui.close();
                }
                if ui.button("Add whole file to Chatbot").clicked() {
                    add_file_to_assistant = true;
                    ui.close();
                }
                ui.add_enabled_ui(selected, |ui| {
                    ui.menu_button("Ask the Chatbot to…", |ui| {
                        for a in crate::assistant::QuickAction::REWRITES {
                            if ui.button(a.label()).clicked() {
                                quick_action = Some(a);
                                ui.close();
                            }
                        }
                        ui.menu_button("Translate into", |ui| {
                            for lang in crate::assistant::QuickAction::LANGUAGES {
                                if ui.button(lang).clicked() {
                                    quick_action = Some(crate::assistant::QuickAction::Translate(lang));
                                    ui.close();
                                }
                            }
                        });
                    })
                    .response
                    .on_disabled_hover_text("Select some text first");
                });
            });

            // Indentation guides: a line at each level, on the first row of
            // each line (a wrapped row starts at the left edge, over text).
            if indent_guides {
                let (levels, unit) = indent_levels(&doc.text, indent_spaces.unwrap_or(TAB_COLUMNS));
                let painter = ui.painter();
                let clip = ui.clip_rect();
                let space = ui.fonts_mut(|f| f.glyph_width(&egui::FontId::monospace(font_size), ' '));
                let p = crate::theme::current(ui);
                let stroke = egui::Stroke::new(1.0, p.border.lerp_to_gamma(p.muted, 0.35));
                let mut line = 0usize;
                let mut new_line = true;
                for row in &out.galley.rows {
                    let y = out.galley_pos.y + row.pos.y;
                    let h = row.row.height();
                    if new_line && y + h >= clip.min.y && y <= clip.max.y {
                        let cols = levels.get(line).copied().unwrap_or(0);
                        for c in (0..cols).step_by(unit) {
                            let x = (out.galley_pos.x + row.pos.x + c as f32 * space).round() + 0.5;
                            painter.vline(x, y..=y + h, stroke);
                        }
                    }
                    new_line = row.ends_with_newline;
                    if row.ends_with_newline {
                        line += 1;
                    }
                }
            }

            if line_numbers {
                let painter = ui.painter();
                let clip = ui.clip_rect();
                let color = ui.visuals().weak_text_color();
                let font = egui::FontId::monospace(font_size * 0.85);
                let mut line = 1usize;
                let mut new_line = true;
                for row in &out.galley.rows {
                    let y = out.galley_pos.y + row.pos.y;
                    let h = row.row.height();
                    if new_line && y + h >= clip.min.y && y <= clip.max.y {
                        painter.text(
                            egui::pos2(out.galley_pos.x - 8.0, y + h / 2.0),
                            egui::Align2::RIGHT_CENTER,
                            line.to_string(),
                            font.clone(),
                            color,
                        );
                    }
                    new_line = row.ends_with_newline;
                    if row.ends_with_newline {
                        line += 1;
                    }
                }
            }

            // The line a jump from the PDF landed on, fading out.
            if let Some((line, t0)) = doc.flash {
                const FLASH_SECS: f32 = 1.5;
                let age = t0.elapsed().as_secs_f32();
                if age > FLASH_SECS {
                    doc.flash = None;
                } else {
                    let start = line_start_byte(&doc.text, line);
                    let end = doc.text[start..].find('\n').map_or(doc.text.len(), |n| start + n);
                    let pos = |b: usize| out.galley.pos_from_cursor(CCursor::new(byte_to_char(&doc.text, b))).translate(out.galley_pos.to_vec2());
                    let (a, b) = (pos(start), pos(end));
                    let clip = ui.clip_rect();
                    let rect = egui::Rect::from_min_max(egui::pos2(clip.min.x, a.min.y), egui::pos2(clip.max.x, b.max.y));
                    let fade = 1.0 - age / FLASH_SECS;
                    ui.painter().rect_filled(rect, 0.0, ui.visuals().selection.bg_fill.gamma_multiply(0.6 * fade));
                    ui.ctx().request_repaint();
                }
            }
            // The chatbot's change: added words in green, a red mark where words went.
            if let Some(r) = &doc.review
                && r.range.end <= doc.text.len()
            {
                let p = crate::theme::current(ui);
                let pos = |b: usize| out.galley.pos_from_cursor(CCursor::new(byte_to_char(&doc.text, b.min(doc.text.len())))).translate(out.galley_pos.to_vec2());
                let left = out.galley_pos.x;
                let right = out.galley_pos.x + out.galley.rect.width();
                let painter = ui.painter();
                for a in &r.added {
                    let (s, e) = (pos(a.start), pos(a.end));
                    if (s.min.y - e.min.y).abs() < 1.0 {
                        painter.rect_filled(egui::Rect::from_min_max(s.min, egui::pos2(e.max.x.max(s.min.x + 2.0), e.max.y)), 2.0, p.success.gamma_multiply(0.25));
                    } else {
                        painter.rect_filled(egui::Rect::from_min_max(s.min, egui::pos2(right, s.max.y)), 0.0, p.success.gamma_multiply(0.25));
                        if e.min.y > s.max.y + 0.5 {
                            painter.rect_filled(egui::Rect::from_min_max(egui::pos2(left, s.max.y), egui::pos2(right, e.min.y)), 0.0, p.success.gamma_multiply(0.25));
                        }
                        painter.rect_filled(egui::Rect::from_min_max(egui::pos2(left, e.min.y), e.max), 0.0, p.success.gamma_multiply(0.25));
                    }
                }
                for (at, gone) in &r.removed {
                    let c = pos(*at);
                    let mark = egui::Rect::from_min_max(egui::pos2(c.min.x - 1.0, c.min.y), egui::pos2(c.min.x + 1.5, c.max.y));
                    painter.rect_filled(mark, 0.0, p.error);
                    let hover = ui.interact(mark.expand2(egui::vec2(3.0, 0.0)), ui.scope_id().with(("review-removed", at)), egui::Sense::hover());
                    hover.on_hover_text(format!("Taken out: {gone}"));
                }
            }
            if let Some(sel) = &pending {
                let b = byte_to_char(&doc.text, sel.end.min(doc.text.len()));
                scroll_to = Some(b);
                let r = out.galley.pos_from_cursor(CCursor::new(b)).translate(out.galley_pos.to_vec2());
                ui.scroll_to_rect(r.expand(40.0), None);
            }
            // Outline the stops of a snippet being filled in.
            if let Some(sn) = &doc.snippet {
                let stroke = egui::Stroke::new(1.0, ui.visuals().selection.stroke.color.gamma_multiply(0.7));
                for (i, r) in sn.stops.iter().enumerate() {
                    if i == sn.stops.len() - 1 && r.is_empty() {
                        continue; // $0 isn't drawn
                    }
                    let a = out.galley.pos_from_cursor(CCursor::new(byte_to_char(&doc.text, r.start.min(doc.text.len())))).translate(out.galley_pos.to_vec2());
                    let b = out.galley.pos_from_cursor(CCursor::new(byte_to_char(&doc.text, r.end.min(doc.text.len())))).translate(out.galley_pos.to_vec2());
                    if (a.min.y - b.min.y).abs() < 1.0 {
                        let rect = egui::Rect::from_min_max(a.min, egui::pos2(b.max.x.max(a.min.x + 2.0), b.max.y)).expand2(egui::vec2(1.0, 0.0));
                        ui.painter().rect_stroke(rect, 2.0, stroke, egui::StrokeKind::Outside);
                    }
                }
            }
            // Vim normal / visual mode: a block cursor on the character.
            if let Some((mode, _)) = vim_mode
                && mode != crate::vim::Mode::Insert
                && has_focus
            {
                let ci = byte_to_char(&doc.text, doc.cursor.min(doc.text.len()));
                let r = out.galley.pos_from_cursor(CCursor::new(ci)).translate(out.galley_pos.to_vec2());
                let w = font_size * 0.6;
                let block = egui::Rect::from_min_size(r.min, egui::vec2(w, r.height().max(font_size)));
                ui.painter().rect_filled(block, 1.0, caret_color.gamma_multiply(0.55));
            }
            output = Some(out);
        });
        resp.add_to_assistant = add_to_assistant;
        resp.quick_action = quick_action;
        resp.add_file_to_assistant = add_file_to_assistant.then(|| doc.rel.clone());
        let Some(out) = output else { return resp };
        if out.response.changed() {
            doc.dirty = true;
            doc.last_edit = Some(Instant::now());
            doc.completion_dismissed_at = None;
            // Typing keeps the chatbot's change: its places would shift.
            doc.review = None;
            resp.changed = true;
        }
        if let Some(range) = out.cursor_range {
            let primary: usize = range.primary.index.into();
            let secondary: usize = range.secondary.index.into();
            doc.selection = char_to_byte(&doc.text, primary.min(secondary))..char_to_byte(&doc.text, primary.max(secondary));
            // Keep vim's cursor unless the user moved the caret (mouse, arrows).
            let vim_owns = self.vim.is_some() && self.vim_caret == Some(primary);
            if !vim_owns {
                doc.cursor = char_to_byte(&doc.text, primary);
                self.vim_caret = None;
                if let Some(v) = self.vim.as_mut() {
                    v.cursor_moved_by_user(&doc.text, doc.cursor);
                }
            }
            if toggle {
                let (pi, si): (usize, usize) = (range.primary.index.into(), range.secondary.index.into());
                let (a, b) = (pi.min(si), pi.max(si));
                let (ba, bb) = (char_to_byte(&doc.text, a), char_to_byte(&doc.text, b));
                let (t, new_range) = toggle_comment(&doc.text, ba..bb);
                doc.text = t;
                doc.dirty = true;
                doc.last_edit = Some(Instant::now());
                doc.pending_select = Some(new_range);
                resp.changed = true;
            }
        } else if let Some(b) = scroll_to {
            doc.cursor = char_to_byte(&doc.text, b);
        }
        // Double-click still selects the word; in a LaTeX file it also shows
        // that place in the PDF (like Overleaf). The cursor is on the clicked line by now.
        if latex && out.response.response.double_clicked() {
            resp.sync_to_pdf = true;
        }

        // Typing past the edge starts a new line (its own undo step).
        let typed = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Text(t) if !t.is_empty())));
        let tex = doc.path.extension().is_some_and(|e| e == "tex" || e == "ltx");
        if hard_wrap
            && tex
            && typed
            && out.response.changed()
            && doc.snippet.is_none()
            && let Some((text, cursor)) = break_long_line(&doc.text, doc.cursor, cols)
        {
            track(doc, Instant::now());
            doc.text = text;
            doc.cursor = cursor;
            doc.pending_select = Some(cursor..cursor);
            track(doc, Instant::now());
        }

        // Draw the completion popup under the cursor; a click accepts too.
        if accept.is_none() && popup_active {
            let ccursor = CCursor::new(byte_to_char(&doc.text, doc.cursor));
            let r = out.galley.pos_from_cursor(ccursor).translate(out.galley_pos.to_vec2());
            let selected = doc.completion_index;
            egui::Area::new(id.with("completion"))
                .fixed_pos(r.left_bottom() + egui::vec2(0.0, 2.0))
                .order(egui::Order::Foreground)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_max_width(460.0);
                        for (i, (key, detail)) in candidates.iter().enumerate() {
                            let text = if detail.is_empty() { key.clone() } else { format!("{key}  —  {detail}") };
                            let text: String = text.chars().take(90).collect();
                            if ui.selectable_label(i == selected, egui::RichText::new(text).monospace()).clicked() {
                                accept = Some(key.clone());
                            }
                        }
                        ui.weak("Up/Down choose · Tab/Enter insert · Shift+Enter new line · Esc dismiss");
                    });
                });
        }
        if let Some(key) = &accept
            && let Some((start, word)) = &snippet_ctx
            && let Some(sn) = self.snippets.iter().find(|s| s.trigger == *key)
        {
            let end = (*start + word.len()).min(doc.text.len());
            let (text, sel, session) = crate::snippets::insert(&doc.text, *start..end, sn);
            doc.text = text;
            doc.cursor = sel.end;
            doc.pending_select = Some(sel);
            doc.dirty = true;
            doc.last_edit = Some(Instant::now());
            resp.changed = true;
            track(doc, Instant::now());
            doc.snippet = session;
        } else if let Some(key) = &accept
            && let Some((start, typed)) = &cmd_ctx
            && let Some(cmd) = completions.commands.iter().find(|c| c.signature == *key)
        {
            let end = (*start + typed.len()).min(doc.text.len());
            let sn = crate::snippets::Snippet { trigger: String::new(), description: String::new(), body: cmd.body.clone() };
            let (text, sel, session) = crate::snippets::insert(&doc.text, *start..end, &sn);
            doc.text = text;
            doc.cursor = sel.end;
            doc.pending_select = Some(sel);
            doc.dirty = true;
            doc.last_edit = Some(Instant::now());
            resp.changed = true;
            track(doc, Instant::now());
            doc.snippet = session;
        } else if let (Some(key), Some((kind, start, prefix))) = (accept, ctx_info) {
            let (text, cursor) = apply_completion(&doc.text, kind, start, &prefix, &key);
            doc.text = text;
            doc.pending_select = Some(cursor..cursor);
            doc.dirty = true;
            doc.last_edit = Some(Instant::now());
            resp.changed = true;
        }
        track(doc, Instant::now());
        self.focused_last_frame = ui.memory(|m| m.has_focus(id));
        if let Some(i) = self.confirm_close_pending.take() {
            self.request_close(i);
        }
        resp
    }
}

/// Make sure the text box has the document's caret and selection, should it
/// have forgotten them while hidden (the caret at `doc.cursor`).
fn restore_caret(ctx: &egui::Context, id: egui::Id, doc: &Document) {
    let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    if state.cursor.char_range().is_some() {
        return;
    }
    let len = doc.text.len();
    let (start, end) = (doc.selection.start.min(len), doc.selection.end.min(len));
    let caret = doc.cursor.min(len);
    let anchor = if caret == start { end } else { start };
    let (to, from) = (byte_to_char(&doc.text, caret), byte_to_char(&doc.text, anchor));
    state.cursor.set_char_range(Some(CCursorRange { primary: CCursor::new(to), secondary: CCursor::new(from), h_pos: None }));
    state.store(ctx, id);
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

/// How wide a tab is drawn, in spaces (egui's fixed tab width).
const TAB_COLUMNS: usize = 4;

/// The width of a line's leading spaces and tabs, in columns.
fn indent_columns(line: &str) -> usize {
    line.chars()
        .map_while(|c| match c {
            ' ' => Some(1),
            '\t' => Some(TAB_COLUMNS),
            _ => None,
        })
        .sum()
}

/// Tab (or Shift+Tab with `outdent`) on the selection `sel` (bytes) of
/// `text`; `spaces` is how many spaces a level is, or `None` for a tab.
/// Returns the new text and selection.
///
/// * Tab with a caret, or a selection within a line, inserts a tab, or
///   spaces up to the next multiple of `spaces` (replacing the selection).
/// * Tab with lines selected adds a level to each (not to blank ones).
/// * Shift+Tab takes a level (a tab, or up to a level of spaces) from the
///   caret's line or each selected line.
///
/// A selection ending at the start of a line leaves that line alone.
fn indent(text: &str, sel: Range<usize>, outdent: bool, spaces: Option<usize>) -> (String, Range<usize>) {
    let unit = match spaces {
        Some(n) => " ".repeat(n.max(1)),
        None => "\t".to_string(),
    };
    let first = text[..sel.start].rfind('\n').map_or(0, |n| n + 1);
    let multi = text[sel.clone()].contains('\n');
    if !outdent && !multi {
        let insert = match spaces {
            Some(n) => {
                let col = indent_columns(&text[first..sel.start].replace(|c: char| c != '\t', " "));
                " ".repeat(n.max(1) - col % n.max(1))
            }
            None => unit,
        };
        let mut out = text.to_string();
        out.replace_range(sel.clone(), &insert);
        let caret = sel.start + insert.len();
        return (out, caret..caret);
    }
    // The lines it applies to: from `first`, through the line with the
    // selection's end (unless it's at that line's very start).
    let end = if multi && text[..sel.end].ends_with('\n') { sel.end - 1 } else { sel.end };
    let mut edits: Vec<(usize, usize, &str)> = Vec::new(); // (at, remove, insert)
    let mut ls = first;
    loop {
        let le = text[ls..].find('\n').map_or(text.len(), |n| ls + n);
        let line = &text[ls..le];
        if outdent {
            let remove = if line.starts_with('\t') {
                1
            } else {
                line.len() - line.trim_start_matches(' ').len()
            }
            .min(spaces.unwrap_or(TAB_COLUMNS).max(1));
            if remove > 0 {
                edits.push((ls, remove, ""));
            }
        } else if !line.trim_matches([' ', '\t']).is_empty() {
            edits.push((ls, 0, &unit));
        }
        if le >= end || le == text.len() {
            break;
        }
        ls = le + 1;
    }
    let mut out = text.to_string();
    for (at, remove, insert) in edits.iter().rev() {
        out.replace_range(*at..at + remove, insert);
    }
    // A position after an edit moves with the text; one inside removed
    // indentation goes to where it was.
    let moved = |p: usize| {
        let mut q = p as isize;
        for (at, remove, insert) in &edits {
            if p > *at {
                q += insert.len() as isize - (p - at).min(*remove) as isize;
            }
        }
        q as usize
    };
    (out, moved(sel.start)..moved(sel.end))
}

/// The indentation of each line in columns, for the guides, and the columns
/// one level takes in this text: the most common step between a line and a
/// more indented one after it (2 to 8 columns), or `fallback`. A blank line
/// is as indented as the less indented of its neighbours, so the guides go
/// through it.
fn indent_levels(text: &str, fallback: usize) -> (Vec<usize>, usize) {
    let lines: Vec<Option<usize>> = text.split('\n').map(|l| (!l.trim_matches([' ', '\t', '\r']).is_empty()).then(|| indent_columns(l))).collect();
    let mut steps = [0usize; 9];
    let mut prev = 0;
    for &cols in lines.iter().flatten() {
        if cols > prev && cols - prev >= 2 && cols - prev <= 8 {
            steps[cols - prev] += 1;
        }
        prev = cols;
    }
    // The most common step; the smaller one on a tie.
    let unit = (2..=8).rev().max_by_key(|&s| steps[s]).filter(|&s| steps[s] > 0).unwrap_or(fallback).max(1);
    // Blank lines: the next non-blank line's indent, from the end.
    let mut next = vec![0; lines.len()];
    let mut after = 0;
    for (i, l) in lines.iter().enumerate().rev() {
        next[i] = after;
        if let Some(c) = l {
            after = *c;
        }
    }
    let mut before = 0;
    let levels = lines
        .iter()
        .enumerate()
        .map(|(i, l)| match l {
            Some(c) => {
                before = *c;
                *c
            }
            None => before.min(next[i]),
        })
        .collect();
    (levels, unit)
}

/// Is this line (without its indent) an `\item` (also `\item[…]`), and not
/// `\itemsep` or another command that starts the same way?
fn is_item(body: &str) -> bool {
    body.strip_prefix("\\item").is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_alphabetic()))
}

/// Enter at byte `cursor` inside a list item: an `\item` line, or a line that
/// continues one (as the automatic line break makes). The text after the
/// cursor goes into a new `\item` at the item's indent. Enter on an `\item`
/// with nothing in it removes it instead, to leave the list. `None` means a
/// plain new line (not in an item, or the cursor before the `\item`).
/// Returns the new text and cursor.
pub fn continue_item(text: &str, cursor: usize) -> Option<(String, usize)> {
    let cursor = cursor.min(text.len());
    let line_start = text[..cursor].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[cursor..].find('\n').map_or(text.len(), |i| cursor + i);
    // This line, or the line above it in the same item, that starts with \item.
    let mut start = line_start;
    let item_line = loop {
        let end = text[start..].find('\n').map_or(text.len(), |i| start + i);
        let body = text[start..end].trim_start_matches([' ', '\t']);
        if is_item(body) {
            break start;
        }
        if body.is_empty() || body.starts_with("\\begin") || body.starts_with("\\end") || start == 0 {
            return None;
        }
        start = text[..start - 1].rfind('\n').map_or(0, |i| i + 1);
    };
    let line = &text[item_line..];
    let indent = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
    if item_line == line_start {
        if cursor < item_line + indent.len() + "\\item".len() {
            return None;
        }
        if text[line_start..line_end].trim() == "\\item" {
            let out = format!("{}{}", &text[..line_start], &text[line_end..]);
            return Some((out, line_start));
        }
    }
    let before = text[..cursor].trim_end_matches([' ', '\t']);
    if before.len() <= line_start {
        return None; // nothing before the cursor on this line
    }
    let after = text[cursor..].trim_start_matches([' ', '\t']);
    let head = format!("{before}\n{indent}\\item ");
    let cursor = head.len();
    Some((head + after, cursor))
}

/// The line at `cursor` (a byte offset) is longer than `cols` characters:
/// break it at its last space within `cols`, like pressing Enter there.
/// The new line keeps the indentation, and continues a `%` comment so its
/// text doesn't end up in the PDF. Returns the new text and cursor, or
/// None when the line fits or has no space to break at.
fn break_long_line(text: &str, cursor: usize, cols: usize) -> Option<(String, usize)> {
    let cursor = cursor.min(text.len());
    let start = text[..cursor].rfind('\n').map_or(0, |i| i + 1);
    let end = text[cursor..].find('\n').map_or(text.len(), |i| cursor + i);
    let line = &text[start..end];
    if line.chars().count() <= cols {
        return None;
    }
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    // Where a comment starts: the first % not escaped as \%.
    let comment = line.char_indices().find(|&(i, c)| c == '%' && !line[..i].ends_with('\\')).map(|(i, _)| i);
    // Don't break inside the indentation or a leading "% ".
    let lead = match comment {
        Some(c) if c == indent => indent + line[indent..].len() - line[indent..].trim_start_matches(['%', ' ']).len(),
        _ => indent,
    };
    let at = line.char_indices().take(cols + 1).filter(|&(i, c)| c == ' ' && i > lead).map(|(i, _)| i).last()?;
    // Drop the spaces around the break.
    let a = line[..at].trim_end_matches(' ').len();
    let b = at + line[at..].len() - line[at..].trim_start_matches(' ').len();
    if a <= lead {
        return None;
    }
    let mut prefix = line[..indent].to_string();
    if comment.is_some_and(|c| c < a) {
        prefix.push_str("% ");
    }
    let (a, b) = (start + a, start + b);
    let new = format!("{}\n{prefix}{}", &text[..a], &text[b..]);
    let added = 1 + prefix.len();
    let cursor = if cursor >= b {
        cursor - (b - a) + added
    } else if cursor > a {
        a + added
    } else {
        cursor
    };
    Some((new, cursor))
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

/// Text on the system clipboard, for vim's p / P. egui only hands the
/// clipboard over on Ctrl+V, so it is read directly.
fn read_clipboard() -> Option<String> {
    arboard::Clipboard::new().and_then(|mut c| c.get_text()).ok()
}

/// Take the keyboard input the vim layer handles out of this frame's
/// events. In insert mode only Escape is taken.
fn take_vim_keys(ui: &egui::Ui, vim: &crate::vim::Vim) -> Vec<crate::vim::Key> {
    use crate::vim::{Key as V, Mode};
    let typing = vim.mode == Mode::Insert && vim.command.is_none();
    let mut keys = Vec::new();
    ui.input_mut(|i| {
        i.events.retain(|ev| match ev {
            egui::Event::Text(t) if !typing => {
                keys.extend(t.chars().map(V::Char));
                false
            }
            egui::Event::Paste(_) if !typing => false,
            egui::Event::Key { key, pressed, modifiers, .. } => {
                let ctrl_only = modifiers.ctrl && !modifiers.mac_cmd && !modifiers.alt;
                let plain = !modifiers.command && !modifiers.ctrl && !modifiers.alt;
                let esc = (*key == Key::Escape && plain) || (*key == Key::OpenBracket && ctrl_only);
                if typing {
                    if esc && *pressed {
                        keys.push(V::Esc);
                        return false;
                    }
                    return true;
                }
                if !*pressed {
                    return !matches!(key, Key::Enter | Key::Backspace | Key::Tab | Key::Delete | Key::Escape);
                }
                if esc {
                    keys.push(V::Esc);
                    return false;
                }
                if ctrl_only && matches!(key, Key::R | Key::D | Key::U) {
                    let c = match key {
                        Key::R => 'r',
                        Key::D => 'd',
                        _ => 'u',
                    };
                    keys.push(V::Ctrl(c));
                    return false;
                }
                match key {
                    Key::Enter if plain => {
                        keys.push(V::Enter);
                        false
                    }
                    Key::Backspace if plain => {
                        keys.push(V::Backspace);
                        false
                    }
                    // no typing in normal mode
                    Key::Tab | Key::Delete | Key::Enter | Key::Backspace => false,
                    _ => true,
                }
            }
            _ => true,
        });
    });
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_lines_break_at_the_last_space() {
        let brk = |t: &str, cols| {
            let (text, c) = break_long_line(t, t.len(), cols)?;
            Some((text, c))
        };
        // Fits: nothing to do. No space: nothing to do.
        assert_eq!(brk("short line", 20), None);
        assert_eq!(brk("averyveryverylongword", 10), None);
        // Breaks at the last space within the width; the cursor stays at the end.
        let (t, c) = brk("one two three four", 13).unwrap();
        assert_eq!(t, "one two three\nfour");
        assert_eq!(c, t.len());
        // The space just typed at the edge: a new, empty line to type on.
        let (t, c) = brk("one two three ", 13).unwrap();
        assert_eq!((t.as_str(), c), ("one two three\n", 14));
        // Indentation is kept.
        assert_eq!(brk("  \\item one two three", 15).unwrap().0, "  \\item one two\n  three");
        // A comment continues as a comment, whether it starts the line or not.
        assert_eq!(brk("% one two three four", 15).unwrap().0, "% one two three\n% four");
        assert_eq!(brk("Text here % note that goes on", 22).unwrap().0, "Text here % note that\n% goes on");
        // ... but text before the comment breaks as text, and \% isn't a comment.
        assert_eq!(brk("one two three % note", 10).unwrap().0, "one two\nthree % note");
        assert_eq!(brk("costs 5\\% more than that", 15).unwrap().0, "costs 5\\% more\nthan that");
        // Only the line with the cursor; others are left alone.
        let text = "first line is long enough\nshort";
        assert_eq!(break_long_line(text, text.len(), 10), None);
        // Accents count as one character each.
        assert_eq!(brk("été déjà là bas", 11).unwrap().0, "été déjà là\nbas");
        // A cursor before the break doesn't move; after it, it follows its text.
        let (t, c) = break_long_line("aaa bbb ccc", 1, 8).unwrap();
        assert_eq!((t.as_str(), c), ("aaa bbb\nccc", 1));
        let (t, c) = break_long_line("aaa bbb ccc", 10, 8).unwrap();
        assert_eq!(&t[c..], "c");
    }

    #[test]
    fn char_byte_conversion() {
        let s = "aé😀b";
        assert_eq!(char_to_byte(s, 0), 0);
        assert_eq!(char_to_byte(s, 2), 3);
        assert_eq!(char_to_byte(s, 3), 7);
        assert_eq!(char_to_byte(s, 99), s.len());
        assert_eq!(byte_to_char(s, 7), 3);
    }

    #[test]
    fn lines() {
        let s = "one\ntwo\nthree";
        assert_eq!(line_start_byte(s, 1), 0);
        assert_eq!(line_start_byte(s, 2), 4);
        assert_eq!(line_start_byte(s, 3), 8);
        assert_eq!(line_start_byte(s, 10), s.len());
        assert_eq!(line_of_byte(s, 0), 1);
        assert_eq!(line_of_byte(s, 5), 2);
        assert_eq!(line_of_byte(s, 999), 3);
    }

    #[test]
    fn find_wraps_and_respects_case() {
        let s = "Foo bar foo";
        assert_eq!(find(s, "foo", 0, false, false), Some(0..3));
        assert_eq!(find(s, "foo", 1, false, false), Some(8..11));
        assert_eq!(find(s, "foo", 9, false, false), Some(0..3), "wraps around");
        assert_eq!(find(s, "foo", 0, true, false), Some(8..11));
        assert_eq!(find(s, "foo", 8, false, true), Some(0..3));
        assert_eq!(find(s, "", 0, false, false), None);
        assert_eq!(find(s, "zzz", 0, false, false), None);
        assert_eq!(count_matches(s, "FOO", false), 2);
    }

    #[test]
    fn replace_all_counts() {
        assert_eq!(replace_all("a-b-c", "-", "+", true), ("a+b+c".into(), 2));
        assert_eq!(replace_all("Aa", "a", "x", false), ("xx".into(), 2));
        assert_eq!(replace_all("aaa", "aa", "b", true), ("ba".into(), 1));
        assert_eq!(replace_all("abc", "", "x", true), ("abc".into(), 0));
        assert_eq!(replace_all("x", "x", "xx", true), ("xx".into(), 1), "no infinite loop");
    }

    #[test]
    fn comment_toggling() {
        let s = "a\n  b\n\nc";
        let (t, r) = toggle_comment(s, 0..4);
        assert_eq!(t, "% a\n%   b\n\nc");
        assert_eq!(&t[r.clone()], "% a\n%   b");
        let (back, _) = toggle_comment(&t, r);
        assert_eq!(back, s);
        // cursor without selection toggles the current line only
        let (t, _) = toggle_comment("x\ny\nz", 2..2);
        assert_eq!(t, "x\n% y\nz");
        // indented comment is uncommented keeping indentation
        let (t, _) = toggle_comment("  % hi", 0..0);
        assert_eq!(t, "  hi");
    }

    #[test]
    fn completion_contexts() {
        let t = "see \\cite{smi";
        assert_eq!(completion_context(t, t.len()), Some((CompletionKind::Cite, 10, "smi".into())));
        let t = "\\citep[p.~2][]{a, b";
        let (k, start, p) = completion_context(t, t.len()).unwrap();
        assert_eq!((k, p.as_str()), (CompletionKind::Cite, "b"));
        assert_eq!(&t[start..], "b");
        let t = "\\cref{fig:";
        assert_eq!(completion_context(t, t.len()).unwrap().0, CompletionKind::Ref);
        let t = "\\begin{fig";
        assert_eq!(completion_context(t, t.len()).unwrap(), (CompletionKind::Environment, 7, "fig".into()));
        assert_eq!(completion_context("\\cite{done} more", 16), None);
        assert_eq!(completion_context("\\textbf{bold", 12), None);
        assert_eq!(completion_context("line one \\cite{\nnext", 20), None, "only the current line");
        let t = "\\cite{}";
        assert_eq!(completion_context(t, 6), Some((CompletionKind::Cite, 6, String::new())));
    }

    #[test]
    fn command_contexts() {
        assert_eq!(command_context("see \\fr", 7), Some((4, "\\fr".into())));
        assert_eq!(command_context("\\textbf{a \\emp", 14), Some((10, "\\emp".into())));
        assert_eq!(command_context("\\frac", 3), None, "inside a word");
        assert_eq!(command_context("a \\\\fr", 6), None, "a line break, then letters");
        assert_eq!(command_context("% \\fr", 5), None, "in a comment");
        assert_eq!(command_context("50\\% \\fr", 8), Some((5, "\\fr".into())), "an escaped % isn't a comment");
        assert_eq!(command_context("\\", 1), None);
        assert_eq!(command_context("\\usepackage{siu", 15), None);
        let t = "\\usepackage[utf8]{inputenc, ams";
        assert_eq!(completion_context(t, t.len()), Some((CompletionKind::Package, t.len() - 3, "ams".into())));
    }

    #[test]
    fn command_candidates_by_prefix() {
        let cmds = crate::packages::commands_for(["booktabs"]);
        let names = |typed: &str| command_candidates(&cmds, typed, 8).iter().map(|c| c.name.clone()).collect::<Vec<_>>();
        assert_eq!(names("\\topr"), vec!["\\toprule"]);
        assert!(names("\\se").starts_with(&["\\section".to_string()]), "{:?}", names("\\se"));
        // a whole name: nothing, so Enter is a new line
        assert!(names("\\toprule").is_empty());
        // matching case first: \Delta before \delta for \D
        assert_eq!(names("\\D")[0], "\\Delta");
        assert!(names("\\D").contains(&"\\delta".to_string()));
    }

    #[test]
    fn applying_completions() {
        let t = "see \\cite{va";
        let (out, c) = apply_completion(t, CompletionKind::Cite, 10, "va", "vaswani2017");
        assert_eq!(out, "see \\cite{vaswani2017}");
        assert_eq!(c, out.len());
        // existing closing brace is reused
        let (out, _) = apply_completion("\\cite{a, b}", CompletionKind::Cite, 9, "b", "bengio");
        assert_eq!(out, "\\cite{a, bengio}");
        // environments get an \end and the cursor lands on the empty body line
        let t = "  \\begin{fig";
        let (out, c) = apply_completion(t, CompletionKind::Environment, 9, "fig", "figure");
        assert_eq!(out, "  \\begin{figure}\n    \n  \\end{figure}");
        assert_eq!(&out[..c], "  \\begin{figure}\n    ");
        // \end{ completion doesn't add another \end
        let (out, _) = apply_completion("\\end{fig", CompletionKind::Environment, 5, "fig", "figure");
        assert_eq!(out, "\\end{figure}");
    }

    #[test]
    fn candidate_filtering_prefers_prefix() {
        let items = vec![
            ("bengio2009".to_string(), "Learning deep".to_string()),
            ("smith2020".to_string(), "Bayesian".to_string()),
            ("ben2021".to_string(), String::new()),
        ];
        let r: Vec<&str> = filter_candidates(&items, "ben", 10).iter().map(|x| x.0.as_str()).collect();
        assert_eq!(r, vec!["bengio2009", "ben2021"]);
        let r: Vec<&str> = filter_candidates(&items, "bayes", 10).iter().map(|x| x.0.as_str()).collect();
        assert_eq!(r, vec!["smith2020"], "matches descriptions too");
        assert_eq!(filter_candidates(&items, "", 2).len(), 2);
    }

    #[test]
    fn documents_save_and_reload() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.tex");
        std::fs::write(&p, "one\r\ntwo").unwrap();
        let mut ed = Editor::new(14.0, true, true);
        let i = ed.open(&p, "a.tex".into()).unwrap();
        assert_eq!(ed.docs[i].text, "one\ntwo", "CRLF normalised");
        assert_eq!(ed.open(&p, "a.tex".into()).unwrap(), i, "no duplicate tabs");
        ed.docs[i].cursor = 3;
        ed.insert_at_cursor("!");
        assert!(ed.any_dirty());
        assert!(ed.save_all().is_empty());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "one!\ntwo");
        assert!(!ed.any_dirty());
        // external change is picked up when there are no local edits
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&p, "changed").unwrap();
        let reloaded = ed.reload_changed_files();
        if !reloaded.is_empty() {
            assert_eq!(ed.docs[i].text, "changed");
        }
    }

    #[test]
    fn closing_tabs_updates_active() {
        let dir = tempfile::tempdir().unwrap();
        let mut ed = Editor::new(14.0, true, true);
        for n in ["a", "b", "c"] {
            let p = dir.path().join(format!("{n}.tex"));
            std::fs::write(&p, n).unwrap();
            ed.open(&p, n.into()).unwrap();
        }
        assert_eq!(ed.active, Some(2));
        ed.close(0);
        assert_eq!(ed.active, Some(1));
        ed.close(1);
        assert_eq!(ed.active, Some(0));
        ed.docs[0].dirty = true;
        ed.request_close(0);
        assert_eq!(ed.confirm_close, Some(0), "dirty tabs ask first");
        ed.close(0);
        assert_eq!(ed.active, None);
    }

    /// `continue_item` on text with `|` as the cursor, giving the result with `|`.
    fn enter(s: &str) -> Option<String> {
        let at = s.find('|').unwrap();
        let text = s.replacen('|', "", 1);
        continue_item(&text, at).map(|(t, c)| format!("{}|{}", &t[..c], &t[c..]))
    }

    /// Tab on `s`, whose selection is between « and » (or a caret at |),
    /// shown the same way.
    fn tab(s: &str, outdent: bool, spaces: Option<usize>) -> String {
        let s = s.replace('|', "«»");
        let a = s.find('«').unwrap();
        let text = s.replace(['«', '»'], "");
        let b = s.find('»').unwrap() - '«'.len_utf8();
        let (t, r) = indent(&text, a..b, outdent, spaces);
        if r.is_empty() { format!("{}|{}", &t[..r.start], &t[r.start..]) } else { format!("{}«{}»{}", &t[..r.start], &t[r.clone()], &t[r.end..]) }
    }

    #[test]
    fn tab_inserts_a_tab_or_spaces_to_the_next_level() {
        assert_eq!(tab("a|b", false, None), "a\t|b");
        assert_eq!(tab("|x", false, Some(4)), "    |x");
        assert_eq!(tab("ab|c", false, Some(4)), "ab  |c", "to the next multiple of 4");
        assert_eq!(tab("  |x", false, Some(2)), "    |x");
        assert_eq!(tab("\t|x", false, Some(4)), "\t    |x", "a tab is 4 columns wide");
        assert_eq!(tab("a«bc»d", false, Some(2)), "a |d", "a selection within a line is replaced");
    }

    #[test]
    fn tab_and_shift_tab_indent_the_selected_lines() {
        let doc = "\\begin{itemize}\n\\item one\n\n\\item two\n\\end{itemize}";
        // From the start of a line to the start of another: that one is left alone.
        assert_eq!(
            tab("\\begin{itemize}\n«\\item one\n\n\\item two\n»\\end{itemize}", false, Some(2)),
            "\\begin{itemize}\n«  \\item one\n\n  \\item two\n»\\end{itemize}",
            "blank lines get no trailing spaces"
        );
        assert_eq!(tab("\\begin{itemize}\n\\item o«ne\n\n\\item t»wo\n\\end{itemize}", false, None), "\\begin{itemize}\n\t\\item o«ne\n\n\t\\item t»wo\n\\end{itemize}");
        // Shift+Tab undoes it.
        let indented = "\\begin{itemize}\n«  \\item one\n\n  \\item two\n»\\end{itemize}";
        assert_eq!(tab(indented, true, Some(2)), doc.replacen("\\item one", "«\\item one", 1).replacen("\\end", "»\\end", 1));
        // On one line, wherever the caret is; the caret moves with the text.
        assert_eq!(tab("    \\item t|wo", true, Some(2)), "  \\item t|wo");
        assert_eq!(tab("\t\\item |two", true, Some(4)), "\\item |two", "a tab is one level");
        assert_eq!(tab(" | \\item two", true, Some(4)), "|\\item two", "a caret in the removed indentation goes to its start");
        assert_eq!(tab(" \\item |two", true, Some(4)), "\\item |two", "less than a level: what there is");
        assert_eq!(tab("\\item |two", true, Some(4)), "\\item |two", "nothing to take away");
        assert_eq!(tab("      \\item |two", true, None), "  \\item |two", "with tabs, a level of spaces is 4");
    }

    #[test]
    fn indentation_guides_follow_the_text() {
        let text = "\\begin{itemize}\n  \\item one\n\n  \\begin{enumerate}\n    \\item a\n  \\end{enumerate}\n\\end{itemize}\n";
        let (levels, unit) = indent_levels(text, 4);
        assert_eq!(unit, 2, "the file's own step, not the setting");
        assert_eq!(levels, vec![0, 2, 2, 2, 4, 2, 0, 0], "the blank line continues its block");
        let (levels, unit) = indent_levels("a\n\tb\n\t\tc\n", 2);
        assert_eq!((levels, unit), (vec![0, 4, 8, 0], 4), "a tab is 4 columns");
        assert_eq!(indent_levels("no indentation\n", 3).1, 3, "nothing to go by: the setting");
        assert_eq!(indent_levels("a\n b\n", 2).1, 2, "one-space alignment isn't a level");
    }

    #[test]
    fn enter_in_a_list_item_starts_the_next() {
        let list = |body: &str| format!("\\begin{{itemize}}\n{body}\n\\end{{itemize}}");
        // At the end of an item, keeping its indent.
        assert_eq!(enter(&list("  \\item First|")), Some(list("  \\item First\n  \\item |")));
        // In the middle: the rest moves into the new item.
        assert_eq!(enter(&list("\\item First second|")), Some(list("\\item First second\n\\item |")));
        assert_eq!(enter(&list("\\item First |second")), Some(list("\\item First\n\\item |second")));
        // \item[label] and enumerate work too; the new item has no label.
        assert_eq!(enter("\\begin{description}\n\\item[A] x|"), Some("\\begin{description}\n\\item[A] x\n\\item |".into()));
        // A line continuing an item (as the automatic line break makes).
        assert_eq!(enter(&list("  \\item A long item\n    that goes on|")), Some(list("  \\item A long item\n    that goes on\n  \\item |")));
        assert_eq!(enter(&list("\\item a\n% a comment\nmore|")), Some(list("\\item a\n% a comment\nmore\n\\item |")));
    }

    #[test]
    fn enter_on_an_empty_item_leaves_the_list() {
        assert_eq!(enter("\\begin{itemize}\n\\item a\n  \\item |\n\\end{itemize}"), Some("\\begin{itemize}\n\\item a\n|\n\\end{itemize}".into()));
        assert_eq!(enter("\\item a\n\\item|"), Some("\\item a\n|".into()));
    }

    #[test]
    fn enter_outside_an_item_is_a_plain_new_line() {
        assert_eq!(enter("Some text|"), None);
        assert_eq!(enter("\\begin{itemize}|"), None);
        assert_eq!(enter("\\item a\n\\end{itemize}|"), None, "on the \\end line");
        assert_eq!(enter("\\item a\n\\end{itemize}\nAfter the list|"), None);
        assert_eq!(enter("\\item a\n\nNew paragraph|"), None);
        assert_eq!(enter("\\itemsep 2pt|"), None);
        assert_eq!(enter("\\begin{itemize}\n|\\item a"), None, "before the \\item");
        assert_eq!(enter("\\begin{itemize}\n\\it|em a"), None, "inside the \\item");
        assert_eq!(enter("\\item a\n   |text"), None, "nothing before the cursor on the line");
    }
}
