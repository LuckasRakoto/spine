//! LaTeX syntax highlighting for the editor.

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontId};
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tok {
    Text,
    Comment,
    Command,
    /// \chapter, \section, … and \begin/\end
    Structure,
    /// \cite, \ref, \label, …
    Reference,
    /// Arguments of \begin{…} / \end{…}
    Environment,
    Math,
    Brace,
    Special,
}

const STRUCTURE: &[&str] = &[
    "part", "chapter", "section", "subsection", "subsubsection", "paragraph", "subparagraph", "begin", "end",
    "documentclass", "usepackage", "input", "include", "item", "maketitle", "tableofcontents", "appendix",
];

const MATH_ENVS: &[&str] = &["equation", "equation*", "align", "align*", "gather", "gather*", "multline", "multline*", "displaymath", "math", "eqnarray", "eqnarray*"];

fn is_reference(cmd: &str) -> bool {
    let l = cmd.to_ascii_lowercase();
    l.contains("cite") || l.ends_with("ref") || l == "label" || l == "url" || l == "href"
}

/// Tokenize LaTeX source into highlighted ranges covering the whole text.
pub fn tokenize(text: &str) -> Vec<(Range<usize>, Tok)> {
    let b = text.as_bytes();
    let mut out: Vec<(Range<usize>, Tok)> = Vec::new();
    let mut push = |r: Range<usize>, t: Tok, out: &mut Vec<(Range<usize>, Tok)>| {
        if r.is_empty() {
            return;
        }
        if let Some(last) = out.last_mut() {
            if last.1 == t && last.0.end == r.start {
                last.0.end = r.end;
                return;
            }
        }
        out.push((r, t));
    };
    let mut i = 0;
    // Math state: None, or the closing delimiter we wait for.
    let mut math: Option<&'static str> = None;
    let mut math_env: Option<String> = None;
    let mut env_arg_pending = false;
    while i < b.len() {
        let c = b[i];
        let in_math = math.is_some() || math_env.is_some();
        match c {
            b'%' => {
                let end = text[i..].find('\n').map(|n| i + n).unwrap_or(b.len());
                push(i..end, Tok::Comment, &mut out);
                i = end;
            }
            b'\\' => {
                let start = i;
                let mut j = i + 1;
                while j < b.len() && (b[j].is_ascii_alphabetic() || b[j] == b'@') {
                    j += 1;
                }
                if j == i + 1 {
                    // control symbol
                    let end = (i + 2).min(b.len());
                    let sym = &text[i + 1..end];
                    match sym {
                        "(" if !in_math => math = Some("\\)"),
                        "[" if !in_math => math = Some("\\]"),
                        ")" | "]" if math == Some(if sym == ")" { "\\)" } else { "\\]" }) => {
                            push(start..end, Tok::Math, &mut out);
                            math = None;
                            i = end;
                            continue;
                        }
                        _ => {}
                    }
                    let tok = if math.is_some() || math_env.is_some() { Tok::Math } else { Tok::Special };
                    push(start..end, tok, &mut out);
                    i = end;
                    continue;
                }
                let name = &text[i + 1..j];
                let tok = if in_math && name != "end" {
                    Tok::Math
                } else if STRUCTURE.contains(&name) {
                    Tok::Structure
                } else if is_reference(name) {
                    Tok::Reference
                } else {
                    Tok::Command
                };
                if name == "begin" || name == "end" {
                    env_arg_pending = true;
                    // detect math environments
                    if let Some(rest) = text[j..].strip_prefix('{') {
                        if let Some(close) = rest.find('}') {
                            let env = &rest[..close];
                            if name == "begin" && MATH_ENVS.contains(&env) && math_env.is_none() {
                                math_env = Some(env.to_string());
                            } else if name == "end" && math_env.as_deref() == Some(env) {
                                math_env = None;
                            }
                        }
                    }
                }
                push(start..j, tok, &mut out);
                i = j;
            }
            b'{' if env_arg_pending => {
                env_arg_pending = false;
                let close = text[i..].find('}').map(|n| i + n).unwrap_or(b.len() - 1);
                push(i..i + 1, Tok::Brace, &mut out);
                push(i + 1..close, Tok::Environment, &mut out);
                push(close..(close + 1).min(b.len()), Tok::Brace, &mut out);
                i = close + 1;
            }
            b'$' => {
                let double = b.get(i + 1) == Some(&b'$');
                let len = if double { 2 } else { 1 };
                let delim = if double { "$$" } else { "$" };
                if math == Some(delim) {
                    math = None;
                } else if math.is_none() && math_env.is_none() {
                    math = Some(delim);
                }
                push(i..i + len, Tok::Math, &mut out);
                i += len;
            }
            b'{' | b'}' | b'[' | b']' => {
                env_arg_pending = false;
                push(i..i + 1, if in_math { Tok::Math } else { Tok::Brace }, &mut out);
                i += 1;
            }
            b'&' | b'~' | b'#' | b'^' | b'_' => {
                push(i..i + 1, if in_math { Tok::Math } else { Tok::Special }, &mut out);
                i += 1;
            }
            _ => {
                if !c.is_ascii_whitespace() {
                    env_arg_pending = false;
                }
                // advance one UTF-8 char
                let len = utf8_len(c);
                let end = (i + len).min(b.len());
                push(i..end, if in_math { Tok::Math } else { Tok::Text }, &mut out);
                i = end;
            }
        }
    }
    out
}

fn utf8_len(first: u8) -> usize {
    match first {
        0x00..=0x7F => 1,
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        _ => 4,
    }
}

