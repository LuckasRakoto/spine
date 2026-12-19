//! Project-wide snippets: reusable LaTeX fragments stored with the thesis in
//! `.spine/snippets.json` (so they travel with it and go into git).
//!
//! A body may contain tab stops: `$1` … `$9`, `${1:default text}`, and `$0`
//! for where the cursor ends. Type the trigger and press Tab or Enter (or pick
//! it from the Snippets menu); Tab and Shift+Tab then move between the stops.
//! A `$` not followed by a digit or `{digit` is ordinary text, so inline math
//! like `$x$` needs no escaping.

use serde::{Deserialize, Serialize};
use std::ops::Range;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Snippet {
    /// What you type before pressing Tab, e.g. `fig`.
    pub trigger: String,
    pub description: String,
    pub body: String,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct SnippetFile {
    version: u32,
    snippets: Vec<Snippet>,
}

pub fn path(root: &Path) -> PathBuf {
    root.join(crate::workspace::META_DIR).join("snippets.json")
}

/// The thesis's snippets; none if the file doesn't exist yet.
pub fn load(root: &Path) -> Result<Vec<Snippet>, String> {
    let p = path(root);
    match std::fs::read_to_string(&p) {
        Ok(s) => serde_json::from_str::<SnippetFile>(&s).map(|f| f.snippets).map_err(|e| format!("{}: {e}", p.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("{}: {e}", p.display())),
    }
}

pub fn save(root: &Path, snippets: &[Snippet]) -> Result<(), String> {
    let f = SnippetFile { version: 1, snippets: snippets.to_vec() };
    let json = serde_json::to_string_pretty(&f).map_err(|e| e.to_string())?;
    crate::fsutil::write_atomic(&path(root), json.as_bytes()).map_err(|e| e.to_string())
}

/// Starter snippets for a thesis.
pub fn examples() -> Vec<Snippet> {
    let s = |t: &str, d: &str, b: &str| Snippet { trigger: t.into(), description: d.into(), body: b.into() };
    vec![
        s(
            "fig",
            "Figure with caption and label",
            "\\begin{figure}[htbp]\n  \\centering\n  \\includegraphics[width=${1:0.8}\\linewidth]{${2:file}}\n  \\caption{${3:Caption}}\n  \\label{fig:${4:name}}\n\\end{figure}\n$0",
        ),
        s(
            "tab",
            "Table with booktabs rules",
            "\\begin{table}[htbp]\n  \\centering\n  \\caption{${1:Caption}}\n  \\label{tab:${2:name}}\n  \\begin{tabular}{${3:lr}}\n    \\toprule\n    ${4:Column} & ${5:Value} \\\\\n    \\midrule\n    $0 \\\\\n    \\bottomrule\n  \\end{tabular}\n\\end{table}",
        ),
        s("eq", "Numbered equation with label", "\\begin{equation}\n  ${1:E = mc^2}\n  \\label{eq:${2:name}}\n\\end{equation}\n$0"),
        s("item", "Bulleted list", "\\begin{itemize}\n  \\item $1\n  \\item $2\n\\end{itemize}\n$0"),
        s("enum", "Numbered list", "\\begin{enumerate}\n  \\item $1\n  \\item $2\n\\end{enumerate}\n$0"),
        s("sec", "Section with label", "\\section{${1:Title}}\n\\label{sec:${2:name}}\n\n$0"),
        s("todo", "TODO comment", "% TODO: ${1:what to do}$0"),
    ]
}

/// Problems with a snippet list, for the editor in Settings.
pub fn problems(snippets: &[Snippet]) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (i, s) in snippets.iter().enumerate() {
        if s.trigger.is_empty() {
            out.push((i, "needs a trigger".to_string()));
        } else if s.trigger.chars().any(char::is_whitespace) {
            out.push((i, "the trigger can't contain spaces".to_string()));
        } else if snippets[..i].iter().any(|o| o.trigger == s.trigger) {
            out.push((i, format!("“{}” is used by another snippet", s.trigger)));
        }
        if s.body.is_empty() {
            out.push((i, "the body is empty".to_string()));
        }
    }
    out
}

/// A snippet body with tab stops resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expansion {
    pub text: String,
    /// Byte ranges in `text`, in the order Tab visits them; the last one is
    /// `$0` (or the end of the text).
    pub stops: Vec<Range<usize>>,
}

