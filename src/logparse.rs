//! Parse a TeX `.log` file into errors, warnings and bad boxes with file and
//! line information. The compiler sets `max_print_line` very high so lines are
//! not wrapped, which keeps this parser simple and reliable.

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    Error,
    Warning,
    BadBox,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    /// File as printed by TeX (often `./chapters/x.tex`), if known.
    pub file: Option<String>,
    /// 1-based line, if known.
    pub line: Option<usize>,
    pub message: String,
}

fn looks_like_file(tok: &str) -> bool {
    if tok.is_empty() {
        return false;
    }
    if tok.starts_with("./") || tok.starts_with('/') || tok.starts_with("../") || tok.contains(":\\") || tok.contains(":/") {
        return true;
    }
    match tok.rsplit_once('.') {
        Some((stem, ext)) => {
            !stem.is_empty() && !ext.is_empty() && ext.len() <= 6 && ext.chars().all(|c| c.is_ascii_alphabetic())
        }
        None => false,
    }
}

/// Track the `(file ... )` nesting TeX prints while reading files.
#[derive(Default)]
struct FileStack {
    stack: Vec<Option<String>>,
}

impl FileStack {
    fn current(&self) -> Option<String> {
        self.stack.iter().rev().find_map(|f| f.clone())
    }

    fn feed(&mut self, line: &str) {
        let chars: Vec<char> = line.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            match chars[i] {
                '(' => {
                    let mut j = i + 1;
                    while j < chars.len() && !chars[j].is_whitespace() && chars[j] != '(' && chars[j] != ')' {
                        j += 1;
                    }
                    let tok: String = chars[i + 1..j].iter().collect();
                    self.stack.push(if looks_like_file(&tok) { Some(tok) } else { None });
                    i = j;
                }
                ')' => {
                    self.stack.pop();
                    i += 1;
                }
                _ => i += 1,
            }
        }
    }
}

/// `./main.tex:7: Undefined control sequence.` → (file, line, message)
fn parse_file_line_error(line: &str) -> Option<(String, usize, String)> {
    // Find ":<digits>: " where the part before is a plausible file name.
    let bytes = line.as_bytes();
    let mut search = 0;
    while let Some(rel) = line[search..].find(':') {
        let colon = search + rel;
        let mut j = colon + 1;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            j += 1;
        }
        if j > colon + 1 && j < bytes.len() && bytes[j] == b':' {
            let file = &line[..colon];
            if looks_like_file(file) && !file.contains(' ') {
                let n = line[colon + 1..j].parse().ok()?;
                let msg = line[j + 1..].trim().to_string();
                return Some((file.to_string(), n, msg));
            }
        }
        search = colon + 1;
    }
    None
}

fn input_line_number(msg: &str) -> Option<usize> {
    let idx = msg.rfind("input line ")?;
    msg[idx + "input line ".len()..].chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().ok()
}

fn badbox_line_number(msg: &str) -> Option<usize> {
    for pat in ["at lines ", "at line ", "detected at line "] {
        if let Some(idx) = msg.rfind(pat) {
            return msg[idx + pat.len()..].chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().ok();
        }
    }
    None
}

pub fn parse_log(log: &str) -> Vec<Diagnostic> {
    let lines: Vec<&str> = log.lines().collect();
    let mut out: Vec<Diagnostic> = Vec::new();
    let mut files = FileStack::default();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if let Some((file, n, msg)) = parse_file_line_error(line) {
            let mut message = msg;
            // Attach the `l.N context` line if present a few lines below.
            if let Some(ctx) = lines.iter().skip(i + 1).take(4).find(|l| l.starts_with("l.")) {
                let ctx = ctx.split_once(' ').map(|x| x.1).unwrap_or("").trim();
                if !ctx.is_empty() {
                    message = format!("{message}  ➡ {ctx}");
                }
            }
            out.push(Diagnostic { severity: Severity::Error, file: Some(file), line: Some(n), message });
            i += 1;
            continue;
        }
        if let Some(msg) = line.strip_prefix("! ") {
            let mut line_no = None;
            let mut message = msg.trim().to_string();
            for l in lines.iter().skip(i + 1).take(8) {
                if let Some(rest) = l.strip_prefix("l.") {
                    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
                    line_no = digits.parse().ok();
                    let ctx = rest[digits.len()..].trim();
                    if !ctx.is_empty() {
                        message = format!("{message}  ➡ {ctx}");
                    }
                    break;
                }
            }
            out.push(Diagnostic { severity: Severity::Error, file: files.current(), line: line_no, message });
            i += 1;
            continue;
        }
        let warning = if let Some(rest) = line.strip_prefix("LaTeX Warning: ") {
            Some((rest.to_string(), None))
        } else if line.starts_with("LaTeX Font Warning:") || line.starts_with("LaTeX Font Info:") {
            None
        } else if let Some((pkg, rest)) = package_warning(line) {
            Some((format!("{pkg}: {rest}"), Some(pkg)))
        } else {
            None
        };
        if let Some((mut message, pkg)) = warning {
            // Continuation lines: indented, or prefixed with `(pkgname)`.
            let mut j = i + 1;
            while j < lines.len() {
                let l = lines[j];
                let cont = match &pkg {
                    Some(p) => l.strip_prefix(&format!("({p})")).map(str::trim),
                    None => {
                        if !l.trim().is_empty() && l.starts_with(' ') { Some(l.trim()) } else { None }
                    }
                };
                match cont {
                    Some(c) => {
                        message.push(' ');
                        message.push_str(c);
                        j += 1;
                    }
                    None => break,
                }
            }
            let message = message.split_whitespace().collect::<Vec<_>>().join(" ");
            let line_no = input_line_number(&message);
            out.push(Diagnostic { severity: Severity::Warning, file: files.current(), line: line_no, message });
            i = j;
            continue;
        }
        if line.starts_with("Overfull \\") || line.starts_with("Underfull \\") {
            out.push(Diagnostic {
                severity: Severity::BadBox,
                file: files.current(),
                line: badbox_line_number(line),
                message: line.trim().to_string(),
            });
            i += 1;
            continue;
        }
        files.feed(line);
        i += 1;
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|d| seen.insert((d.severity, d.file.clone(), d.line, d.message.clone())));
    out
}

