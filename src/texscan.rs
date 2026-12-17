//! Lightweight scanning of LaTeX sources: citation commands, `\input` /
//! `\include` graph, document outline, TODOs and an approximate word count.
//! This is not a TeX parser; it aims to be fast and right for typical thesis code.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

/// Where a citation key is used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CiteUse {
    pub file: PathBuf,
    /// 1-based line.
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineItem {
    /// 0 = part, 1 = chapter, 2 = section, 3 = subsection, 4 = subsubsection.
    pub level: u8,
    pub title: String,
    pub file: PathBuf,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Todo {
    pub text: String,
    pub file: PathBuf,
    pub line: usize,
}

/// Results of scanning the whole document.
#[derive(Debug, Default, Clone)]
pub struct ScanResult {
    /// Files of the document in reading order (main file first).
    pub files: Vec<PathBuf>,
    pub citations: BTreeMap<String, Vec<CiteUse>>,
    /// `\nocite{*}` present: every library entry counts as cited.
    pub nocite_all: bool,
    pub outline: Vec<OutlineItem>,
    pub todos: Vec<Todo>,
    /// `\label{…}` definitions: (label, file, line).
    pub labels: Vec<(String, PathBuf, usize)>,
    pub words: usize,
}

/// Strip a `%` comment from a line (an escaped `\%` is not a comment).
pub fn strip_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut backslashes = 0;
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'%' && backslashes % 2 == 0 {
            return &line[..i];
        }
        if b == b'\\' {
            backslashes += 1;
        } else {
            backslashes = 0;
        }
    }
    line
}

/// Read a `{…}` group starting at byte `i` (which must be `{`); returns content and end index.
fn read_group(s: &str, i: usize) -> Option<(&str, usize)> {
    let bytes = s.as_bytes();
    if bytes.get(i) != Some(&b'{') {
        return None;
    }
    let mut depth = 0;
    let mut j = i;
    while j < bytes.len() {
        match bytes[j] {
            b'\\' => j += 1,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((&s[i + 1..j], j + 1));
                }
            }
            _ => {}
        }
        j += 1;
    }
    None
}

fn skip_spaces(s: &str, mut i: usize) -> usize {
    let b = s.as_bytes();
    while i < b.len() && (b[i] == b' ' || b[i] == b'\t') {
        i += 1;
    }
    i
}

