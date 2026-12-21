//! A vim-style modal editing layer for the LaTeX editor. It works on the
//! raw text and a byte cursor, so it is independent of the UI and fully
//! testable. Supported: Normal / Insert / Visual / Visual-line modes,
//! counts, the d c y > < operators with motions and text objects (iw aw
//! i{ a{ i( i[ i" …), the usual motions, registers, search and a small
//! set of ex commands (:w :q :wq :x :N).

use std::ops::Range;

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

// ----- character and line helpers (byte offsets, always on char boundaries)

fn next_char(t: &str, i: usize) -> usize {
    t[i..].chars().next().map(|c| i + c.len_utf8()).unwrap_or(t.len())
}
fn prev_char(t: &str, i: usize) -> usize {
    t[..i].chars().next_back().map(|c| i - c.len_utf8()).unwrap_or(0)
}
fn char_at(t: &str, i: usize) -> Option<char> {
    t[i..].chars().next()
}
fn line_start(t: &str, i: usize) -> usize {
    t[..i].rfind('\n').map(|p| p + 1).unwrap_or(0)
}
/// Byte index of the '\n' ending the line (or text end).
fn line_end(t: &str, i: usize) -> usize {
    t[i..].find('\n').map(|p| i + p).unwrap_or(t.len())
}
fn col_of(t: &str, i: usize) -> usize {
    t[line_start(t, i)..i].chars().count()
}
fn at_col(t: &str, start: usize, col: usize, allow_eol: bool) -> usize {
    let end = line_end(t, start);
    let mut i = start;
    for _ in 0..col {
        if i >= end {
            break;
        }
        i = next_char(t, i);
    }
    if !allow_eol && i >= end && end > start {
        prev_char(t, end)
    } else {
        i.min(end)
    }
}
fn first_non_blank(t: &str, i: usize) -> usize {
    let s = line_start(t, i);
    let e = line_end(t, i);
    t[s..e].char_indices().find(|(_, c)| !c.is_whitespace()).map(|(k, _)| s + k).unwrap_or(e)
}
/// Start of the line `n` lines below (negative: above), clamped.
fn line_offset(t: &str, i: usize, n: isize) -> usize {
    let mut s = line_start(t, i);
    if n >= 0 {
        for _ in 0..n {
            let e = line_end(t, s);
            if e >= t.len() {
                break;
            }
            s = e + 1;
        }
    } else {
        for _ in 0..(-n) {
            if s == 0 {
                break;
            }
            s = line_start(t, s - 1);
        }
    }
    s
}
/// Keep the normal-mode cursor on a character, not past the line end.
fn clamp_normal(t: &str, i: usize) -> usize {
    let i = i.min(t.len());
    let s = line_start(t, i);
    let e = line_end(t, i);
    if i >= e && e > s { prev_char(t, e) } else { i }
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum Class {
    Space,
    Word,
    Punct,
}
fn class(c: char) -> Class {
    if c.is_whitespace() {
        Class::Space
    } else if c.is_alphanumeric() || c == '_' {
        Class::Word
    } else {
        Class::Punct
    }
}
fn word_forward(t: &str, mut i: usize) -> usize {
    let Some(c) = char_at(t, i) else { return i };
    let k = class(c);
    if k != Class::Space {
        while let Some(c) = char_at(t, i) {
            if class(c) != k {
                break;
            }
            i = next_char(t, i);
        }
    }
    while let Some(c) = char_at(t, i) {
        if !c.is_whitespace() {
            break;
        }
        i = next_char(t, i);
    }
    i
}
fn word_end(t: &str, i: usize) -> usize {
    let mut i = next_char(t, i);
    while let Some(c) = char_at(t, i) {
        if !c.is_whitespace() {
            break;
        }
        i = next_char(t, i);
    }
    let Some(c) = char_at(t, i) else { return prev_char(t, t.len()) };
    let k = class(c);
    loop {
        let n = next_char(t, i);
        match char_at(t, n) {
            Some(c) if class(c) == k => i = n,
            _ => return i,
        }
    }
}
fn word_backward(t: &str, mut i: usize) -> usize {
    while i > 0 {
        let p = prev_char(t, i);
        if !char_at(t, p).is_some_and(char::is_whitespace) {
            break;
        }
        i = p;
    }
    if i == 0 {
        return 0;
    }
    let k = class(char_at(t, prev_char(t, i)).unwrap_or(' '));
    while i > 0 {
        let p = prev_char(t, i);
        if char_at(t, p).map(class) != Some(k) {
            break;
        }
        i = p;
    }
    i
}
fn paragraph(t: &str, i: usize, forward: bool) -> usize {
    let blank = |s: usize| t[s..line_end(t, s)].trim().is_empty();
    let mut s = line_start(t, i);
    // skip blank lines we're on, then find the next blank line
    loop {
        let n = if forward { line_offset(t, s, 1) } else { line_offset(t, s, -1) };
        if n == s {
            return if forward { t.len() } else { 0 };
        }
        s = n;
        if blank(s) {
            let started_on_blank = blank(line_start(t, i));
            if !started_on_blank {
                return s;
            }
        } else if blank(line_start(t, i)) {
            // left the blank block; keep going to the next blank line
            let mut k = s;
            loop {
                let n = if forward { line_offset(t, k, 1) } else { line_offset(t, k, -1) };
                if n == k {
                    return if forward { t.len() } else { 0 };
                }
                k = n;
                if blank(k) {
                    return k;
                }
            }
        }
    }
}
fn matching_bracket(t: &str, i: usize) -> Option<usize> {
    // the first bracket at or after the cursor on this line
    let end = line_end(t, i);
    let (start, c) = t[i..end].char_indices().map(|(k, c)| (i + k, c)).find(|(_, c)| "(){}[]".contains(*c))?;
    let (open, close, fwd) = match c {
        '(' => ('(', ')', true),
        '{' => ('{', '}', true),
        '[' => ('[', ']', true),
        ')' => ('(', ')', false),
        '}' => ('{', '}', false),
        _ => ('[', ']', false),
    };
    let mut depth = 0i32;
    if fwd {
        for (k, ch) in t[start..].char_indices() {
            if ch == open {
                depth += 1;
            } else if ch == close {
                depth -= 1;
                if depth == 0 {
                    return Some(start + k);
                }
            }
        }
    } else {
        for (k, ch) in t[..=start].char_indices().rev() {
            if ch == close {
                depth += 1;
            } else if ch == open {
                depth -= 1;
                if depth == 0 {
                    return Some(k);
                }
            }
        }
    }
    None
}
/// Range of a text object (`iw`, `a{`, …) around `i`.
fn text_object(t: &str, i: usize, around: bool, obj: char) -> Option<Range<usize>> {
    match obj {
        'w' | 'W' => {
            let c = char_at(t, i)?;
            let k = class(c);
            let mut s = i;
            while s > 0 && char_at(t, prev_char(t, s)).map(class) == Some(k) {
                s = prev_char(t, s);
            }
            let mut e = i;
            while char_at(t, e).map(class) == Some(k) && e < line_end(t, i) {
                e = next_char(t, e);
            }
            if around {
                while char_at(t, e).is_some_and(|c| c == ' ' || c == '\t') {
                    e = next_char(t, e);
                }
            }
            Some(s..e)
        }
        '(' | ')' | 'b' | '{' | '}' | 'B' | '[' | ']' | '<' | '>' => {
            let (open, close) = match obj {
                '(' | ')' | 'b' => ('(', ')'),
                '{' | '}' | 'B' => ('{', '}'),
                '[' | ']' => ('[', ']'),
                _ => ('<', '>'),
            };
            // walk back to the enclosing opener
            let mut depth = 0i32;
            let mut s = None;
            let upto = if char_at(t, i) == Some(open) { next_char(t, i) } else { i };
            for (k, ch) in t[..upto].char_indices().rev() {
                if ch == close {
                    depth += 1;
                } else if ch == open {
                    if depth == 0 {
                        s = Some(k);
                        break;
                    }
                    depth -= 1;
                }
            }
            let s = s?;
            let e = matching_bracket(t, s)?;
            Some(if around { s..e + 1 } else { s + 1..e })
        }
        '"' | '\'' | '$' | '`' => {
            let ls = line_start(t, i);
            let le = line_end(t, i);
            let line = &t[ls..le];
            let pos: Vec<usize> = line.char_indices().filter(|(_, c)| *c == obj).map(|(k, _)| ls + k).collect();
            let pair = pos.chunks(2).find(|p| p.len() == 2 && p[0] <= i && i <= p[1])?;
            Some(if around { pair[0]..pair[1] + 1 } else { pair[0] + 1..pair[1] })
        }
        _ => None,
    }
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

    /// Motion for `c` (and `count` repetitions), if `c` is a motion key.
    fn motion(&mut self, t: &str, cur: usize, c: char, count: usize) -> Option<Motion> {
        let m = |to, linewise, inclusive| Some(Motion { to, linewise, inclusive });
        let col = self.want_col.unwrap_or_else(|| col_of(t, cur));
        match c {
            'h' => {
                let s = line_start(t, cur);
                let mut i = cur;
                for _ in 0..count {
                    if i > s {
                        i = prev_char(t, i);
                    }
                }
                m(i, false, false)
            }
            'l' | ' ' => {
                let e = line_end(t, cur);
                let mut i = cur;
                for _ in 0..count {
                    if i < e {
                        i = next_char(t, i);
                    }
                }
                m(i, false, false)
            }
            'j' | 'k' => {
                let n = if c == 'j' { count as isize } else { -(count as isize) };
                let s = line_offset(t, cur, n);
                self.want_col = Some(col);
                m(at_col(t, s, col, false), true, false)
            }
            'w' | 'W' => {
                let mut i = cur;
                for _ in 0..count {
                    i = word_forward(t, i);
                }
                m(i, false, false)
            }
            'b' | 'B' => {
                let mut i = cur;
                for _ in 0..count {
                    i = word_backward(t, i);
                }
                m(i, false, false)
            }
            'e' | 'E' => {
                let mut i = cur;
                for _ in 0..count {
                    i = word_end(t, i);
                }
                m(i, false, true)
            }
            '0' => m(line_start(t, cur), false, false),
            '^' => m(first_non_blank(t, cur), false, false),
            '$' => {
                let s = line_offset(t, cur, count as isize - 1);
                let e = line_end(t, s);
                m(if e > line_start(t, s) { prev_char(t, e) } else { e }, false, true)
            }
            'G' => {
                let s = match self.count {
                    Some(_) => line_offset(t, 0, count as isize - 1),
                    None => line_start(t, t.len()),
                };
                m(first_non_blank(t, s), true, false)
            }
            '}' => {
                let mut i = cur;
                for _ in 0..count {
                    i = paragraph(t, i, true);
                }
                m(i, false, false)
            }
            '{' => {
                let mut i = cur;
                for _ in 0..count {
                    i = paragraph(t, i, false);
                }
                m(i, false, false)
            }
            '%' => matching_bracket(t, cur).map(|to| Motion { to, linewise: false, inclusive: true }),
            ';' | ',' => {
                let (kind, ch) = self.last_find?;
                let kind = if c == ',' {
                    match kind {
                        'f' => 'F',
                        'F' => 'f',
                        't' => 'T',
                        _ => 't',
                    }
                } else {
                    kind
                };
                self.find_char(t, cur, kind, ch, count)
            }
            _ => None,
        }
    }

    fn find_char(&self, t: &str, cur: usize, kind: char, ch: char, count: usize) -> Option<Motion> {
        let (s, e) = (line_start(t, cur), line_end(t, cur));
        let mut i = cur;
        for _ in 0..count {
            let found = if kind == 'f' || kind == 't' {
                let from = next_char(t, if kind == 't' { next_char(t, i).min(e) } else { i });
                t[from.min(e)..e].find(ch).map(|k| from.min(e) + k)
            } else {
                let upto = if kind == 'T' { prev_char(t, i).max(s) } else { i };
                t[s..upto].rfind(ch).map(|k| s + k)
            }?;
            i = found;
        }
        let to = match kind {
            't' => prev_char(t, i),
            'T' => next_char(t, i),
            _ => i,
        };
        Some(Motion { to, linewise: false, inclusive: kind == 'f' || kind == 't' })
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

    fn normal_key(&mut self, buf: &mut Buffer, key: Key, fx: &mut Vec<Effect>) {
        let visual = matches!(self.mode, Mode::Visual | Mode::VisualLine);
        let c = match key {
            Key::Esc => {
                if visual {
                    self.mode = Mode::Normal;
                }
                self.reset_pending();
                return;
            }
            Key::Enter => 'j',
            Key::Backspace => 'h',
            Key::Ctrl('r') => {
                fx.push(Effect::Redo);
                return;
            }
            Key::Ctrl(d @ ('d' | 'u')) => {
                let n = self.half_page as isize;
                let s = line_offset(buf.text, buf.cursor, if d == 'd' { n } else { -n });
                buf.cursor = first_non_blank(buf.text, s);
                return;
            }
            Key::Ctrl(_) => return,
            Key::Char(c) => c,
        };

        // A character argument (f x, r x, text object i( …).
        if let Some(a) = self.awaiting.take() {
            match a {
                'f' | 't' | 'F' | 'T' => {
                    self.last_find = Some((a, c));
                    let count = self.take_count();
                    if let Some(m) = self.find_char(buf.text, buf.cursor, a, c, count) {
                        self.finish_motion(buf, m, fx);
                    } else {
                        self.reset_pending();
                    }
                }
                'r' => {
                    let count = self.take_count();
                    let end = line_end(buf.text, buf.cursor);
                    let mut e = buf.cursor;
                    for _ in 0..count {
                        e = next_char(buf.text, e);
                    }
                    if e <= end && buf.cursor < end {
                        let rep: String = std::iter::repeat_n(c, buf.text[buf.cursor..e].chars().count()).collect();
                        buf.text.replace_range(buf.cursor..e, &rep);
                    }
                }
                'g' => match c {
                    'g' => {
                        let count = self.count.take().unwrap_or(1);
                        let s = line_offset(buf.text, 0, count as isize - 1);
                        let m = Motion { to: first_non_blank(buf.text, s), linewise: true, inclusive: false };
                        self.finish_motion(buf, m, fx);
                    }
                    'u' | 'U' | '~' => {
                        // gu / gU / g~ operators
                        self.op = Some(c);
                    }
                    _ => self.reset_pending(),
                },
                'i' | 'a' => {
                    if let Some(r) = text_object(buf.text, buf.cursor, a == 'a', c) {
                        if visual {
                            self.visual_anchor = r.start;
                            buf.cursor = prev_char(buf.text, r.end).max(r.start);
                        } else if let Some(op) = self.op.take() {
                            self.apply_op(buf, op, r, false, fx);
                        }
                    }
                    self.reset_pending();
                }
                _ => self.reset_pending(),
            }
            if self.mode == Mode::Normal {
                buf.cursor = clamp_normal(buf.text, buf.cursor);
            }
            return;
        }

        // Counts.
        if c.is_ascii_digit() && (c != '0' || self.count.is_some()) {
            let d = c.to_digit(10).unwrap() as usize;
            self.count = Some(self.count.unwrap_or(0).saturating_mul(10).saturating_add(d).min(100_000));
            return;
        }

        if matches!(c, 'f' | 't' | 'F' | 'T' | 'r' | 'g') {
            self.awaiting = Some(c);
            return;
        }
        if (self.op.is_some() || visual) && matches!(c, 'i' | 'a') {
            self.awaiting = Some(c);
            return;
        }

        // Operators: d c y > < (doubled: whole lines).
        if matches!(c, 'd' | 'c' | 'y' | '>' | '<') && !visual {
            if self.op == Some(c) {
                let count = self.op_count.take().unwrap_or(1) * self.take_count();
                let s = line_start(buf.text, buf.cursor);
                let last = line_offset(buf.text, s, count as isize - 1);
                let range = s..(line_end(buf.text, last) + 1).min(buf.text.len());
                self.op = None;
                self.apply_op(buf, c, range, true, fx);
                if self.mode == Mode::Normal {
                    buf.cursor = clamp_normal(buf.text, buf.cursor);
                }
            } else {
                self.op = Some(c);
                self.op_count = self.count.take();
            }
            return;
        }
        if self.op.is_some() && matches!(self.op, Some('u' | 'U' | '~')) && c == self.op.unwrap() {
            // guu, gUU, g~~: whole line
            let op = self.op.take().unwrap();
            let s = line_start(buf.text, buf.cursor);
            let e = line_end(buf.text, buf.cursor);
            self.apply_op(buf, op, s..e, false, fx);
            return;
        }

        // `cw` changes to the end of the word, like `ce`.
        let motion_key = if self.op == Some('c') && (c == 'w' || c == 'W') && char_at(buf.text, buf.cursor).is_some_and(|ch| !ch.is_whitespace()) {
            'e'
        } else {
            c
        };
        let count = self.op_count.unwrap_or(1) * self.count.unwrap_or(1);
        if let Some(m) = self.motion(buf.text, buf.cursor, motion_key, count) {
            self.count = None;
            if !matches!(c, 'j' | 'k') {
                self.want_col = None;
            }
            // `dw` on the last word of a line stops at the line end
            let m = if self.op.is_some() && (c == 'w' || c == 'W') && !m.linewise {
                let e = line_end(buf.text, buf.cursor);
                if m.to > e && buf.cursor < e { Motion { to: e, ..m } } else { m }
            } else {
                m
            };
            self.finish_motion(buf, m, fx);
            return;
        }
        self.count_command(buf, c, visual, fx);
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

    fn count_command(&mut self, buf: &mut Buffer, c: char, visual: bool, fx: &mut Vec<Effect>) {
        let count = self.take_count();
        self.op = None;
        self.op_count = None;
        self.want_col = None;

        if visual {
            let sel = self.selection(buf.text, buf.cursor).unwrap_or(buf.cursor..buf.cursor);
            let linewise = self.mode == Mode::VisualLine;
            match c {
                'v' | 'V' => {
                    let target = if c == 'v' { Mode::Visual } else { Mode::VisualLine };
                    self.mode = if self.mode == target { Mode::Normal } else { target };
                }
                'o' => std::mem::swap(&mut self.visual_anchor, &mut buf.cursor),
                'd' | 'x' | 'X' | 'D' => {
                    self.mode = Mode::Normal;
                    self.apply_op(buf, 'd', sel, linewise, fx);
                }
                'c' | 's' | 'S' | 'C' => {
                    self.mode = Mode::Normal;
                    self.apply_op(buf, 'c', sel, linewise, fx);
                }
                'y' | 'Y' => {
                    self.mode = Mode::Normal;
                    self.apply_op(buf, 'y', sel, linewise, fx);
                }
                '>' | '<' => {
                    self.mode = Mode::Normal;
                    self.apply_op(buf, c, sel, true, fx);
                }
                '~' | 'u' | 'U' => {
                    self.mode = Mode::Normal;
                    self.apply_op(buf, c, sel, false, fx);
                }
                'p' | 'P' => {
                    let reg = self.register.clone();
                    self.mode = Mode::Normal;
                    self.apply_op(buf, 'd', sel, linewise, fx);
                    self.register = reg;
                    self.put(buf, true, 1);
                }
                ':' => self.command = Some(":".into()),
                _ => {}
            }
            if self.mode == Mode::Normal {
                buf.cursor = clamp_normal(buf.text, buf.cursor);
            }
            return;
        }

        let t = &mut *buf.text;
        match c {
            'i' => self.enter_insert(fx),
            'a' => {
                if buf.cursor < line_end(t, buf.cursor) {
                    buf.cursor = next_char(t, buf.cursor);
                }
                self.enter_insert(fx);
            }
            'I' => {
                buf.cursor = first_non_blank(t, buf.cursor);
                self.enter_insert(fx);
            }
            'A' => {
                buf.cursor = line_end(t, buf.cursor);
                self.enter_insert(fx);
            }
            'o' | 'O' => {
                let s = line_start(t, buf.cursor);
                let indent: String = t[s..].chars().take_while(|c| *c == ' ' || *c == '\t').collect();
                if c == 'o' {
                    let e = line_end(t, buf.cursor);
                    t.insert_str(e, &format!("\n{indent}"));
                    buf.cursor = e + 1 + indent.len();
                } else {
                    t.insert_str(s, &format!("{indent}\n"));
                    buf.cursor = s + indent.len();
                }
                self.enter_insert(fx);
            }
            'v' => {
                self.mode = Mode::Visual;
                self.visual_anchor = buf.cursor;
            }
            'V' => {
                self.mode = Mode::VisualLine;
                self.visual_anchor = buf.cursor;
            }
            'x' | 'X' => {
                let (s, e) = (line_start(t, buf.cursor), line_end(t, buf.cursor));
                let range = if c == 'x' {
                    let mut end = buf.cursor;
                    for _ in 0..count {
                        if end < e {
                            end = next_char(t, end);
                        }
                    }
                    buf.cursor..end
                } else {
                    let mut start = buf.cursor;
                    for _ in 0..count {
                        if start > s {
                            start = prev_char(t, start);
                        }
                    }
                    start..buf.cursor
                };
                if !range.is_empty() {
                    self.apply_op(buf, 'd', range, false, fx);
                }
            }
            's' => {
                let e = line_end(t, buf.cursor);
                let mut end = buf.cursor;
                for _ in 0..count {
                    if end < e {
                        end = next_char(t, end);
                    }
                }
                self.apply_op(buf, 'c', buf.cursor..end, false, fx);
            }
            'S' => {
                let s = line_start(t, buf.cursor);
                let e = (line_end(t, buf.cursor) + 1).min(t.len());
                self.apply_op(buf, 'c', s..e, true, fx);
            }
            'D' | 'C' => {
                let last = line_offset(t, buf.cursor, count as isize - 1);
                let range = buf.cursor..line_end(t, last);
                self.apply_op(buf, if c == 'D' { 'd' } else { 'c' }, range, false, fx);
            }
            'Y' => {
                let s = line_start(t, buf.cursor);
                let last = line_offset(t, s, count as isize - 1);
                let range = s..(line_end(t, last) + 1).min(t.len());
                let keep = buf.cursor;
                self.apply_op(buf, 'y', range, true, fx);
                buf.cursor = keep;
            }
            'p' => self.put(buf, false, count),
            'P' => self.put(buf, true, count),
            'J' => {
                for _ in 0..count.max(1) {
                    let e = line_end(buf.text, buf.cursor);
                    if e >= buf.text.len() {
                        break;
                    }
                    let mut next = e + 1;
                    while buf.text[next..].starts_with([' ', '\t']) {
                        next += 1;
                    }
                    let joiner = if buf.text[next..].starts_with('\n') || buf.text[..e].ends_with(' ') || next >= buf.text.len() { "" } else { " " };
                    buf.text.replace_range(e..next, joiner);
                    buf.cursor = e;
                }
            }
            '~' => {
                let e = line_end(t, buf.cursor);
                let mut end = buf.cursor;
                for _ in 0..count {
                    if end < e {
                        end = next_char(t, end);
                    }
                }
                let start = buf.cursor;
                self.apply_op(buf, '~', start..end, false, fx);
                buf.cursor = end;
            }
            'u' => fx.push(Effect::Undo),
            ':' => self.command = Some(":".into()),
            '/' => self.command = Some("/".into()),
            '?' => self.command = Some("?".into()),
            'n' => {
                for _ in 0..count {
                    self.search_next(buf, false);
                }
            }
            'N' => {
                for _ in 0..count {
                    self.search_next(buf, true);
                }
            }
            '*' | '#' => {
                if let Some(r) = text_object(buf.text, buf.cursor, false, 'w') {
                    let word = buf.text[r.clone()].to_string();
                    if !word.trim().is_empty() {
                        buf.cursor = r.start;
                        self.search(buf, word, c == '#');
                    }
                }
            }
            _ => {}
        }
        if self.mode == Mode::Normal {
            buf.cursor = clamp_normal(buf.text, buf.cursor);
        }
    }

    fn put(&mut self, buf: &mut Buffer, before: bool, count: usize) {
        let reg = self.register.clone();
        if reg.text.is_empty() {
            return;
        }
        let text = reg.text.repeat(count.max(1));
        let t = &mut *buf.text;
        if reg.linewise {
            let mut block = text;
            if !block.ends_with('\n') {
                block.push('\n');
            }
            let at = if before {
                line_start(t, buf.cursor)
            } else {
                let e = line_end(t, buf.cursor);
                if e >= t.len() {
                    t.push('\n');
                    block.pop();
                    t.len()
                } else {
                    e + 1
                }
            };
            t.insert_str(at, &block);
            buf.cursor = first_non_blank(t, at);
        } else {
            let at = if before || buf.cursor >= line_end(t, buf.cursor) { buf.cursor } else { next_char(t, buf.cursor) };
            t.insert_str(at, &text);
            buf.cursor = prev_char(t, at + text.len()).max(at);
        }
    }
}

#[cfg(test)]
mod tests;