/// `Package natbib Warning: Citation ...` or `Class memoir Warning: ...`
fn package_warning(line: &str) -> Option<(String, String)> {
    for prefix in ["Package ", "Class "] {
        if let Some(rest) = line.strip_prefix(prefix) {
            if let Some((name, msg)) = rest.split_once(" Warning: ") {
                if !name.contains(' ') {
                    return Some((name.to_string(), msg.to_string()));
                }
            }
        }
    }
    if let Some(rest) = line.strip_prefix("pdfTeX warning") {
        return Some(("pdfTeX".into(), rest.trim_start_matches([':', ' ']).to_string()));
    }
    None
}

/// Whether the log asks for another run (labels / citations changed).
pub fn needs_rerun(log: &str) -> bool {
    log.contains("Rerun to get") || log.contains("Label(s) may have changed") || log.contains("Please rerun LaTeX")
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = r"This is pdfTeX, Version 3.141592653-2.6-1.40.28 (TeX Live 2026) (preloaded format=pdflatex 2026.1.1)
 file:line:error style messages enabled.
(./main.tex
LaTeX2e <2025-11-01>
(/usr/local/texlive/2026/texmf-dist/tex/latex/base/report.cls
Document Class: report 2024/06/29 v1.4n Standard LaTeX document class
(/usr/local/texlive/2026/texmf-dist/tex/latex/base/size10.clo))
Chapter 1.

LaTeX Warning: Citation `missingkey' on page 1 undefined on input line 5.

(./ch/two.tex
LaTeX Warning: Reference `nolabel' on page 1 undefined on input line 1.

Overfull \hbox (12.0pt too wide) in paragraph at lines 3--4
[]
)
./main.tex:7: Undefined control sequence.
l.7 \undefinedcommand

The control sequence at the end of the top line

Package rerunfilecheck Warning: File `main.out' has changed.
(rerunfilecheck)                Rerun to get outlines right
(rerunfilecheck)                or use package `bookmark'.

LaTeX Warning: There were undefined references.

LaTeX Font Warning: Font shape `OT1/cmr/m/n' undefined
)";

    #[test]
    fn parses_errors_with_file_and_line() {
        let d = parse_log(LOG);
        let errors: Vec<_> = d.iter().filter(|d| d.severity == Severity::Error).collect();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].file.as_deref(), Some("./main.tex"));
        assert_eq!(errors[0].line, Some(7));
        assert!(errors[0].message.starts_with("Undefined control sequence."));
        assert!(errors[0].message.contains("\\undefinedcommand"));
    }

    #[test]
    fn warnings_get_file_from_paren_stack() {
        let d = parse_log(LOG);
        let w: Vec<_> = d.iter().filter(|d| d.severity == Severity::Warning).collect();
        assert_eq!(w[0].file.as_deref(), Some("./main.tex"));
        assert_eq!(w[0].line, Some(5));
        assert!(w[0].message.contains("missingkey"));
        assert_eq!(w[1].file.as_deref(), Some("./ch/two.tex"));
        assert_eq!(w[1].line, Some(1));
        let pkg = w.iter().find(|d| d.message.starts_with("rerunfilecheck")).unwrap();
        assert!(pkg.message.contains("or use package `bookmark'"), "continuations joined: {}", pkg.message);
        assert!(!d.iter().any(|d| d.message.contains("Font shape")), "font warnings are ignored");
    }

    #[test]
    fn bad_boxes() {
        let d = parse_log(LOG);
        let b: Vec<_> = d.iter().filter(|d| d.severity == Severity::BadBox).collect();
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].file.as_deref(), Some("./ch/two.tex"));
        assert_eq!(b[0].line, Some(3));
    }

    #[test]
    fn classic_bang_errors() {
        let log = "(./main.tex\n! LaTeX Error: File `missing.sty' not found.\n\nType X to quit.\nl.3 \\usepackage\n{missing}\n)";
        let d = parse_log(log);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].severity, Severity::Error);
        assert_eq!(d[0].file.as_deref(), Some("./main.tex"));
        assert_eq!(d[0].line, Some(3));
    }

    #[test]
    fn duplicate_messages_are_merged() {
        let log = "(./a.tex\nLaTeX Warning: X on input line 2.\n\nLaTeX Warning: X on input line 2.\n)";
        assert_eq!(parse_log(log).len(), 1);
    }

    #[test]
    fn file_detection() {
        assert!(looks_like_file("./main.tex"));
        assert!(looks_like_file("/abs/path/report.cls"));
        assert!(looks_like_file("chapter.tex"));
        assert!(!looks_like_file("131.49199pt"));
        assert!(!looks_like_file("rerunfilecheck"));
        assert!(!looks_like_file(""));
    }

    #[test]
    fn file_line_error_requires_a_file() {
        assert!(parse_file_line_error("Note: 12: something").is_none());
        assert_eq!(
            parse_file_line_error("C:/thesis/ch/intro.tex:42: Missing $ inserted."),
            Some(("C:/thesis/ch/intro.tex".into(), 42, "Missing $ inserted.".into()))
        );
    }

    #[test]
    fn rerun_detection() {
        assert!(needs_rerun("LaTeX Warning: Label(s) may have changed. Rerun to get cross-references right."));
        assert!(!needs_rerun("all good"));
    }
}