/// Skip `*` and up to `max` optional `[...]` arguments.
fn skip_star_and_optionals(s: &str, mut i: usize, max: usize) -> usize {
    let b = s.as_bytes();
    i = skip_spaces(s, i);
    if b.get(i) == Some(&b'*') {
        i += 1;
    }
    for _ in 0..max {
        i = skip_spaces(s, i);
        if b.get(i) == Some(&b'[') {
            let mut depth = 0;
            while i < b.len() {
                match b[i] {
                    b'[' => depth += 1,
                    b']' => {
                        depth -= 1;
                        if depth == 0 {
                            i += 1;
                            break;
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
        }
    }
    skip_spaces(s, i)
}

/// Iterate control words in a comment-free line: yields (name, index after the name).
fn commands(line: &str) -> impl Iterator<Item = (&str, usize)> {
    let b = line.as_bytes();
    let mut i = 0;
    std::iter::from_fn(move || {
        while i < b.len() {
            if b[i] == b'\\' {
                let start = i + 1;
                let mut j = start;
                while j < b.len() && (b[j].is_ascii_alphabetic() || b[j] == b'@') {
                    j += 1;
                }
                if j == start {
                    i = start + 1; // control symbol like \\ or \%
                    continue;
                }
                i = j;
                return Some((&line[start..j], j));
            }
            i += 1;
        }
        None
    })
}

fn is_cite_command(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("cite") && !matches!(lower.as_str(), "citestyle" | "citesetup" | "citetrackerset")
}

/// Citation keys used in one line (comment already stripped). Handles natbib,
/// biblatex (`\parencite`, `\textcite`, `\autocite`, `\cites{a}{b}`…) and `\nocite`.
pub fn cite_keys_in_line(line: &str) -> Vec<String> {
    let mut keys = Vec::new();
    for (name, end) in commands(line) {
        if !is_cite_command(name) {
            continue;
        }
        let mut i = skip_star_and_optionals(line, end, 2);
        // biblatex multicite: \cites[pre][post]{a}[pre][post]{b}
        while let Some((group, next)) = read_group(line, i) {
            keys.extend(group.split(',').map(str::trim).filter(|k| !k.is_empty()).map(String::from));
            if !name.ends_with("cites") && !name.ends_with("Cites") {
                break;
            }
            i = skip_star_and_optionals(line, next, 2);
        }
    }
    keys
}

/// Files referenced via `\input`, `\include`, `\subfile` and `\import` in a line.
pub fn includes_in_line(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (name, end) in commands(line) {
        match name {
            "input" | "include" | "subfile" | "InputIfFileExists" => {
                let i = skip_spaces(line, end);
                if let Some((g, _)) = read_group(line, i) {
                    out.push(g.trim().to_string());
                }
            }
            "import" | "subimport" | "inputfrom" | "includefrom" => {
                let i = skip_spaces(line, end);
                if let Some((dir, next)) = read_group(line, i) {
                    let j = skip_spaces(line, next);
                    if let Some((file, _)) = read_group(line, j) {
                        let dir = dir.trim().trim_end_matches('/');
                        out.push(if dir.is_empty() { file.trim().to_string() } else { format!("{dir}/{}", file.trim()) });
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Resolve an `\input` argument to a file path relative to the project root.
pub fn resolve_include(root: &Path, arg: &str) -> PathBuf {
    let p = root.join(arg);
    if p.extension().is_some() && p.is_file() {
        return p;
    }
    let mut with_ext = p.clone().into_os_string();
    with_ext.push(".tex");
    PathBuf::from(with_ext)
}

const SECTIONS: &[(&str, u8)] = &[
    ("part", 0),
    ("chapter", 1),
    ("section", 2),
    ("subsection", 3),
    ("subsubsection", 4),
    ("addchap", 1),
    ("addsec", 2),
];

fn outline_in_line(line: &str) -> Option<(u8, String)> {
    for (name, end) in commands(line) {
        if let Some((_, level)) = SECTIONS.iter().find(|(n, _)| *n == name) {
            let i = skip_star_and_optionals(line, end, 1);
            if let Some((title, _)) = read_group(line, i) {
                return Some((*level, crate::bibtex::latex_to_plain(title)));
            }
        }
    }
    None
}

fn todo_in_line(raw_line: &str, code: &str) -> Option<String> {
    for (name, end) in commands(code) {
        if name == "todo" || name == "TODO" {
            let i = skip_star_and_optionals(code, end, 1);
            if let Some((t, _)) = read_group(code, i) {
                return Some(t.trim().to_string());
            }
        }
    }
    let comment = &raw_line[code.len()..];
    let c = comment.trim_start_matches('%').trim();
    for marker in ["TODO", "FIXME", "XXX"] {
        if let Some(rest) = c.strip_prefix(marker) {
            let rest = rest.trim_start_matches([':', ' ']).trim();
            return Some(if rest.is_empty() { marker.to_string() } else { rest.to_string() });
        }
    }
    None
}

/// `\label{…}` arguments in a comment-free line.
pub fn labels_in_line(line: &str) -> Vec<String> {
    commands(line)
        .filter(|(name, _)| *name == "label")
        .filter_map(|(_, end)| read_group(line, skip_spaces(line, end)).map(|(g, _)| g.trim().to_string()))
        .filter(|l| !l.is_empty())
        .collect()
}

/// Commands whose arguments are not prose and must not be counted.
const NON_PROSE: &[&str] = &[
    "label", "ref", "eqref", "cref", "Cref", "autoref", "pageref", "cite", "citep", "citet", "parencite", "textcite",
    "autocite", "nocite", "usepackage", "documentclass", "input", "include", "includegraphics", "bibliography",
    "bibliographystyle", "addbibresource", "begin", "end", "newcommand", "renewcommand", "url", "href", "todo",
    "hspace", "vspace", "setlength", "addtocontents", "graphicspath",
];

/// Approximate word count of prose (ignores comments, math, command names and
/// arguments of non-prose commands such as `\label` or `\cite`).
pub fn count_words(text: &str) -> usize {
    let mut words = 0;
    let mut in_math = false;
    let mut in_display_env = 0usize;
    for raw in text.lines() {
        let line = strip_comment(raw);
        let b = line.as_bytes();
        let mut i = 0;
        let mut in_word = false;
        while i < b.len() {
            let c = b[i];
            if c == b'\\' {
                in_word = false;
                let start = i + 1;
                let mut j = start;
                while j < b.len() && b[j].is_ascii_alphabetic() {
                    j += 1;
                }
                let name = &line[start..j];
                if j == start {
                    // control symbol: \( \[ start math, \) \] end it
                    match b.get(start) {
                        Some(b'(') | Some(b'[') => in_math = true,
                        Some(b')') | Some(b']') => in_math = false,
                        _ => {}
                    }
                    i = start + 1;
                    continue;
                }
                if name == "begin" || name == "end" {
                    let k = skip_spaces(line, j);
                    if let Some((env, next)) = read_group(line, k) {
                        let env = env.trim_end_matches('*');
                        if matches!(env, "equation" | "align" | "gather" | "multline" | "eqnarray" | "displaymath" | "math") {
                            if name == "begin" {
                                in_display_env += 1;
                            } else {
                                in_display_env = in_display_env.saturating_sub(1);
                            }
                        }
                        i = next;
                        continue;
                    }
                }
                if NON_PROSE.contains(&name) {
                    let mut k = skip_star_and_optionals(line, j, 2);
                    while let Some((_, next)) = read_group(line, k) {
                        k = next;
                        if name != "newcommand" && name != "renewcommand" && name != "href" {
                            break;
                        }
                    }
                    i = k;
                    continue;
                }
                i = j;
                continue;
            }
            if c == b'$' {
                in_math = !in_math;
                in_word = false;
                i += 1;
                if b.get(i) == Some(&b'$') {
                    i += 1;
                }
                continue;
            }
            let counting = !in_math && in_display_env == 0;
            let is_word_char = c.is_ascii_alphanumeric() || c >= 0x80 || c == b'\'' || c == b'-';
            if counting && is_word_char {
                if !in_word && (c.is_ascii_alphanumeric() || c >= 0x80) {
                    words += 1;
                    in_word = true;
                }
            } else {
                in_word = false;
            }
            i += 1;
        }
    }
    words
}

/// Scan one file's text into `res` (does not follow includes).
pub fn scan_text(text: &str, file: &Path, res: &mut ScanResult) {
    for (idx, raw) in text.lines().enumerate() {
        let line_no = idx + 1;
        let code = strip_comment(raw);
        for key in cite_keys_in_line(code) {
            if key == "*" {
                res.nocite_all = true;
                continue;
            }
            res.citations.entry(key).or_default().push(CiteUse { file: file.to_path_buf(), line: line_no });
        }
        if let Some((level, title)) = outline_in_line(code) {
            res.outline.push(OutlineItem { level, title, file: file.to_path_buf(), line: line_no });
        }
        if let Some(text) = todo_in_line(raw, code) {
            res.todos.push(Todo { text, file: file.to_path_buf(), line: line_no });
        }
        for label in labels_in_line(code) {
            res.labels.push((label, file.to_path_buf(), line_no));
        }
    }
    res.words += count_words(body_only(text));
}

/// For a main file, only the part after `\begin{document}` is prose.
fn body_only(text: &str) -> &str {
    match text.find("\\begin{document}") {
        Some(i) => &text[i + "\\begin{document}".len()..],
        None => text,
    }
}

/// Scan the document starting at `main`, following includes depth-first in
/// reading order. `read` provides file contents (so unsaved editor buffers
/// can be used instead of what is on disk).
pub fn scan_document(root: &Path, main: &Path, read: &dyn Fn(&Path) -> Option<String>) -> ScanResult {
    let mut res = ScanResult::default();
    let mut seen = HashSet::new();
    visit(root, main, read, &mut res, &mut seen, 0, true);
    res
}

/// `count_words`: whether this file contributes to the word count (files
/// included from the main file's preamble do not).
fn visit(
    root: &Path,
    file: &Path,
    read: &dyn Fn(&Path) -> Option<String>,
    res: &mut ScanResult,
    seen: &mut HashSet<PathBuf>,
    depth: usize,
    count_words: bool,
) {
    let norm = crate::fsutil::normalize(file);
    if depth > 32 || !seen.insert(norm.clone()) {
        return;
    }
    let Some(text) = read(&norm) else { return };
    res.files.push(norm.clone());
    let lines: Vec<&str> = text.lines().collect();
    // In the main file only the body (after \begin{document}) is prose.
    let body_start = if depth == 0 {
        lines.iter().position(|l| strip_comment(l).contains("\\begin{document}")).unwrap_or(0)
    } else {
        0
    };
    // Scan in chunks split at include lines so outline items of included
    // files appear at the position of the include (reading order).
    let mut chunk_start = 0;
    for (idx, raw) in lines.iter().enumerate() {
        let includes = includes_in_line(strip_comment(raw));
        if includes.is_empty() {
            continue;
        }
        scan_chunk(&lines[chunk_start..=idx], chunk_start, body_start, &norm, res, count_words);
        chunk_start = idx + 1;
        for inc in includes {
            visit(root, &resolve_include(root, &inc), read, res, seen, depth + 1, count_words && idx >= body_start);
        }
    }
    if chunk_start < lines.len() {
        scan_chunk(&lines[chunk_start..], chunk_start, body_start, &norm, res, count_words);
    }
}

fn scan_chunk(lines: &[&str], offset: usize, body_start: usize, file: &Path, res: &mut ScanResult, count: bool) {
    let mut partial = ScanResult::default();
    scan_text(&lines.join("\n"), file, &mut partial);
    for (k, v) in partial.citations {
        res.citations.entry(k).or_default().extend(v.into_iter().map(|mut u| {
            u.line += offset;
            u
        }));
    }
    res.nocite_all |= partial.nocite_all;
    res.outline.extend(partial.outline.into_iter().map(|mut o| {
        o.line += offset;
        o
    }));
    res.todos.extend(partial.todos.into_iter().map(|mut t| {
        t.line += offset;
        t
    }));
    res.labels.extend(partial.labels.into_iter().map(|(l, f, n)| (l, f, n + offset)));
    if count {
        // Only count the lines of this chunk that are in the body.
        let skip = body_start.saturating_sub(offset).min(lines.len());
        let body_lines = &lines[skip..];
        let body = body_lines.join("\n");
        res.words += count_words(body_only(&body));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn comments_are_stripped() {
        assert_eq!(strip_comment("text % comment"), "text ");
        assert_eq!(strip_comment(r"50\% of it % c"), r"50\% of it ");
        assert_eq!(strip_comment(r"a \\% comment"), r"a \\");
        assert_eq!(strip_comment("no comment"), "no comment");
    }

    #[test]
    fn finds_cite_keys() {
        assert_eq!(cite_keys_in_line(r"see \cite{a, b} and \citep[p.~3]{c}"), vec!["a", "b", "c"]);
        assert_eq!(cite_keys_in_line(r"\parencite[see][12]{d}\textcite*{e}"), vec!["d", "e"]);
        assert_eq!(cite_keys_in_line(r"\cites[a]{x}[b]{y,z}"), vec!["x", "y", "z"]);
        assert_eq!(cite_keys_in_line(r"\Citeauthor{f} \nocite{*}"), vec!["f", "*"]);
        assert!(cite_keys_in_line(r"\citestyle{numeric} \label{x}").is_empty());
        assert!(cite_keys_in_line(r"\\cite").is_empty());
    }

    #[test]
    fn finds_includes() {
        assert_eq!(includes_in_line(r"\input{chapters/intro}\include{appendix.tex}"), vec!["chapters/intro", "appendix.tex"]);
        assert_eq!(includes_in_line(r"\import{sections/}{results}"), vec!["sections/results"]);
        assert!(includes_in_line(r"\inputencoding{utf8}").is_empty());
    }

    #[test]
    fn outline_and_todos() {
        let mut r = ScanResult::default();
        let text = "\\chapter{Intro}\n\\section*[short]{Long \\emph{Title}}\n% TODO: fix this\n\\todo{add figure}\n";
        scan_text(text, Path::new("a.tex"), &mut r);
        assert_eq!(r.outline.len(), 2);
        assert_eq!(r.outline[0], OutlineItem { level: 1, title: "Intro".into(), file: "a.tex".into(), line: 1 });
        assert_eq!(r.outline[1].title, "Long Title");
        assert_eq!(r.outline[1].level, 2);
        let todos: Vec<_> = r.todos.iter().map(|t| (t.text.as_str(), t.line)).collect();
        assert_eq!(todos, vec![("fix this", 3), ("add figure", 4)]);
    }

    #[test]
    fn word_count_ignores_markup_and_math() {
        assert_eq!(count_words("Hello world"), 2);
        assert_eq!(count_words(r"\section{Two words} and \emph{three} here"), 5);
        assert_eq!(count_words(r"Euler $e^{i\pi}+1=0$ is nice"), 3);
        assert_eq!(count_words(r"As shown \cite{smith2020} in \ref{fig:x}."), 3);
        assert_eq!(count_words("one % two three\nfour"), 2);
        assert_eq!(count_words("\\begin{equation}\nx = y + z\n\\end{equation}\nafter"), 1);
        assert_eq!(count_words(r"state-of-the-art isn't 3D"), 3);
        assert_eq!(count_words(r"Before \[ a + b \] after"), 2);
    }

    #[test]
    fn document_scan_follows_includes_in_order() {
        let mut files: HashMap<PathBuf, String> = HashMap::new();
        let root = PathBuf::from("/proj");
        files.insert(
            root.join("main.tex"),
            "\\documentclass{report}\n\\usepackage{x}\n\\begin{document}\n\\chapter{One}\n\\input{ch/two}\n\\chapter{Three}\n\\cite{a}\n\\input{main}\n\\end{document}\n".into(),
        );
        files.insert(root.join("ch/two.tex"), "\\chapter{Two}\nText \\cite{a,b}\n% TODO later\n".into());
        let read = |p: &Path| files.get(p).cloned();
        let r = scan_document(&root, &root.join("main.tex"), &read);
        assert_eq!(r.files, vec![root.join("main.tex"), root.join("ch/two.tex")], "cycles are ignored");
        let titles: Vec<_> = r.outline.iter().map(|o| o.title.as_str()).collect();
        assert_eq!(titles, vec!["One", "Two", "Three"]);
        assert_eq!(r.outline[2].line, 6);
        assert_eq!(r.citations["a"].len(), 2);
        assert_eq!(r.citations["a"][0], CiteUse { file: root.join("ch/two.tex"), line: 2 });
        assert_eq!(r.citations["a"][1], CiteUse { file: root.join("main.tex"), line: 7 });
        assert_eq!(r.citations["b"].len(), 1);
        assert_eq!(r.todos.len(), 1);
        assert!(r.words >= 4, "words: {}", r.words);
    }

    #[test]
    fn labels_are_collected_with_lines() {
        assert_eq!(labels_in_line(r"\section{A}\label{sec:a} \label{ x }"), vec!["sec:a", "x"]);
        let mut r = ScanResult::default();
        scan_text("text\n\\label{eq:1}", Path::new("m.tex"), &mut r);
        assert_eq!(r.labels, vec![("eq:1".to_string(), PathBuf::from("m.tex"), 2)]);
    }

    #[test]
    fn nocite_star_is_flagged() {
        let mut r = ScanResult::default();
        scan_text(r"\nocite{*}", Path::new("m.tex"), &mut r);
        assert!(r.nocite_all);
        assert!(r.citations.is_empty());
    }

    #[test]
    fn include_resolution_adds_tex_extension() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("fig.tikz"), "").unwrap();
        assert_eq!(resolve_include(dir.path(), "ch/intro"), dir.path().join("ch/intro.tex"));
        assert_eq!(resolve_include(dir.path(), "fig.tikz"), dir.path().join("fig.tikz"));
    }
}
