//! Finding the words of prose in LaTeX, each letter with its place in the
//! source: commands, math, code, labels, file names and comments are left
//! out, and accents written as commands (`\'e`) are read as letters.

use crate::bibtex::{apply_accent, is_letter_accent, named_symbol};
use std::ops::Range;

/// A letter, and the bytes of the source that write it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Letter {
    pub c: char,
    pub at: Range<usize>,
}

/// Commands with arguments that aren't prose, and how many (from the first).
const SKIPPED_ARGS: &[(&str, usize)] = &[
    ("label", 1), ("url", 1), ("href", 1), ("path", 1), ("hypertarget", 1), ("hyperlink", 1), ("hyperref", 0), ("nameref", 1),
    ("usepackage", 1), ("RequirePackage", 1), ("documentclass", 1), ("input", 1), ("include", 1), ("includeonly", 1),
    ("subfile", 1), ("import", 2), ("subimport", 2), ("includegraphics", 1), ("includepdf", 1), ("graphicspath", 1),
    ("bibliography", 1), ("bibliographystyle", 1), ("addbibresource", 1), ("bibitem", 1), ("todo", 1),
    ("newcommand", 2), ("renewcommand", 2), ("providecommand", 2), ("DeclareMathOperator", 2), ("NewDocumentCommand", 3),
    ("RenewDocumentCommand", 3), ("newenvironment", 3), ("renewenvironment", 3), ("newtheorem", 1), ("theoremstyle", 1),
    ("hspace", 1), ("vspace", 1), ("setlength", 2), ("addtolength", 2), ("newlength", 1), ("setcounter", 2), ("addtocounter", 2),
    ("numberwithin", 2), ("counterwithin", 2), ("addtocontents", 2), ("addcontentsline", 2), ("pagestyle", 1), ("thispagestyle", 1),
    ("pagenumbering", 1), ("fontsize", 2), ("selectlanguage", 1), ("foreignlanguage", 2), ("textcolor", 1), ("color", 1),
    ("colorbox", 1), ("fcolorbox", 2), ("definecolor", 3), ("colorlet", 2), ("rowcolor", 1), ("cellcolor", 1), ("columncolor", 1),
    ("multicolumn", 2), ("multirow", 2), ("cline", 1), ("cmidrule", 1), ("rule", 2), ("raisebox", 1), ("resizebox", 2),
    ("scalebox", 1), ("rotatebox", 1), ("parbox", 1), ("hypersetup", 1), ("geometry", 1), ("captionsetup", 1), ("lstset", 1),
    ("lstinputlisting", 1), ("inputminted", 2), ("tikzset", 1), ("usetikzlibrary", 1), ("pgfplotsset", 1), ("tikz", 1), ("ce", 1),
    ("sisetup", 1), ("SI", 2), ("si", 1), ("num", 1), ("qty", 2), ("unit", 1), ("ang", 1), ("ensuremath", 1),
    ("gls", 1), ("Gls", 1), ("glspl", 1), ("Glspl", 1), ("acrshort", 1), ("acrlong", 1), ("acrfull", 1), ("ac", 1), ("newacronym", 2),
    ("newglossaryentry", 2), ("author", 1), ("email", 1),
];

/// Commands whose `[…]` is text too: `\item[Term]`, `\caption[Short]{…}`.
const PROSE_OPTIONS: &[&str] = &["item", "caption", "part", "chapter", "section", "subsection", "subsubsection", "paragraph", "subparagraph"];

/// Environments that hold no prose (without their `*`).
const SKIPPED_ENVS: &[&str] = &[
    "equation", "align", "alignat", "flalign", "gather", "multline", "eqnarray", "IEEEeqnarray", "displaymath", "math", "dmath",
    "verbatim", "Verbatim", "lstlisting", "minted", "comment", "filecontents", "tikzpicture", "tikzcd", "forest", "picture",
    "thebibliography", "otherlanguage",
];

/// Environments with arguments that aren't prose, and how many.
const ENV_ARGS: &[(&str, usize)] = &[
    ("tabular", 1), ("tabular*", 2), ("tabularx", 2), ("tabulary", 2), ("array", 1), ("longtable", 1), ("minipage", 1),
    ("subfigure", 1), ("subtable", 1), ("wrapfigure", 2), ("wraptable", 2), ("multicols", 1), ("adjustbox", 1),
];

/// The words of `text`, in order. In a main file, those of the body, and of
/// the title.
pub fn words(text: &str) -> Vec<Vec<Letter>> {
    const BEGIN: &str = "\\begin{document}";
    let mut s = Scanner { text, b: text.as_bytes(), end: text.len(), out: Vec::new() };
    let Some(body) = text.find(BEGIN) else {
        s.scan(0, text.len());
        return s.out;
    };
    for command in ["\\title", "\\subtitle"] {
        for (at, _) in text[..body].match_indices(command) {
            let open = s.option(at + command.len()).unwrap_or(at + command.len());
            if let Some(close) = s.group(open) {
                s.scan(open + 1, close - 1);
            }
        }
    }
    let end = text[body..].find("\\end{document}").map_or(text.len(), |n| body + n);
    s.scan(body + BEGIN.len(), end);
    s.out
}

