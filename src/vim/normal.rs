//! Normal and visual mode keys: commands with a count, operators and putting
//! text from a register.

use super::*;

impl Vim {
    pub(super) fn normal_key(&mut self, buf: &mut Buffer, key: Key, fx: &mut Vec<Effect>) {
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

    pub(super) fn count_command(&mut self, buf: &mut Buffer, c: char, visual: bool, fx: &mut Vec<Effect>) {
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

    pub(super) fn put(&mut self, buf: &mut Buffer, before: bool, count: usize) {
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