pub struct Palette {
    pub text: Color32,
    pub comment: Color32,
    pub command: Color32,
    pub structure: Color32,
    pub reference: Color32,
    pub environment: Color32,
    pub math: Color32,
    pub brace: Color32,
    pub special: Color32,
}

impl Palette {
    pub fn new(dark: bool) -> Self {
        if dark {
            Self {
                text: Color32::from_rgb(220, 220, 215),
                comment: Color32::from_rgb(110, 130, 110),
                command: Color32::from_rgb(120, 180, 255),
                structure: Color32::from_rgb(230, 150, 255),
                reference: Color32::from_rgb(255, 190, 110),
                environment: Color32::from_rgb(110, 220, 200),
                math: Color32::from_rgb(160, 220, 120),
                brace: Color32::from_rgb(170, 170, 170),
                special: Color32::from_rgb(255, 120, 120),
            }
        } else {
            Self {
                text: Color32::from_rgb(30, 30, 30),
                comment: Color32::from_rgb(100, 130, 100),
                command: Color32::from_rgb(20, 80, 200),
                structure: Color32::from_rgb(140, 30, 170),
                reference: Color32::from_rgb(180, 90, 0),
                environment: Color32::from_rgb(0, 120, 110),
                math: Color32::from_rgb(40, 120, 20),
                brace: Color32::from_rgb(110, 110, 110),
                special: Color32::from_rgb(190, 30, 30),
            }
        }
    }

    fn color(&self, t: Tok) -> Color32 {
        match t {
            Tok::Text => self.text,
            Tok::Comment => self.comment,
            Tok::Command => self.command,
            Tok::Structure => self.structure,
            Tok::Reference => self.reference,
            Tok::Environment => self.environment,
            Tok::Math => self.math,
            Tok::Brace => self.brace,
            Tok::Special => self.special,
        }
    }
}

/// Build a layout job for LaTeX (or plain text when `latex` is false).
pub fn layout_job(text: &str, font_size: f32, dark: bool, latex: bool) -> LayoutJob {
    let pal = Palette::new(dark);
    let font = FontId::monospace(font_size);
    let mut job = LayoutJob::default();
    if !latex {
        job.append(text, 0.0, TextFormat { font_id: font, color: pal.text, ..Default::default() });
        return job;
    }
    for (range, tok) in tokenize(text) {
        let mut fmt = TextFormat { font_id: font.clone(), color: pal.color(tok), ..Default::default() };
        if tok == Tok::Comment {
            fmt.italics = true;
        }
        job.append(&text[range], 0.0, fmt);
    }
    job
}

/// Highlighter with a one-entry cache keyed by the text content.
#[derive(Default)]
pub struct CachedHighlighter {
    key: Option<(u64, u32, bool, bool)>,
    job: Option<LayoutJob>,
}

impl CachedHighlighter {
    pub fn job(&mut self, text: &str, font_size: f32, dark: bool, latex: bool) -> LayoutJob {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        text.hash(&mut h);
        let key = (h.finish(), font_size.to_bits(), dark, latex);
        if self.key != Some(key) {
            self.job = Some(layout_job(text, font_size, dark, latex));
            self.key = Some(key);
        }
        self.job.clone().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toks(s: &str) -> Vec<(&str, Tok)> {
        tokenize(s).into_iter().map(|(r, t)| (&s[r], t)).collect()
    }

    #[test]
    fn tokens_cover_entire_text() {
        let s = "\\section{Intro} text $x^2$ % c\n\\begin{equation} a=b \\end{equation} é \\cite{k}";
        let t = tokenize(s);
        let mut pos = 0;
        for (r, _) in &t {
            assert_eq!(r.start, pos, "gap or overlap at {pos}");
            pos = r.end;
        }
        assert_eq!(pos, s.len());
    }

    #[test]
    fn classifies_commands_and_comments() {
        let t = toks("\\section{A} \\textbf{b} % note\n\\cite{k}");
        assert_eq!(t[0], ("\\section", Tok::Structure));
        assert!(t.contains(&("\\textbf", Tok::Command)));
        assert!(t.contains(&("% note", Tok::Comment)));
        assert!(t.contains(&("\\cite", Tok::Reference)));
    }

    #[test]
    fn escaped_percent_is_not_comment() {
        let t = toks("50\\% done");
        assert!(t.iter().all(|(_, k)| *k != Tok::Comment));
        assert!(t.contains(&("\\%", Tok::Special)));
    }

    #[test]
    fn math_regions() {
        let t = toks("a $x + y$ b");
        assert!(t.contains(&("$x + y$", Tok::Math)));
        assert_eq!(t.last().unwrap(), &(" b", Tok::Text));
        let t = toks("\\[ e^x \\] after");
        assert!(t.iter().any(|(s, k)| s.contains("e^x") && *k == Tok::Math));
        assert_eq!(t.last().unwrap(), &(" after", Tok::Text));
        let t = toks("\\begin{align} x &= 1 \\end{align} y");
        assert!(t.contains(&("align", Tok::Environment)));
        assert!(t.iter().any(|(s, k)| s.contains("x ") && *k == Tok::Math));
        assert_eq!(t.last().unwrap(), &(" y", Tok::Text));
    }

    #[test]
    fn unterminated_constructs_do_not_panic() {
        for s in ["\\", "$", "\\begin{", "{{{", "% only", "é\\", "\\begin"] {
            let _ = tokenize(s);
        }
    }

    #[test]
    fn cache_returns_same_job_for_same_text() {
        let mut c = CachedHighlighter::default();
        let a = c.job("\\a", 12.0, true, true);
        let b = c.job("\\a", 12.0, true, true);
        assert_eq!(a.text, b.text);
        let d = c.job("\\b", 12.0, true, true);
        assert_eq!(d.text, "\\b");
    }
}