struct Scanner<'a> {
    text: &'a str,
    b: &'a [u8],
    /// Where the part being read ends.
    end: usize,
    out: Vec<Vec<Letter>>,
}

impl Scanner<'_> {
    fn scan(&mut self, start: usize, end: usize) {
        self.end = end;
        let mut i = start;
        while i < end {
            i = if self.letter(i).is_some() {
                self.word(i)
            } else {
                match self.b[i] {
                    b'%' => self.find("\n", i),
                    b'\\' => self.command(i),
                    b'$' => self.math(i),
                    _ => i + self.char(i).map_or(1, char::len_utf8),
                }
            };
        }
    }

    fn char(&self, i: usize) -> Option<char> {
        self.text.get(i..self.end)?.chars().next()
    }

    /// Where `what` next starts, or the end.
    fn find(&self, what: &str, i: usize) -> usize {
        self.text.get(i..self.end).and_then(|t| t.find(what)).map_or(self.end, |n| i + n)
    }

    /// The letter or digit written at `i`, and where it ends: `é`, `\'e`,
    /// `\'{e}`, `{\'e}`, `\oe`.
    fn letter(&self, i: usize) -> Option<(char, usize)> {
        let c = self.char(i)?;
        if c.is_alphanumeric() {
            return Some((c, i + c.len_utf8()));
        }
        if c == '{' && self.char(i + 1) == Some('\\') {
            let (c, next) = self.accent(i + 1)?;
            return (self.char(next) == Some('}')).then_some((c, next + 1));
        }
        if c == '\\' { self.accent(i) } else { None }
    }

    /// An accent or a letter written as a command, at a backslash.
    fn accent(&self, i: usize) -> Option<(char, usize)> {
        let name_end = self.name_end(i + 1);
        let (accent, mut j) = if name_end == i + 1 {
            (self.char(i + 1).filter(|c| "\"'`^~".contains(*c))?, i + 2)
        } else {
            let name = &self.text[i + 1..name_end];
            if let Some(symbol) = named_symbol(name)
                && let Some(c) = symbol.chars().next()
                && symbol.chars().count() == 1
                && c.is_alphabetic()
            {
                // The space or {} that ends the command isn't text.
                let next = match (self.char(name_end), self.char(name_end + 1)) {
                    (Some('{'), Some('}')) => name_end + 2,
                    (Some(' '), _) => name_end + 1,
                    _ => name_end,
                };
                return Some((c, next));
            }
            (name.chars().next().filter(|c| name.len() == 1 && is_letter_accent(*c))?, name_end)
        };
        while self.char(j) == Some(' ') {
            j += 1;
        }
        let braces = self.char(j) == Some('{');
        j += usize::from(braces);
        if self.char(j) == Some('\\') {
            j += 1; // \^\i: a dotless i
        }
        let base = self.char(j).filter(|c| c.is_alphabetic())?;
        j += base.len_utf8();
        if braces {
            (self.char(j) == Some('}')).then_some(())?;
            j += 1;
        }
        Some((apply_accent(accent, base), j))
    }

    /// Read the word at `i` and keep it, unless it is code. Returns its end.
    fn word(&mut self, start: usize) -> usize {
        let mut word: Vec<Letter> = Vec::new();
        let mut i = start;
        loop {
            if let Some((c, next)) = self.letter(i) {
                word.push(Letter { c, at: i..next });
                i = next;
                continue;
            }
            let Some(c) = self.char(i) else { break };
            let next = i + c.len_utf8();
            if let Some(accent) = combining_accent(c)
                && let Some(last) = word.last_mut()
            {
                last.c = apply_accent(accent, last.c);
                last.at.end = next;
                i = next;
            } else if c == '\\' && self.char(next) == Some('-') && self.letter(next + 1).is_some() {
                i = next + 1; // a hyphenation hint
            } else if matches!(c, '\'' | '’' | '-') && self.letter(next).is_some() {
                word.push(Letter { c: if c == '-' { '-' } else { '\'' }, at: i..next });
                i = next;
            } else {
                break;
            }
        }
        // Web and mail addresses, file names, identifiers: to the next space.
        let glued = match self.char(i) {
            Some('@' | '_') => true,
            Some('.') => self.char(i + 1).is_some_and(|c| c.is_ascii_lowercase()),
            Some(':') => self.text[i..].starts_with("://"),
            _ => false,
        };
        if glued {
            let stop = |c: char| c.is_whitespace() || matches!(c, '{' | '}' | '\\' | '$' | '%' | '~');
            return self.text[i..self.end].find(stop).map_or(self.end, |n| i + n);
        }
        // 3D, GPT4, 2nd.
        if !word.iter().any(|l| l.c.is_numeric()) {
            self.out.push(word);
        }
        i
    }

    fn name_end(&self, i: usize) -> usize {
        i + self.b[i.min(self.end)..self.end].iter().take_while(|c| c.is_ascii_alphabetic() || **c == b'@').count()
    }

    /// Past the `open … close` at `i` (after spaces). None when there is
    /// none, or when it isn't closed in the same paragraph (being typed).
    fn delimited(&self, i: usize, open: u8, close: u8) -> Option<usize> {
        let mut j = i + self.b[i.min(self.end)..self.end].iter().take_while(|c| matches!(c, b' ' | b'\t')).count();
        if self.b.get(j) != Some(&open) || j >= self.end {
            return None;
        }
        let mut depth = 0;
        while j < self.end {
            match self.b[j] {
                b'\\' => j += 1,
                b'\n' if self.b.get(j + 1) == Some(&b'\n') => return None,
                c if c == open => depth += 1,
                c if c == close => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(j + 1);
                    }
                }
                _ => {}
            }
            j += 1;
        }
        None
    }

    fn group(&self, i: usize) -> Option<usize> {
        self.delimited(i, b'{', b'}')
    }

    fn option(&self, i: usize) -> Option<usize> {
        self.delimited(i, b'[', b']')
    }

    /// Past `n` arguments and the options before each.
    fn skip_args(&self, mut i: usize, n: usize) -> usize {
        for _ in 0..n {
            while let Some(next) = self.option(i) {
                i = next;
            }
            match self.group(i) {
                Some(next) => i = next,
                None => break,
            }
        }
        i
    }

    /// Past the math at a `$`; a `$` left open only skips itself.
    fn math(&self, i: usize) -> usize {
        let len = if self.b.get(i + 1) == Some(&b'$') { 2 } else { 1 };
        let mut j = i + len;
        while j < self.end {
            match self.b[j] {
                b'\\' => j += 1,
                b'\n' if self.b.get(j + 1) == Some(&b'\n') => break,
                b'$' => return (j + len).min(self.end),
                _ => {}
            }
            j += 1;
        }
        i + len
    }

    /// Past the command at `i`, with what comes after it that isn't prose.
    fn command(&self, i: usize) -> usize {
        let start = i + 1;
        let mut end = self.name_end(start);
        if end == start {
            return match self.char(start) {
                Some('(') => (self.find("\\)", start) + 2).min(self.end),
                Some('[') => (self.find("\\]", start) + 2).min(self.end),
                Some('\\') => self.option(start + 1).unwrap_or(start + 1),
                Some(c) => start + c.len_utf8(),
                None => self.end,
            };
        }
        let name = &self.text[start..end];
        if self.char(end) == Some('*') {
            end += 1;
        }
        match name {
            "begin" => return self.environment(end),
            "end" => return self.group(end).unwrap_or(end),
            "verb" | "lstinline" | "mintinline" => {
                let at = if name == "mintinline" { self.skip_args(end, 1) } else { self.option(end).unwrap_or(end) };
                if name != "verb"
                    && let Some(next) = self.group(at)
                {
                    return next;
                }
                let Some(mark) = self.char(at) else { return at };
                let line = self.find("\n", at);
                let from = at + mark.len_utf8();
                return self.text.get(from..line).and_then(|t| t.find(mark)).map_or(line, |n| from + n + mark.len_utf8());
            }
            _ => {}
        }
        let lower = name.to_ascii_lowercase();
        if lower.contains("cite") {
            return self.skip_args(end, if lower.ends_with("cites") { usize::MAX } else { 1 });
        }
        if let Some((_, n)) = SKIPPED_ARGS.iter().find(|(c, _)| *c == name) {
            let next = self.skip_args(end, *n);
            return self.option(next).unwrap_or(next);
        }
        if lower.ends_with("ref") || lower.ends_with("refrange") {
            return self.skip_args(end, if lower.ends_with("range") { 2 } else { 1 });
        }
        if PROSE_OPTIONS.contains(&name) { end } else { self.option(end).unwrap_or(end) }
    }

    /// Past `\begin`'s arguments, or past the whole environment when it
    /// holds no prose.
    fn environment(&self, i: usize) -> usize {
        let Some(next) = self.group(i) else { return i };
        let name = self.text[i..next].trim().trim_start_matches('{').trim_end_matches('}');
        if SKIPPED_ENVS.contains(&name.trim_end_matches('*')) {
            return self.find(&format!("\\end{{{name}}}"), next);
        }
        let args = ENV_ARGS.iter().find(|(e, _)| *e == name).map_or(0, |(_, n)| *n);
        let next = self.skip_args(next, args);
        self.option(next).unwrap_or(next)
    }
}

/// Accents some keyboards and copied text put after the letter, as the
/// command that writes them.
fn combining_accent(c: char) -> Option<char> {
    Some(match c {
        '\u{300}' => '`',
        '\u{301}' => '\'',
        '\u{302}' => '^',
        '\u{303}' => '~',
        '\u{308}' => '"',
        '\u{327}' => 'c',
        _ => return None,
    })
}
