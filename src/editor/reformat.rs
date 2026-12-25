//! "Format document": tidies the layout of a whole `.tex` file without
//! touching what it says. Lines are indented by the environments, displayed
//! math and multi-line braces they are in, trailing spaces go, and blank
//! lines never come more than one at a time. Line breaks stay where they
//! are, and so does everything inside verbatim and code environments.

use super::indent::indent_columns;
use super::*;

mod verbatim;

pub(crate) use verbatim::verbatim_environments;

/// Something open around a line.
#[derive(Clone, Debug, PartialEq)]
enum Kind {
    Env(String),
    Brace,
    /// A `[` at the end of a line, for options written over several lines.
    Bracket,
    /// `\[`
    Math,
    /// `$$`
    Dollars,
    /// The text of an `\item`, up to the next one.
    Item,
}

#[derive(Clone, Debug)]
struct Open {
    kind: Kind,
    line: usize,
    /// Certainly has lines of its own (`\caption{` then a new line), unlike a
    /// brace with text after it, which may only be a paragraph that wraps.
    block: bool,
    /// Whether the lines inside go one level in.
    indents: bool,
}

/// What a line leads to.
enum Next {
    Line,
    /// A verbatim environment starts: nothing changes up to its end.
    Verbatim(String),
    /// `\end{document}`: TeX reads no further.
    End,
}

/// Can "Format document" be used on this file? Packages and classes are
/// left out: they're programs, with a layout of their own.
pub(super) fn formats(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| ["tex", "ltx", "tikz"].contains(&e.to_ascii_lowercase().as_str()))
}

/// Format `text`, a level of indentation being `unit`. `verbatim` names the
/// project's own code environments, besides the well-known ones. Returns the
/// new text and where `cursor` (bytes) is in it.
pub(super) fn format_document(text: &str, cursor: usize, unit: &str, verbatim: &[String]) -> (String, usize) {
    let (mut text, mut cursor) = (text.to_string(), cursor.min(text.len()));
    // One pass settles nearly every file. The next ones are for odd nestings,
    // so that formatting twice never gives something else.
    for _ in 0..4 {
        let (new, at) = pass(&text, cursor, unit, verbatim);
        let done = new == text;
        (text, cursor) = (new, at);
        if done {
            break;
        }
    }
    (text, cursor)
}

fn pass(text: &str, cursor: usize, unit: &str, verbatim: &[String]) -> (String, usize) {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out = String::with_capacity(text.len());
    let mut new_cursor = None;
    let mut stack: Vec<Open> = Vec::new();
    let mut in_verbatim: Option<String> = None;
    // Blank lines are written with the line after them, as one.
    let (mut blank, mut cursor_in_blank) = (false, false);
    let mut start = 0;
    for (n, &line) in lines.iter().enumerate() {
        let here = (start..=start + line.len()).contains(&cursor).then(|| cursor - start);
        start += line.len() + 1;
        let next;
        if let Some(env) = in_verbatim.take() {
            if let Some(at) = here {
                new_cursor = Some(out.len() + at);
            }
            out.push_str(line);
            out.push('\n');
            let end = format!("\\end{{{env}}}");
            let Some(at) = line.find(&end) else {
                in_verbatim = Some(env);
                continue;
            };
            next = scan(&lines, n, at + end.len(), &mut stack, verbatim).1;
        } else {
            let body = line.trim_matches([' ', '\t', '\r']);
            if body.is_empty() {
                // A blank line can't be in displayed math: it was never closed.
                stack.retain(|o| !matches!(o.kind, Kind::Math | Kind::Dollars));
                blank = true;
                cursor_in_blank |= here.is_some();
                continue;
            }
            if blank && !out.is_empty() {
                if cursor_in_blank {
                    new_cursor = Some(out.len());
                }
                out.push('\n');
            } else if cursor_in_blank {
                new_cursor = Some(0);
            }
            (blank, cursor_in_blank) = (false, false);
            let lead = line.len() - line.trim_start_matches([' ', '\t', '\r']).len();
            let level;
            (level, next) = scan(&lines, n, lead, &mut stack, verbatim);
            let line_at = out.len();
            for _ in 0..level {
                out.push_str(unit);
            }
            let body_at = out.len();
            out.push_str(body);
            // `\ ` at the end of a line is a space of its own.
            if line[lead + body.len()..].starts_with(' ') && (body.len() - body.trim_end_matches('\\').len()) % 2 == 1 {
                out.push(' ');
            }
            if let Some(at) = here {
                // In the indentation: at the same place, if there still is one.
                new_cursor = Some(if at < lead { (line_at + at).min(body_at) } else { (body_at + at - lead).min(out.len()) });
            }
            out.push('\n');
        }
        match next {
            Next::Line => {}
            Next::Verbatim(env) => in_verbatim = Some(env),
            Next::End => {
                if !text[start.min(text.len())..].trim().is_empty() {
                    let kept = out.len();
                    out.push_str(&text[start..]);
                    if cursor >= start {
                        new_cursor = Some(kept + cursor - start);
                    }
                    return (out, new_cursor.unwrap_or(0));
                }
            }
        }
    }
    let end = out.len();
    (out, new_cursor.filter(|_| !cursor_in_blank).unwrap_or(end))
}

