//! A vim-style modal editing layer for the LaTeX editor. It works on the
//! raw text and a byte cursor, so it is independent of the UI and fully
//! testable. Supported: Normal / Insert / Visual / Visual-line modes,
//! counts, the d c y > < operators with motions and text objects (iw aw
//! i{ a{ i( i[ i" …), the usual motions, registers, search and a small
//! set of ex commands (:w :q :wq :x :N).

use std::ops::Range;

mod motions;
mod normal;

use motions::{char_at, clamp_normal, first_non_blank, line_end, line_offset, line_start, next_char, prev_char, text_object};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Normal,
    Insert,
    Visual,
    VisualLine,
}

/// Input the vim layer understands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Esc,
    Enter,
    Backspace,
    /// Ctrl+R (redo), Ctrl+D / Ctrl+U (half page).
    Ctrl(char),
}

/// Things the editor has to do for the vim layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    Undo,
    Redo,
    Save,
    Close,
    SaveAndClose,
    /// Text was yanked or deleted: offer it to the system clipboard.
    Yanked(String),
    /// An ex command that isn't supported.
    Message(String),
    /// Start a new undo step (entering/leaving insert mode).
    BreakUndo,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Register {
    text: String,
    linewise: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Vim {
    pub mode: Mode,
    count: Option<usize>,
    op: Option<char>,
    op_count: Option<usize>,
    /// Waiting for a character after f t F T r, or g, or i/a (text object).
    awaiting: Option<char>,
    register: Register,
    visual_anchor: usize,
    /// Column to keep when moving up/down.
    want_col: Option<usize>,
    /// ":" or "/" command being typed.
    pub command: Option<String>,
    last_search: Option<(String, bool)>,
    last_find: Option<(char, char)>,
    /// Rows moved by Ctrl+D / Ctrl+U.
    pub half_page: usize,
}

/// The text state the vim layer edits.
pub struct Buffer<'a> {
    pub text: &'a mut String,
    pub cursor: usize,
}

/// What a motion covers when used with an operator.
#[derive(Debug, Clone, Copy)]
struct Motion {
    to: usize,
    linewise: bool,
    inclusive: bool,
}

impl Vim {
    pub fn new() -> Self {
        Vim { half_page: 15, ..Default::default() }
    }

    /// The user moved the caret outside vim (click, arrow keys). In normal
    /// mode it must not rest past the end of a line.
    pub fn cursor_moved_by_user(&mut self, _t: &str, _cursor: usize) {
        self.want_col = None;
    }

    /// Mode, pending keys or the command line, as one line (for tests).
    #[cfg(test)]
    pub fn status(&self) -> String {
        if let Some(c) = &self.command {
            return c.clone();
        }
        let pending = self.pending();
        let mode = self.mode_name();
        if pending.is_empty() { format!("-- {mode} --") } else { format!("-- {mode} --  {pending}") }
    }

