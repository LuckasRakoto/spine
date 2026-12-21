//! Reading a .bib file: entries, @string macros, comments and the errors
//! found on the way.

use super::*;

#[derive(Debug, Default)]
pub struct ParseResult {
    pub entries: Vec<BibEntry>,
    /// Human readable problems (the parser skips broken entries and continues).
    pub errors: Vec<String>,
}

/// Parse BibTeX source. Supports `@string` macros, `#` concatenation,
/// `{}`/`""` delimiters, bare numbers and the standard month macros.
/// `@comment` and `@preamble` are skipped.
pub fn parse_bibtex(src: &str) -> ParseResult {
    let mut p = Parser { s: src.as_bytes(), src, pos: 0, strings: default_strings() };
    let mut res = ParseResult::default();
    while let Some(at) = p.find_next_at() {
        p.pos = at + 1;
        let ty = p.ident().to_ascii_lowercase();
        p.skip_ws();
        let Some(open) = p.peek() else { break };
        if open != b'{' && open != b'(' {
            continue;
        }
        let close = if open == b'{' { b'}' } else { b')' };
        p.pos += 1;
        match ty.as_str() {
            "comment" | "preamble" => {
                p.pos -= 1;
                if p.skip_balanced().is_err() {
                    break;
                }
            }
            "string" => {
                p.skip_ws();
                let name = p.ident().to_ascii_lowercase();
                p.skip_ws();
                if p.peek() == Some(b'=') {
                    p.pos += 1;
                    match p.value() {
                        Ok(v) => {
                            p.strings.insert(name, v);
                        }
                        Err(e) => res.errors.push(e),
                    }
                }
                p.skip_until(close);
            }
            "" => {}
            _ => {
                let line = p.line_of(at);
                match p.entry_body(&ty, close) {
                    Ok(e) => res.entries.push(e),
                    Err(e) => {
                        res.errors.push(format!("line {line}: {e}"));
                        p.pos = at + 1;
                    }
                }
            }
        }
    }
    res
}

pub(super) fn default_strings() -> BTreeMap<String, String> {
    let months = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let full = [
        "January", "February", "March", "April", "May", "June", "July", "August", "September", "October",
        "November", "December",
    ];
    months.iter().zip(full).map(|(m, f)| (m.to_string(), f.to_string())).collect()
}

pub(super) struct Parser<'a> {
    s: &'a [u8],
    src: &'a str,
    pos: usize,
    strings: BTreeMap<String, String>,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.pos).copied()
    }

    fn line_of(&self, pos: usize) -> usize {
        self.s[..pos.min(self.s.len())].iter().filter(|&&b| b == b'\n').count() + 1
    }

    fn find_next_at(&self) -> Option<usize> {
        self.s[self.pos.min(self.s.len())..].iter().position(|&b| b == b'@').map(|i| i + self.pos)
    }

    fn skip_ws(&mut self) {
        while let Some(c) = self.peek() {
            if c.is_ascii_whitespace() {
                self.pos += 1;
            } else if c == b'%' {
                // line comment inside entries (biber accepts these)
                while let Some(c) = self.peek() {
                    self.pos += 1;
                    if c == b'\n' {
                        break;
                    }
                }
            } else {
                break;
            }
        }
    }

    fn ident(&mut self) -> &'a str {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if c.is_ascii_whitespace() || b"{}(),=#\"%".contains(&c) {
                break;
            }
            self.pos += 1;
        }
        &self.src[start..self.pos]
    }

    fn skip_until(&mut self, close: u8) {
        while let Some(c) = self.peek() {
            self.pos += 1;
            if c == close {
                break;
            }
        }
    }

    /// pos at an opening `{` or `(`; skip to after the matching close.
    fn skip_balanced(&mut self) -> Result<(), String> {
        let open = self.peek().ok_or("unexpected end")?;
        let close = if open == b'(' { b')' } else { b'}' };
        let mut depth = 0;
        while let Some(c) = self.peek() {
            self.pos += 1;
            if c == open {
                depth += 1;
            } else if c == close {
                depth -= 1;
                if depth == 0 {
                    return Ok(());
                }
            }
        }
        Err("unbalanced delimiters".into())
    }

    fn entry_body(&mut self, ty: &str, close: u8) -> Result<BibEntry, String> {
        self.skip_ws();
        let key = self.ident().trim().to_string();
        if key.is_empty() {
            return Err(format!("@{ty} entry without a citation key"));
        }
        let mut entry = BibEntry { entry_type: ty.to_string(), key, fields: BTreeMap::new() };
        loop {
            self.skip_ws();
            match self.peek() {
                None => return Err(format!("entry '{}' is not closed", entry.key)),
                Some(c) if c == close => {
                    self.pos += 1;
                    return Ok(entry);
                }
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b'@') => return Err(format!("entry '{}' is not closed", entry.key)),
                Some(_) => {
                    let name = self.ident().to_ascii_lowercase();
                    if name.is_empty() {
                        return Err(format!("unexpected character in entry '{}'", entry.key));
                    }
                    self.skip_ws();
                    if self.peek() != Some(b'=') {
                        return Err(format!("expected '=' after field '{name}' in '{}'", entry.key));
                    }
                    self.pos += 1;
                    let v = self.value()?;
                    entry.fields.insert(name, v);
                }
            }
        }
    }

    fn value(&mut self) -> Result<String, String> {
        let mut out = String::new();
        loop {
            self.skip_ws();
            match self.peek() {
                Some(b'{') => {
                    let start = self.pos + 1;
                    self.skip_balanced()?;
                    out.push_str(&self.src[start..self.pos - 1]);
                }
                Some(b'"') => {
                    self.pos += 1;
                    let start = self.pos;
                    let mut depth = 0;
                    loop {
                        match self.peek() {
                            None => return Err("unterminated quoted value".into()),
                            Some(b'{') => depth += 1,
                            Some(b'}') => depth -= 1,
                            Some(b'"') if depth == 0 => break,
                            _ => {}
                        }
                        self.pos += 1;
                    }
                    out.push_str(&self.src[start..self.pos]);
                    self.pos += 1;
                }
                Some(c) if c.is_ascii_alphanumeric() => {
                    let word = self.ident();
                    if word.chars().all(|c| c.is_ascii_digit()) {
                        out.push_str(word);
                    } else if let Some(v) = self.strings.get(&word.to_ascii_lowercase()) {
                        out.push_str(v);
                    } else {
                        out.push_str(word);
                    }
                }
                _ => return Err("expected a value".into()),
            }
            self.skip_ws();
            if self.peek() == Some(b'#') {
                self.pos += 1;
                continue;
            }
            return Ok(out.split_whitespace().collect::<Vec<_>>().join(" "));
        }
    }
}
