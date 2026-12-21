//! Scanning a whole document: following `\input` and `\include` from the main
//! file, and collecting what each chunk of lines holds.

use super::*;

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
        scan_definitions(code, res);
    }
    res.words += count_words(body_only(text));
}

/// Packages, commands and environments a line loads or defines.
pub(super) fn scan_definitions(code: &str, res: &mut ScanResult) {
    for p in packages_in_line(code) {
        if !res.packages.contains(&p) {
            res.packages.push(p);
        }
    }
    for m in macros_in_line(code) {
        if !res.macros.iter().any(|(n, _)| *n == m.0) {
            res.macros.push(m);
        }
    }
    for e in environments_in_line(code) {
        if !res.environments.contains(&e) {
            res.environments.push(e);
        }
    }
}

/// For a main file, only the part after `\begin{document}` is prose.
pub(super) fn body_only(text: &str) -> &str {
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
    // The project's own packages (`\usepackage{mystyle}` with a
    // mystyle.sty next to it): what they load and define counts too.
    let mut i = 0;
    while i < res.packages.len() {
        let sty = root.join(format!("{}.sty", res.packages[i]));
        if seen.insert(crate::fsutil::normalize(&sty))
            && let Some(text) = read(&sty)
        {
            for raw in text.lines() {
                scan_definitions(strip_comment(raw), &mut res);
            }
        }
        i += 1;
    }
    res
}

/// `count_words`: whether this file contributes to the word count (files
/// included from the main file's preamble do not).
pub(super) fn visit(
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

pub(super) fn scan_chunk(lines: &[&str], offset: usize, body_start: usize, file: &Path, res: &mut ScanResult, count: bool) {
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
    for p in partial.packages {
        if !res.packages.contains(&p) {
            res.packages.push(p);
        }
    }
    for m in partial.macros {
        if !res.macros.iter().any(|(n, _)| *n == m.0) {
            res.macros.push(m);
        }
    }
    for e in partial.environments {
        if !res.environments.contains(&e) {
            res.environments.push(e);
        }
    }
    if count {
        // Only count the lines of this chunk that are in the body.
        let skip = body_start.saturating_sub(offset).min(lines.len());
        let body_lines = &lines[skip..];
        let body = body_lines.join("\n");
        res.words += count_words(body_only(&body));
    }
}
