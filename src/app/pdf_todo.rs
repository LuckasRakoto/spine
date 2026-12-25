//! From a place in the PDF to its source: the line there, also when the file
//! was edited since the compile, and writing a TODO above it.

use super::*;
use crate::pdfview::TodoDraft;
use crate::texscan::strip_comment;

/// More lines than this to compare, times lines, and the edited part of a
/// file is only matched roughly.
const MAX_CELLS: usize = 4_000_000;

/// Environments that print what's in them as it is, comments too.
const LITERAL: [&str; 9] = ["verbatim", "Verbatim", "BVerbatim", "LVerbatim", "alltt", "lstlisting", "minted", "comment", "filecontents"];

impl WsState {
    /// A source file's text: in its tab, or on disk.
    pub(super) fn source_text(&self, path: &Path) -> Option<String> {
        let text = self.editor.text_of(path).map(String::from).or_else(|| std::fs::read_to_string(path).ok())?;
        Some(text.replace("\r\n", "\n"))
    }

    /// Keep the project's sources with the SyncTeX data just loaded, those it
    /// doesn't have yet from the compile.
    pub fn remember_sources(&mut self) {
        let Some(s) = &self.synctex else { return };
        let missing: Vec<PathBuf> = s.inputs.values().filter(|p| !s.sources.contains_key(*p) && self.is_source(p)).cloned().collect();
        let read: Vec<_> = missing.into_iter().filter_map(|p| Some((p.clone(), self.source_text(&p)?))).collect();
        if let Some(s) = &mut self.synctex {
            s.sources.extend(read);
        }
    }

    /// Written by hand in the project, not by LaTeX or by Spine.
    fn is_source(&self, path: &Path) -> bool {
        let made = path.starts_with(crate::fsutil::normalize(&self.ws.out_dir()));
        let latex = path.extension().is_some_and(|e| ["tex", "ltx", "tikz"].iter().any(|x| e.eq_ignore_ascii_case(x)));
        latex && !made && crate::fsutil::relative_to(path, &self.ws.root).is_some()
    }

    /// The source file and line (from 1) of a place in the PDF.
    pub(super) fn source_at(&self, page: usize, x: f32, y: f32) -> Option<(PathBuf, usize)> {
        let s = self.synctex.as_ref()?;
        let (file, line) = s.inverse(page, x, y)?;
        let line = match (s.sources.get(&file), self.source_text(&file)) {
            (Some(old), Some(new)) => line_now(old, &new, line),
            _ => line,
        };
        Some((file, line))
    }

    /// The page was clicked to write a TODO there: ask for its text.
    pub fn start_todo(&mut self, page: usize, x: f32, y: f32) {
        let Some((file, line)) = self.source_at(page, x, y) else {
            return self.toasts.info("No source line found for that spot. Compile first, then try again.");
        };
        let source = self.source_text(&file).filter(|_| self.is_source(&file));
        let Some(source) = source else {
            return self.toasts.info("LaTeX makes this part of the PDF by itself (a list, the bibliography…), so there is no line of yours to put a TODO above.");
        };
        let line = line_to_comment(&source, line);
        // Clicking elsewhere moves the TODO, with what was typed.
        let text = self.preview.todo.take().map(|d| d.text).unwrap_or_default();
        self.preview.todo = Some(TodoDraft { at: (page, x, y), rel: self.ws.rel(&file), file, line, source, text, focus: true });
    }

    /// Write the TODO in the source, and show it there.
    pub fn add_todo(&mut self, draft: &TodoDraft) {
        self.open_file(&draft.file, None);
        let Some(i) = self.editor.find_doc(&draft.file) else { return };
        let now = self.editor.docs[i].text.clone();
        let line = line_now(&draft.source, &now, draft.line);
        self.editor.set_text(i, with_todo(&now, line, &draft.text));
        self.open_file(&draft.file, Some(line));
        self.editor.docs[i].flash = Some((line, Instant::now()));
        self.request_scan();
        self.toasts.info(format!("TODO added to {}, line {line}", draft.rel));
    }
}

/// `text` with the TODO as a comment of its own above `line`, indented like it.
fn with_todo(text: &str, line: usize, todo: &str) -> String {
    let start: usize = text.split_inclusive('\n').take(line - 1).map(str::len).sum();
    let (before, after) = text.split_at(start);
    let indent: String = after.chars().take_while(|c| matches!(c, ' ' | '\t')).collect();
    let todo = todo.split_whitespace().collect::<Vec<_>>().join(" ");
    let newline = if before.is_empty() || before.ends_with('\n') { "" } else { "\n" };
    format!("{before}{newline}{indent}% TODO: {todo}\n{after}")
}

