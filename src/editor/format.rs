//! Shortcuts that change the selected text: comment toggling (⌘/) and the
//! text formatting commands (⌘B bold, ⌘I italic, ⌘U underline, …).

use std::ops::Range;

use crate::keymap::{self, Command};

/// The formatting commands and the LaTeX command each one wraps text in.
const FORMATS: &[(Command, &str)] = &[
    (Command::Bold, "textbf"),
    (Command::Italic, "textit"),
    (Command::Underline, "underline"),
    (Command::Emphasis, "emph"),
    (Command::Monospace, "texttt"),
];

/// A change to the selection asked for by a shortcut this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SelectionEdit {
    Comment,
    /// Wrap in (or unwrap from) `\name{…}`.
    Wrap(&'static str),
}

impl SelectionEdit {
    /// The shortcut pressed this frame, if any (consuming it). Formatting
    /// is LaTeX only, so elsewhere those keys are left alone.
    pub(super) fn pressed(ctx: &egui::Context, latex: bool) -> Option<SelectionEdit> {
        if keymap::pressed(ctx, Command::ToggleComment) {
            return Some(SelectionEdit::Comment);
        }
        if !latex {
            return None;
        }
        FORMATS.iter().find(|(c, _)| keymap::pressed(ctx, *c)).map(|&(_, name)| SelectionEdit::Wrap(name))
    }

    /// The new text and the byte range to select afterwards.
    pub(super) fn apply(self, text: &str, sel: Range<usize>) -> (String, Range<usize>) {
        match self {
            SelectionEdit::Comment => toggle_comment(text, sel),
            SelectionEdit::Wrap(name) => toggle_wrap(text, sel, name),
        }
    }
}

/// Wrap the selection in `\name{…}`, keeping the text selected, or with
/// nothing selected put the caret between new braces. When the selection
/// is already wrapped in that command (just inside or just outside the
/// braces, or an empty `\name{}` around the caret), take it off instead.
pub fn toggle_wrap(text: &str, sel: Range<usize>, name: &str) -> (String, Range<usize>) {
    let open = format!("\\{name}{{");
    let (start, end) = (sel.start.min(text.len()), sel.end.min(text.len()).max(sel.start.min(text.len())));
    let (before, inner, after) = (&text[..start], &text[start..end], &text[end..]);
    // `\name{|sel|}`: the braces are around the selection.
    if before.ends_with(&open) && after.starts_with('}') && balanced(inner) {
        let a = start - open.len();
        let out = format!("{}{inner}{}", &before[..a], &after[1..]);
        return (out, a..a + inner.len());
    }
    // `|\name{sel}|`: the command is selected too.
    if let Some(body) = inner.strip_prefix(open.as_str()).and_then(|r| r.strip_suffix('}'))
        && balanced(body)
    {
        let out = format!("{before}{body}{after}");
        return (out, start..start + body.len());
    }
    let out = format!("{before}{open}{inner}}}{after}");
    let a = start + open.len();
    (out, a..a + inner.len())
}

/// Are the braces in `s` balanced (`\{` and `\}` don't count)?
fn balanced(s: &str) -> bool {
    let mut depth = 0i32;
    let mut escaped = false;
    for c in s.chars() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            _ => {}
        }
    }
    depth == 0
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Apply `toggle_wrap` to text with the selection marked by « and »
    /// (or a caret |), and give the result marked the same way.
    fn wrap(s: &str, name: &str) -> String {
        let text = s.replace(['«', '»', '|'], "");
        let a = s.find(['«', '|']).unwrap();
        let b = s.find('»').map(|b| b - '«'.len_utf8()).unwrap_or(a);
        let (t, r) = toggle_wrap(&text, a..b, name);
        if r.is_empty() { format!("{}|{}", &t[..r.start], &t[r.start..]) } else { format!("{}«{}»{}", &t[..r.start], &t[r.start..r.end], &t[r.end..]) }
    }

    #[test]
    fn wrapping_the_selection_keeps_it_selected() {
        assert_eq!(wrap("a «word» here", "textbf"), "a \\textbf{«word»} here");
        assert_eq!(wrap("«é»", "textit"), "\\textit{«é»}");
        // a second command wraps the same text again
        assert_eq!(wrap("\\textbf{«x»}", "textit"), "\\textbf{\\textit{«x»}}");
    }

    #[test]
    fn nothing_selected_puts_the_caret_inside() {
        assert_eq!(wrap("a | b", "underline"), "a \\underline{|} b");
        assert_eq!(wrap("|", "emph"), "\\emph{|}");
    }

    #[test]
    fn pressing_again_takes_the_command_off() {
        assert_eq!(wrap("a \\textbf{«word»} here", "textbf"), "a «word» here");
        assert_eq!(wrap("a «\\textbf{word}» here", "textbf"), "a «word» here");
        assert_eq!(wrap("a \\underline{|} b", "underline"), "a | b");
        // a different command wraps instead
        assert_eq!(wrap("\\textbf{«x»}", "textit"), "\\textbf{\\textit{«x»}}");
        // braces that don't belong together aren't taken off
        assert_eq!(wrap("«\\textbf{a} \\textbf{b}»", "textbf"), "\\textbf{«\\textbf{a} \\textbf{b}»}");
        assert_eq!(wrap("\\textbf{«a}»}", "textbf"), "\\textbf{\\textbf{«a}»}}");
    }

    #[test]
    fn brace_balance() {
        assert!(balanced("a {b} {c {d}}"));
        assert!(balanced("\\{ escaped \\}"));
        assert!(!balanced("a} {b"));
        assert!(!balanced("{"));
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
}