    /// The mode's name, as vim shows it ("NORMAL", "INSERT", …).
    pub fn mode_name(&self) -> &'static str {
        match self.mode {
            Mode::Normal => "NORMAL",
            Mode::Insert => "INSERT",
            Mode::Visual => "VISUAL",
            Mode::VisualLine => "VISUAL LINE",
        }
    }

    /// Keys typed so far that don't make a full command yet: a count, an
    /// operator, or a key waiting for its argument ("2d", "f", "ci").
    pub fn pending(&self) -> String {
        let num = |n: Option<usize>| n.map(|c| c.to_string());
        [num(self.op_count), self.op.map(String::from), num(self.count), self.awaiting.map(String::from)]
            .into_iter()
            .flatten()
            .collect()
    }

    /// Whether `key` would paste (p / P) rather than be the argument of
    /// another command (`rp`, `fp`, …), so the editor knows to fetch the
    /// system clipboard first.
    pub fn wants_put(&self, key: Key) -> bool {
        matches!(key, Key::Char('p' | 'P')) && self.command.is_none() && self.mode != Mode::Insert && self.awaiting.is_none() && self.op.is_none()
    }

    /// Text on the system clipboard. When it isn't what vim last yanked,
    /// something outside copied it, and p / P put that instead. Text that
    /// ends with a line break pastes as whole lines.
    pub fn set_clipboard(&mut self, text: &str) {
        let text = text.replace("\r\n", "\n");
        if text.is_empty() || text == self.register.text {
            return;
        }
        let linewise = text.ends_with('\n');
        self.register = Register { text, linewise };
    }

    /// Selection to show (byte range), in visual modes.
    pub fn selection(&self, t: &str, cursor: usize) -> Option<Range<usize>> {
        match self.mode {
            Mode::Visual => {
                let (a, b) = (self.visual_anchor.min(cursor), self.visual_anchor.max(cursor));
                Some(a..next_char(t, b).min(t.len()))
            }
            Mode::VisualLine => {
                let (a, b) = (self.visual_anchor.min(cursor), self.visual_anchor.max(cursor));
                Some(line_start(t, a)..(line_end(t, b) + 1).min(t.len()))
            }
            _ => None,
        }
    }

    fn take_count(&mut self) -> usize {
        self.count.take().unwrap_or(1)
    }

    fn reset_pending(&mut self) {
        self.count = None;
        self.op = None;
        self.op_count = None;
        self.awaiting = None;
    }

    /// Switch to insert mode from outside (e.g. after inserting a snippet,
    /// so its stops can be typed into).
    pub fn start_insert(&mut self) {
        self.mode = Mode::Insert;
        self.reset_pending();
    }

    fn enter_insert(&mut self, effects: &mut Vec<Effect>) {
        self.mode = Mode::Insert;
        self.reset_pending();
        effects.push(Effect::BreakUndo);
    }

    /// Handle one key. Returns what the editor must do.
    pub fn key(&mut self, buf: &mut Buffer, key: Key) -> Vec<Effect> {
        let mut fx = Vec::new();
        buf.cursor = buf.cursor.min(buf.text.len());
        if self.command.is_some() {
            self.command_key(buf, key, &mut fx);
            return fx;
        }
        match self.mode {
            Mode::Insert => {
                if key == Key::Esc {
                    self.mode = Mode::Normal;
                    if buf.cursor > line_start(buf.text, buf.cursor) {
                        buf.cursor = prev_char(buf.text, buf.cursor);
                    }
                    fx.push(Effect::BreakUndo);
                }
            }
            Mode::Normal | Mode::Visual | Mode::VisualLine => self.normal_key(buf, key, &mut fx),
        }
        fx
    }

    fn command_key(&mut self, buf: &mut Buffer, key: Key, fx: &mut Vec<Effect>) {
        let cmd = self.command.as_mut().unwrap();
        match key {
            Key::Esc => self.command = None,
            Key::Backspace => {
                cmd.pop();
                if cmd.is_empty() {
                    self.command = None;
                }
            }
            Key::Char(c) => cmd.push(c),
            Key::Enter => {
                let cmd = self.command.take().unwrap_or_default();
                if let Some(q) = cmd.strip_prefix('/') {
                    self.search(buf, q.to_string(), false);
                } else if let Some(q) = cmd.strip_prefix('?') {
                    self.search(buf, q.to_string(), true);
                } else if let Some(ex) = cmd.strip_prefix(':') {
                    match ex.trim() {
                        "w" => fx.push(Effect::Save),
                        "q" | "q!" => fx.push(Effect::Close),
                        "wq" | "x" => fx.push(Effect::SaveAndClose),
                        "" => {}
                        n if n.chars().all(|c| c.is_ascii_digit()) => {
                            let line = n.parse::<usize>().unwrap_or(1).max(1);
                            buf.cursor = first_non_blank(buf.text, line_offset(buf.text, 0, line as isize - 1));
                        }
                        other => fx.push(Effect::Message(format!("Not supported: :{other}"))),
                    }
                }
            }
            Key::Ctrl(_) => {}
        }
    }

    fn search(&mut self, buf: &mut Buffer, q: String, backwards: bool) {
        let q = if q.is_empty() { self.last_search.as_ref().map(|s| s.0.clone()).unwrap_or_default() } else { q };
        if q.is_empty() {
            return;
        }
        self.last_search = Some((q.clone(), backwards));
        self.search_next(buf, false);
    }

    fn search_next(&mut self, buf: &mut Buffer, reverse: bool) {
        let Some((q, back)) = self.last_search.clone() else { return };
        let backwards = back != reverse;
        let from = if backwards { buf.cursor } else { next_char(buf.text, buf.cursor) };
        if let Some(r) = crate::editor::find(buf.text, &q, from, true, backwards) {
            buf.cursor = r.start;
        }
    }

    /// Apply operator `op` over `range`.
    fn apply_op(&mut self, buf: &mut Buffer, op: char, range: Range<usize>, linewise: bool, fx: &mut Vec<Effect>) {
        let t = &mut *buf.text;
        let range = range.start.min(t.len())..range.end.min(t.len());
        match op {
            'y' => {
                self.register = Register { text: t[range.clone()].to_string(), linewise };
                fx.push(Effect::Yanked(self.register.text.clone()));
                buf.cursor = range.start;
            }
            'd' | 'c' => {
                let mut range = range;
                // deleting the last line linewise also takes the newline before it
                if linewise && range.end == t.len() && range.start > 0 && !t[range.clone()].ends_with('\n') {
                    range.start -= 1;
                }
                let mut removed = t[range.clone()].to_string();
                if linewise && !removed.ends_with('\n') {
                    removed = format!("{}\n", removed.trim_start_matches('\n'));
                }
                self.register = Register { text: removed.clone(), linewise };
                fx.push(Effect::Yanked(removed));
                if op == 'c' && linewise {
                    // keep one empty line (with the indent) to type into
                    let indent: String = t[range.clone()].chars().take_while(|c| *c == ' ' || *c == '\t').collect();
                    let end = if t[range.clone()].ends_with('\n') { range.end - 1 } else { range.end };
                    t.replace_range(range.start..end, &indent);
                    buf.cursor = range.start + indent.len();
                } else {
                    t.replace_range(range.clone(), "");
                    buf.cursor = range.start.min(t.len());
                    if linewise {
                        buf.cursor = first_non_blank(t, buf.cursor.min(t.len()));
                    }
                }
                if op == 'c' {
                    self.enter_insert(fx);
                }
            }
            '>' | '<' => {
                let start = line_start(t, range.start);
                let mut out = String::new();
                let block = &t[start..range.end.max(start)];
                for line in block.split_inclusive('\n') {
                    if op == '>' {
                        if !line.trim().is_empty() {
                            out.push_str("  ");
                        }
                        out.push_str(line);
                    } else {
                        let strip = line.chars().take(2).take_while(|c| *c == ' ').count();
                        let strip = if strip == 0 && line.starts_with('\t') { 1 } else { strip };
                        out.push_str(&line[strip..]);
                    }
                }
                t.replace_range(start..range.end.max(start), &out);
                buf.cursor = first_non_blank(t, start);
            }
            '~' | 'u' | 'U' => {
                let s: String = t[range.clone()]
                    .chars()
                    .map(|c| match op {
                        'u' => c.to_lowercase().next().unwrap_or(c),
                        'U' => c.to_uppercase().next().unwrap_or(c),
                        _ if c.is_uppercase() => c.to_lowercase().next().unwrap_or(c),
                        _ => c.to_uppercase().next().unwrap_or(c),
                    })
                    .collect();
                t.replace_range(range.clone(), &s);
                buf.cursor = range.start;
            }
            _ => {}
        }
    }

    /// Byte range covered by a motion from `cur`.
    fn motion_range(t: &str, cur: usize, m: Motion) -> Range<usize> {
        if m.linewise {
            let (a, b) = (cur.min(m.to), cur.max(m.to));
            line_start(t, a)..(line_end(t, b) + 1).min(t.len())
        } else {
            let (a, b) = (cur.min(m.to), cur.max(m.to));
            let b = if m.inclusive { next_char(t, b) } else { b };
            a..b.min(t.len())
        }
    }

    /// Move the cursor, or apply the pending operator over the motion.
    fn finish_motion(&mut self, buf: &mut Buffer, m: Motion, fx: &mut Vec<Effect>) {
        if let Some(op) = self.op.take() {
            self.op_count = None;
            let range = Self::motion_range(buf.text, buf.cursor, m);
            self.apply_op(buf, op, range, m.linewise, fx);
        } else {
            buf.cursor = m.to;
        }
        self.reset_pending();
        if self.mode == Mode::Normal {
            buf.cursor = clamp_normal(buf.text, buf.cursor);
        }
    }
}

#[cfg(test)]
mod tests;