/// The line to put a comment above, for something that `line` made: the start
/// of an equation, a table or a code listing for one of its ends or, where a
/// comment would be printed, for any of its lines.
fn line_to_comment(text: &str, line: usize) -> usize {
    let lines: Vec<&str> = text.lines().collect();
    let mut at = line.clamp(1, lines.len().max(1));
    // A paragraph ends at the empty line after it.
    while at > 1 && lines[at - 1].trim().is_empty() {
        at -= 1;
    }
    let mut literal: Option<(String, usize)> = None;
    for (i, l) in lines.iter().enumerate().take(at) {
        match &literal {
            Some((end, _)) if l.contains(end.as_str()) => {
                if i + 1 == at {
                    break; // on the end itself
                }
                literal = None;
            }
            Some(_) => {}
            None => {
                let code = strip_comment(l);
                literal = LITERAL.iter().flat_map(|e| [e.to_string(), format!("{e}*")]).find_map(|e| {
                    let from = code.find(&format!("\\begin{{{e}}}"))?;
                    let end = format!("\\end{{{e}}}");
                    (!code[from..].contains(&end)).then_some((end, i + 1))
                });
            }
        }
    }
    if let Some((_, begin)) = literal {
        return begin;
    }
    let Some(code) = lines.get(at - 1).map(|l| strip_comment(l).trim_start()) else { return at };
    let (open, close) = if code.starts_with("\\]") {
        ("\\[".to_string(), "\\]".to_string())
    } else if let Some((name, _)) = code.strip_prefix("\\end{").and_then(|r| r.split_once('}')).filter(|(n, _)| *n != "document") {
        (format!("\\begin{{{name}}}"), format!("\\end{{{name}}}"))
    } else {
        return at;
    };
    let mut depth = 0;
    for i in (0..at).rev() {
        let code = strip_comment(lines[i]);
        depth += code.matches(&close).count();
        depth = depth.saturating_sub(code.matches(&open).count());
        if depth == 0 {
            return i + 1;
        }
    }
    at
}

/// Where line `line` of `old` is in `new`, an edited version of it (both from
/// 1). For a line that's gone, the one in its place.
fn line_now(old: &str, new: &str, line: usize) -> usize {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let at = line.saturating_sub(1);
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if at < prefix {
        return at + 1;
    }
    let suffix = a[prefix..].iter().rev().zip(b[prefix..].iter().rev()).take_while(|(x, y)| x == y).count();
    if at >= a.len() - suffix {
        return (at + b.len() - a.len()).min(b.len().saturating_sub(1)) + 1;
    }
    // The longest common subsequence of the lines in between.
    let (ma, mb) = (&a[prefix..a.len() - suffix], &b[prefix..b.len() - suffix]);
    let last = b.len().saturating_sub(1);
    if ma.len() * mb.len() > MAX_CELLS {
        return at.min(last) + 1;
    }
    let w = mb.len() + 1;
    let mut lcs = vec![0u32; (ma.len() + 1) * w];
    for i in (0..ma.len()).rev() {
        for j in (0..mb.len()).rev() {
            lcs[i * w + j] = if ma[i] == mb[j] { lcs[(i + 1) * w + j + 1] + 1 } else { lcs[(i + 1) * w + j].max(lcs[i * w + j + 1]) };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < at - prefix && j < mb.len() {
        if ma[i] == mb[j] {
            (i, j) = (i + 1, j + 1);
        } else if lcs[(i + 1) * w + j] >= lcs[i * w + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    // Past the lines added just before it.
    if let Some(k) = (j..mb.len()).find(|k| mb[*k] == ma[at - prefix])
        && lcs[(at - prefix) * w + k] == lcs[(at - prefix) * w + j]
    {
        j = k;
    }
    (prefix + j).min(last) + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_todo_goes_above_the_line_indented_like_it() {
        assert_eq!(with_todo("a\n  b\nc\n", 2, " check\nthis "), "a\n  % TODO: check this\n  b\nc\n");
        assert_eq!(with_todo("a\nb", 1, "x"), "% TODO: x\na\nb");
        assert_eq!(with_todo("a\nb", 2, "x"), "a\n% TODO: x\nb");
        assert_eq!(with_todo("", 1, "x"), "% TODO: x\n");
    }

    #[test]
    fn a_todo_stays_out_of_code_listings_and_goes_above_whole_equations() {
        let text = "Text\n\n\\begin{equation}\n a\n\\end{equation}\n\\begin{lstlisting}[language=C]\nint x;\n\\end{lstlisting}\n\\[\n b\n\\]\n\\begin{itemize}\n\\item \\begin{itemize}\n\\item x\n\\end{itemize}\n\\end{itemize}\nEnd\n\\end{document}\n";
        let at = |l| line_to_comment(text, l);
        assert_eq!((at(1), at(2)), (1, 1), "the empty line that ends a paragraph");
        assert_eq!((at(3), at(4), at(5)), (3, 4, 3), "a comment is fine inside an equation");
        assert_eq!((at(6), at(7), at(8)), (6, 6, 6), "but printed in a listing");
        assert_eq!((at(9), at(11)), (9, 9));
        assert_eq!((at(14), at(15), at(16)), (14, 13, 12));
        assert_eq!((at(17), at(18), at(99)), (17, 18, 18));
        assert_eq!(line_to_comment("", 3), 1);
        assert_eq!(line_to_comment("% \\begin{verbatim}\nb\n", 2), 2);
        assert_eq!(line_to_comment("\\begin{verbatim}\nb\n\\end{verbatim}\n\nc\n", 5), 5);
    }

    #[test]
    fn lines_are_followed_through_edits() {
        let old = "a\nb\nc\nd\ne\n";
        let all = |new: &str| (1..=5).map(|l| line_now(old, new, l)).collect::<Vec<_>>();
        assert_eq!(all(old), [1, 2, 3, 4, 5]);
        assert_eq!(all("a\n% TODO: x\nb\nc\nd\ne\n"), [1, 3, 4, 5, 6]);
        assert_eq!(all("% x\na\nb\nc\n% y\nd\n% z\ne\n"), [2, 3, 4, 6, 8], "several TODOs");
        assert_eq!(all("a\nd\ne\n"), [1, 2, 2, 2, 3], "lines removed");
        assert_eq!(all("a\nb\nC\nd\ne\n"), [1, 2, 3, 4, 5], "a line changed");
        assert_eq!(all(""), [1; 5]);
        assert_eq!(line_now("same\nsame\nx\n", "% t\nsame\nsame\n% u\nx\n", 2), 3);
    }
}