/// Resolve tab stops, indenting continuation lines by `indent`.
pub fn expand(body: &str, indent: &str) -> Expansion {
    let mut text = String::with_capacity(body.len() + 16);
    let mut found: Vec<(u32, Range<usize>)> = Vec::new();
    let mut rest = body;
    while let Some(c) = rest.chars().next() {
        if c == '\n' {
            text.push('\n');
            text.push_str(indent);
            rest = &rest[1..];
            continue;
        }
        if c == '$' {
            let after = &rest[1..];
            // $N
            if let Some(d) = after.chars().next().and_then(|d| d.to_digit(10)) {
                let at = text.len();
                found.push((d, at..at));
                rest = &after[1..];
                continue;
            }
            // ${N:default}
            if let Some(inner) = after.strip_prefix('{')
                && let Some(d) = inner.chars().next().and_then(|d| d.to_digit(10))
                && let Some(colon_rest) = inner[1..].strip_prefix(':')
                && let Some(close) = colon_rest.find('}')
            {
                let default = &colon_rest[..close];
                let at = text.len();
                text.push_str(default);
                found.push((d, at..text.len()));
                rest = &colon_rest[close + 1..];
                continue;
            }
        }
        text.push(c);
        rest = &rest[c.len_utf8()..];
    }
    // Visit 1..9 in order (first occurrence of each), then $0 / the end.
    let mut stops: Vec<Range<usize>> = Vec::new();
    for n in 1..=9 {
        if let Some((_, r)) = found.iter().find(|(d, _)| *d == n) {
            stops.push(r.clone());
        }
    }
    let end = found.iter().find(|(d, _)| *d == 0).map(|(_, r)| r.clone()).unwrap_or(text.len()..text.len());
    stops.push(end);
    Expansion { text, stops }
}

/// The word before `cursor` that could be a trigger: letters, digits and
/// `_ - : @ \`. Returns its start byte.
pub fn trigger_before(text: &str, cursor: usize) -> Option<(usize, &str)> {
    let cursor = cursor.min(text.len());
    let before = &text[..cursor];
    let start = before
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_alphanumeric() || matches!(c, '_' | '-' | ':' | '@' | '\\'))
        .last()
        .map(|(i, _)| i)?;
    Some((start, &before[start..]))
}

/// A snippet being filled in: where its stops are now, and which is active.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub stops: Vec<Range<usize>>,
    pub current: usize,
}

impl Session {
    /// Keep the stops in place across an edit of `removed` bytes at `at`
    /// replaced by `inserted` bytes. Returns false if the edit broke the
    /// snippet (touched text outside the active stop).
    pub fn adjust(&mut self, at: usize, removed: usize, inserted: usize) -> bool {
        let end = at + removed;
        let delta = inserted as isize - removed as isize;
        let shift = |x: usize| (x as isize + delta).max(0) as usize;
        let cur = self.stops[self.current].clone();
        if !(at >= cur.start && end <= cur.end) {
            // An edit outside the active stop: fine if it's entirely before
            // or after every stop, otherwise give up.
            let first = self.stops.iter().map(|r| r.start).min().unwrap_or(0);
            let last = self.stops.iter().map(|r| r.end).max().unwrap_or(0);
            if end <= first {
                for r in &mut self.stops {
                    *r = shift(r.start)..shift(r.end);
                }
                return true;
            }
            return at >= last;
        }
        for (i, r) in self.stops.iter_mut().enumerate() {
            if i == self.current {
                r.end = shift(r.end);
            } else if r.start > cur.start || (r.start >= cur.end && i > self.current) {
                *r = shift(r.start)..shift(r.end);
            }
        }
        true
    }
}