/// How many levels in the inside of `stack` is. What opened on the same line
/// counts once.
fn level(stack: &[Open]) -> usize {
    let mut lines: Vec<usize> = stack.iter().filter(|o| o.indents).map(|o| o.line).collect();
    lines.dedup();
    lines.len()
}

/// Close the innermost `kind`, and what was left open in it. Nothing if none
/// is open (it's opened in another file, or the document has a mistake).
fn close(stack: &mut Vec<Open>, kind: &Kind) {
    if let Some(i) = stack.iter().rposition(|o| o.kind == *kind) {
        stack.truncate(i);
    }
}

/// Is there nothing after `at` on the line, but a comment?
fn ends(line: &str, at: usize) -> bool {
    let rest = line[at..].trim_start();
    rest.is_empty() || rest.starts_with('%')
}

/// Read line `n` from byte `from`: open and close in `stack` what it opens and
/// closes. Returns the line's own level (what it closes before anything else
/// counts, so `\end{…}` lines up with its `\begin{…}`) and what comes next.
fn scan(lines: &[&str], n: usize, from: usize, stack: &mut Vec<Open>, verbatim: &[String]) -> (usize, Next) {
    let line = lines[n];
    let b = line.as_bytes();
    let mut own: Option<usize> = None;
    let mut next = Next::Line;
    let mut i = from;
    let open = |stack: &mut Vec<Open>, kind, block| stack.push(Open { kind, line: n, block, indents: block });
    while i < b.len() {
        match b[i] {
            b' ' | b'\t' | b'\r' => i += 1,
            b'%' => break,
            b'}' => {
                close(stack, &Kind::Brace);
                i += 1;
            }
            b']' if own.is_none() && stack.last().is_some_and(|o| o.kind == Kind::Bracket) => {
                stack.pop();
                i += 1;
            }
            b'$' if b.get(i + 1) == Some(&b'$') => {
                if stack.iter().any(|o| o.kind == Kind::Dollars) {
                    close(stack, &Kind::Dollars);
                } else {
                    own.get_or_insert(level(stack));
                    // Elsewhere on the line it's `$a$$b$`.
                    if i == from || ends(line, i + 2) {
                        open(stack, Kind::Dollars, true);
                    }
                }
                i += 2;
            }
            b'\\' => {
                let name = verbatim::command_at(line, i);
                i += 1 + name.len();
                match name {
                    "" => {
                        let c = b.get(i).copied();
                        if c == Some(b']') {
                            close(stack, &Kind::Math);
                        } else {
                            own.get_or_insert(level(stack));
                            if c == Some(b'[') {
                                open(stack, Kind::Math, true);
                            }
                        }
                        // Any other escaped character (`\%`, `\{`, `\\`…).
                        i += line[i..].chars().next().map_or(0, char::len_utf8);
                    }
                    "end" => {
                        let Some((env, after)) = verbatim::group(line, i) else { continue };
                        if env == "document" {
                            stack.clear();
                            next = Next::End;
                            break;
                        }
                        close(stack, &Kind::Env(env.to_string()));
                        i = after;
                    }
                    "begin" => {
                        own.get_or_insert(level(stack));
                        let Some((env, after)) = verbatim::group(line, i) else { continue };
                        i = after;
                        if env == "document" {
                            // The body isn't indented, whatever the preamble left open.
                            stack.clear();
                        } else if verbatim::is_verbatim(env, verbatim) {
                            let end = format!("\\end{{{env}}}");
                            if let Some(at) = line[i..].find(&end) {
                                i += at + end.len();
                            } else if lines[n + 1..].iter().any(|l| l.contains(&end)) {
                                next = Next::Verbatim(env.to_string());
                                break;
                            }
                        } else {
                            open(stack, Kind::Env(env.to_string()), true);
                        }
                    }
                    "item" if own.is_none() => {
                        if stack.last().is_some_and(|o| o.kind == Kind::Item) {
                            stack.pop();
                        }
                        own = Some(level(stack));
                        open(stack, Kind::Item, false);
                    }
                    _ => {
                        own.get_or_insert(level(stack));
                        i = verbatim::skip_argument(line, name, i);
                    }
                }
            }
            c => {
                own.get_or_insert(level(stack));
                if c == b'{' {
                    open(stack, Kind::Brace, ends(line, i + 1));
                } else if c == b'[' && ends(line, i + 1) {
                    // Only with its `]` at the start of a line of the same
                    // paragraph: a lone bracket is also an interval, `]0, 1[`.
                    let mut paragraph = lines[n + 1..].iter().map(|l| l.trim_start()).take_while(|l| !l.is_empty());
                    if paragraph.any(|l| l.starts_with(']')) {
                        open(stack, Kind::Bracket, true);
                    }
                }
                i += 1;
            }
        }
    }
    let own = own.unwrap_or_else(|| level(stack));
    // Without a block of its own, a line that opens something keeps the layout
    // it was given: `\hypersetup{a,` and `\item` can have their next lines
    // further in, or not.
    let block = stack.iter().any(|o| o.line == n && o.block);
    let hangs = matches!(next, Next::Line)
        && lines[n + 1..]
            .iter()
            .find(|l| !l.trim().is_empty() && !l.trim_start().starts_with('%'))
            .is_some_and(|l| indent_columns(l) > indent_columns(line));
    for o in stack.iter_mut().filter(|o| o.line == n) {
        o.indents = if o.kind == Kind::Item { hangs && !block } else { hangs || block };
    }
    (own, next)
}

impl Editor {
    /// Can the active file be formatted?
    pub fn can_format(&self) -> bool {
        self.active_doc().is_some_and(|d| formats(&d.path))
    }

    /// Format the active file (see [`format_document`]), as one undo step.
    /// False when there was nothing to change.
    pub fn format_active(&mut self, verbatim: &[String]) -> bool {
        if !self.can_format() {
            return false;
        }
        let unit = self.indent_spaces.map_or("\t".to_string(), |n| " ".repeat(n));
        let Some(doc) = self.active_doc_mut() else { return false };
        let (text, cursor) = format_document(&doc.text, doc.cursor, &unit, verbatim);
        if text == doc.text {
            return false;
        }
        let now = Instant::now();
        track(doc, now);
        doc.text = text;
        doc.cursor = cursor;
        doc.selection = cursor..cursor;
        doc.pending_select = Some(cursor..cursor);
        doc.dirty = true;
        doc.last_edit = Some(now);
        // Their places in the text are gone.
        doc.snippet = None;
        doc.review = None;
        track(doc, now);
        true
    }
}

#[cfg(test)]
mod tests;
