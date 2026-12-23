//! Lightweight scanning of LaTeX sources: citation commands, `\input` /
//! `\include` graph, document outline, TODOs and an approximate word count.
//! This is not a TeX parser; it aims to be fast and right for typical thesis code.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

mod document;
pub(crate) mod names;
mod words;

pub(crate) use document::scan_document;
pub(crate) use words::count_words;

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
    /// Packages loaded with `\usepackage` / `\RequirePackage`, in order, each once.
    pub packages: Vec<String>,
    /// Commands the project defines (`\newcommand{\R}{…}`): (name with its
    /// backslash, number of arguments).
    pub macros: Vec<(String, usize)>,
    /// Environments the project defines (`\newenvironment{…}`).
    pub environments: Vec<String>,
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

/// Packages loaded on a line: `\usepackage[opts]{a, b}` → `a`, `b`.
pub fn packages_in_line(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (name, end) in commands(line) {
        if name != "usepackage" && name != "RequirePackage" {
            continue;
        }
        let mut i = skip_spaces(line, end);
        if line.as_bytes().get(i) == Some(&b'[') {
            let Some(close) = line[i..].find(']') else { continue };
            i = skip_spaces(line, i + close + 1);
        }
        if let Some((g, _)) = read_group(line, i) {
            out.extend(g.split(',').map(str::trim).filter(|p| !p.is_empty()).map(String::from));
        }
    }
    out
}

/// A command defined on a line, and how many arguments it takes:
/// `\newcommand{\vect}[1]{…}` → (`\vect`, 1). Also `\renewcommand`,
/// `\providecommand`, `\DeclareMathOperator`, `\NewDocumentCommand` and `\def`.
pub fn macros_in_line(line: &str) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    let b = line.as_bytes();
    for (name, end) in commands(line) {
        let kind = name.trim_end_matches('*');
        let xparse = matches!(kind, "NewDocumentCommand" | "RenewDocumentCommand" | "ProvideDocumentCommand" | "DeclareDocumentCommand");
        if !(xparse || matches!(kind, "newcommand" | "renewcommand" | "providecommand" | "DeclareMathOperator" | "def" | "gdef")) {
            continue;
        }
        let mut i = skip_spaces(line, end);
        if b.get(i) == Some(&b'*') {
            i = skip_spaces(line, i + 1);
        }
        // The name, in braces or not.
        let (macro_name, next) = if let Some((g, n)) = read_group(line, i) {
            (g.trim(), n)
        } else {
            let start = i;
            if b.get(i) != Some(&b'\\') {
                continue;
            }
            let mut j = i + 1;
            while j < b.len() && (b[j].is_ascii_alphabetic() || b[j] == b'@') {
                j += 1;
            }
            (&line[start..j], j)
        };
        if macro_name.len() < 2 || !macro_name.starts_with('\\') || !macro_name[1..].chars().all(|c| c.is_ascii_alphabetic()) {
            continue;
        }
        let i = skip_spaces(line, next);
        let args = if xparse {
            read_group(line, i).map(|(spec, _)| spec.split_whitespace().filter(|a| a.starts_with('m')).count()).unwrap_or(0)
        } else if kind == "def" || kind == "gdef" {
            line[i..].bytes().take_while(|&c| c != b'{').filter(|&c| c == b'#').count()
        } else if b.get(i) == Some(&b'[') {
            line[i + 1..].split(']').next().and_then(|n| n.trim().parse().ok()).unwrap_or(0)
        } else {
            0
        };
        out.push((macro_name.to_string(), args.min(9)));
    }
    out
}

/// Environments defined on a line with `\newenvironment{name}`.
pub fn environments_in_line(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (name, end) in commands(line) {
        if matches!(name, "newenvironment" | "renewenvironment" | "NewDocumentEnvironment" | "newtheorem") {
            let i = skip_spaces(line, end);
            let i = if line.as_bytes().get(i) == Some(&b'*') { skip_spaces(line, i + 1) } else { i };
            if let Some((g, _)) = read_group(line, i)
                && !g.trim().is_empty()
            {
                out.push(g.trim().to_string());
            }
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

#[cfg(test)]
mod tests;