/// Insert `snippet` replacing `replace` in `text`. Returns the new text and
/// the session (absolute stop positions), or None for the session when the
/// snippet has a single stop.
pub fn insert(text: &str, replace: Range<usize>, snippet: &Snippet) -> (String, Range<usize>, Option<Session>) {
    let line_start = text[..replace.start].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let indent: String = text[line_start..replace.start].chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let e = expand(&snippet.body, &indent);
    let mut out = String::with_capacity(text.len() + e.text.len());
    out.push_str(&text[..replace.start]);
    out.push_str(&e.text);
    out.push_str(&text[replace.end..]);
    let base = replace.start;
    let stops: Vec<Range<usize>> = e.stops.iter().map(|r| base + r.start..base + r.end).collect();
    let first = stops[0].clone();
    let session = (stops.len() > 1).then_some(Session { stops, current: 0 });
    (out, first, session)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_tab_stops() {
        let e = expand("\\textbf{${1:bold}} and $2, end$0.", "");
        assert_eq!(e.text, "\\textbf{bold} and , end.");
        assert_eq!(&e.text[e.stops[0].clone()], "bold");
        assert_eq!(e.stops[1], 18..18);
        assert_eq!(e.stops[2], 23..23);
        // stops are visited by number, not position
        let e = expand("$2 then $1", "");
        assert_eq!(e.stops, vec![6..6, 0..0, 6..6]);
        // no stops: the cursor goes to the end
        let e = expand("plain", "");
        assert_eq!(e.stops, vec![5..5]);
    }

    #[test]
    fn dollars_that_are_math_stay() {
        let e = expand("$x$ and $$a$$ and ${notastop} and $", "");
        assert_eq!(e.text, "$x$ and $$a$$ and ${notastop} and $");
        assert_eq!(e.stops.len(), 1);
    }

    #[test]
    fn continuation_lines_are_indented() {
        let e = expand("\\begin{a}\n  $1\n\\end{a}", "    ");
        assert_eq!(e.text, "\\begin{a}\n      \n    \\end{a}");
        assert_eq!(e.stops[0], 16..16);
    }

    #[test]
    fn insert_replaces_the_trigger() {
        let sn = Snippet { trigger: "eq".into(), description: String::new(), body: "\\[ ${1:x} \\]$0".into() };
        let text = "  see eq here";
        let (out, sel, session) = insert(text, 6..8, &sn);
        assert_eq!(out, "  see \\[ x \\] here");
        assert_eq!(&out[sel.clone()], "x");
        let s = session.unwrap();
        assert_eq!(s.stops, vec![9..10, 13..13]);
    }

    #[test]
    fn session_follows_typing() {
        // "A[1] B[2] C[0]" with stops at 1..1, 3..3, 5..5
        let mut s = Session { stops: vec![1..1, 3..3, 5..5], current: 0 };
        assert!(s.adjust(1, 0, 4)); // type 4 bytes in stop 1
        assert_eq!(s.stops, vec![1..5, 7..7, 9..9]);
        assert!(s.adjust(4, 1, 0)); // backspace inside it
        assert_eq!(s.stops, vec![1..4, 6..6, 8..8]);
        assert!(s.adjust(0, 0, 2), "typing before the snippet shifts it");
        assert_eq!(s.stops, vec![3..6, 8..8, 10..10]);
        assert!(s.adjust(50, 0, 1), "typing after it is fine");
        assert!(!s.adjust(7, 3, 0), "deleting across stops ends the session");
    }

    #[test]
    fn triggers() {
        assert_eq!(trigger_before("text fig", 8), Some((5, "fig")));
        assert_eq!(trigger_before("a \\sec", 6), Some((2, "\\sec")));
        assert_eq!(trigger_before("end ", 4), None);
        assert_eq!(trigger_before("", 0), None);
    }

    #[test]
    fn save_load_and_problems() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()).unwrap(), vec![]);
        let ex = examples();
        assert!(problems(&ex).is_empty(), "{:?}", problems(&ex));
        save(dir.path(), &ex).unwrap();
        assert_eq!(load(dir.path()).unwrap(), ex);
        for s in &ex {
            let e = expand(&s.body, "");
            assert!(!e.stops.is_empty() && e.stops.iter().all(|r| r.end <= e.text.len()), "{}", s.trigger);
        }
        let bad = vec![
            Snippet { trigger: "a b".into(), body: "x".into(), ..Default::default() },
            Snippet { trigger: "x".into(), body: "".into(), ..Default::default() },
            Snippet { trigger: "x".into(), body: "y".into(), ..Default::default() },
        ];
        let p = problems(&bad);
        assert_eq!(p.iter().map(|x| x.0).collect::<Vec<_>>(), vec![0, 1, 2]);
        std::fs::write(path(dir.path()), "not json").unwrap();
        assert!(load(dir.path()).is_err());
    }
}
