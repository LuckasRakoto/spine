//! Where the cursor goes: characters, lines, words, paragraphs, matching
//! brackets, text objects (iw, a(, …) and vim's motions built on them.

use super::*;

// ----- character and line helpers (byte offsets, always on char boundaries)

pub(super) fn next_char(t: &str, i: usize) -> usize {
    t[i..].chars().next().map(|c| i + c.len_utf8()).unwrap_or(t.len())
}

pub(super) fn prev_char(t: &str, i: usize) -> usize {
    t[..i].chars().next_back().map(|c| i - c.len_utf8()).unwrap_or(0)
}

pub(super) fn char_at(t: &str, i: usize) -> Option<char> {
    t[i..].chars().next()
}

pub(super) fn line_start(t: &str, i: usize) -> usize {
    t[..i].rfind('\n').map(|p| p + 1).unwrap_or(0)
}

/// Byte index of the '\n' ending the line (or text end).
pub(super) fn line_end(t: &str, i: usize) -> usize {
    t[i..].find('\n').map(|p| i + p).unwrap_or(t.len())
}

pub(super) fn col_of(t: &str, i: usize) -> usize {
    t[line_start(t, i)..i].chars().count()
}

pub(super) fn at_col(t: &str, start: usize, col: usize, allow_eol: bool) -> usize {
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

pub(super) fn first_non_blank(t: &str, i: usize) -> usize {
    let s = line_start(t, i);
    let e = line_end(t, i);
    t[s..e].char_indices().find(|(_, c)| !c.is_whitespace()).map(|(k, _)| s + k).unwrap_or(e)
}

/// Start of the line `n` lines below (negative: above), clamped.
pub(super) fn line_offset(t: &str, i: usize, n: isize) -> usize {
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
pub(super) fn clamp_normal(t: &str, i: usize) -> usize {
    let i = i.min(t.len());
    let s = line_start(t, i);
    let e = line_end(t, i);
    if i >= e && e > s { prev_char(t, e) } else { i }
}

#[derive(PartialEq, Eq, Clone, Copy)]
pub(super) enum Class {
    Space,
    Word,
    Punct,
}

pub(super) fn class(c: char) -> Class {
    if c.is_whitespace() {
        Class::Space
    } else if c.is_alphanumeric() || c == '_' {
        Class::Word
    } else {
        Class::Punct
    }
}

pub(super) fn word_forward(t: &str, mut i: usize) -> usize {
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

pub(super) fn word_end(t: &str, i: usize) -> usize {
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

pub(super) fn word_backward(t: &str, mut i: usize) -> usize {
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

pub(super) fn paragraph(t: &str, i: usize, forward: bool) -> usize {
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

pub(super) fn matching_bracket(t: &str, i: usize) -> Option<usize> {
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
pub(super) fn text_object(t: &str, i: usize, around: bool, obj: char) -> Option<Range<usize>> {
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

impl Vim {
    /// Motion for `c` (and `count` repetitions), if `c` is a motion key.
    pub(super) fn motion(&mut self, t: &str, cur: usize, c: char, count: usize) -> Option<Motion> {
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

    pub(super) fn find_char(&self, t: &str, cur: usize, kind: char, ch: char, count: usize) -> Option<Motion> {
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
}
