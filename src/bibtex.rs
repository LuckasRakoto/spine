//! BibTeX data model: entry types and their fields, a tolerant parser for
//! importing existing `.bib` files, a serializer, and citation-key generation.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Description of one BibTeX entry type and the fields the form should offer.
///
/// A required field written as `"author|editor"` means "at least one of".
pub struct EntryTypeSpec {
    pub name: &'static str,
    pub label: &'static str,
    pub required: &'static [&'static str],
    pub optional: &'static [&'static str],
}

pub const ENTRY_TYPES: &[EntryTypeSpec] = &[
    EntryTypeSpec {
        name: "article",
        label: "Journal article",
        required: &["author", "title", "journal", "year"],
        optional: &["volume", "number", "pages", "month", "doi", "url", "issn", "note"],
    },
    EntryTypeSpec {
        name: "inproceedings",
        label: "Conference paper",
        required: &["author", "title", "booktitle", "year"],
        optional: &[
            "editor", "volume", "number", "series", "pages", "address", "month",
            "organization", "publisher", "doi", "url", "note",
        ],
    },
    EntryTypeSpec {
        name: "book",
        label: "Book",
        required: &["author|editor", "title", "publisher", "year"],
        optional: &["volume", "number", "series", "address", "edition", "month", "isbn", "doi", "url", "note"],
    },
    EntryTypeSpec {
        name: "incollection",
        label: "Book chapter (own title)",
        required: &["author", "title", "booktitle", "publisher", "year"],
        optional: &[
            "editor", "volume", "number", "series", "chapter", "pages", "address", "edition",
            "month", "isbn", "doi", "url", "note",
        ],
    },
    EntryTypeSpec {
        name: "inbook",
        label: "Part of a book",
        required: &["author|editor", "title", "chapter|pages", "publisher", "year"],
        optional: &["volume", "number", "series", "address", "edition", "month", "isbn", "doi", "url", "note"],
    },
    EntryTypeSpec {
        name: "phdthesis",
        label: "PhD thesis",
        required: &["author", "title", "school", "year"],
        optional: &["type", "address", "month", "doi", "url", "note"],
    },
    EntryTypeSpec {
        name: "mastersthesis",
        label: "Master's thesis",
        required: &["author", "title", "school", "year"],
        optional: &["type", "address", "month", "doi", "url", "note"],
    },
    EntryTypeSpec {
        name: "techreport",
        label: "Technical report",
        required: &["author", "title", "institution", "year"],
        optional: &["type", "number", "address", "month", "doi", "url", "note"],
    },
    EntryTypeSpec {
        name: "misc",
        label: "Misc / preprint / web",
        required: &[],
        optional: &["author", "title", "howpublished", "year", "month", "eprint", "archiveprefix", "doi", "url", "note"],
    },
    EntryTypeSpec {
        name: "unpublished",
        label: "Unpublished",
        required: &["author", "title", "note"],
        optional: &["year", "month", "url"],
    },
    EntryTypeSpec {
        name: "manual",
        label: "Manual / documentation",
        required: &["title"],
        optional: &["author", "organization", "address", "edition", "year", "month", "url", "note"],
    },
    EntryTypeSpec {
        name: "proceedings",
        label: "Proceedings (whole volume)",
        required: &["title", "year"],
        optional: &["editor", "volume", "number", "series", "address", "month", "publisher", "organization", "url", "note"],
    },
];

/// Extra fields always offered in the form regardless of type.
pub const COMMON_EXTRA_FIELDS: &[&str] = &["abstract", "keywords"];

pub fn entry_spec(name: &str) -> Option<&'static EntryTypeSpec> {
    let lower = name.to_ascii_lowercase();
    ENTRY_TYPES.iter().find(|s| s.name == lower)
}

/// A single BibTeX entry. Field names are stored lower-case.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BibEntry {
    pub entry_type: String,
    pub key: String,
    pub fields: BTreeMap<String, String>,
}

impl Default for BibEntry {
    fn default() -> Self {
        Self { entry_type: "article".into(), key: String::new(), fields: BTreeMap::new() }
    }
}

impl BibEntry {
    pub fn get(&self, field: &str) -> &str {
        self.fields.get(field).map(|s| s.as_str()).unwrap_or("")
    }

    /// Set a field; empty / whitespace-only values remove the field.
    pub fn set(&mut self, field: &str, value: &str) {
        let field = field.trim().to_ascii_lowercase();
        if value.trim().is_empty() {
            self.fields.remove(&field);
        } else {
            self.fields.insert(field, value.to_string());
        }
    }

    /// Missing required fields (for `a|b` groups the whole group is reported).
    pub fn missing_required(&self) -> Vec<&'static str> {
        let Some(spec) = entry_spec(&self.entry_type) else { return vec![] };
        spec.required
            .iter()
            .copied()
            .filter(|group| !group.split('|').any(|f| !self.get(f).trim().is_empty()))
            .collect()
    }

    /// Fields in a sensible order: required, optional, then the rest alphabetically.
    pub fn ordered_fields(&self) -> Vec<(&str, &str)> {
        let mut order: Vec<&str> = Vec::new();
        if let Some(spec) = entry_spec(&self.entry_type) {
            for group in spec.required {
                order.extend(group.split('|'));
            }
            order.extend(spec.optional.iter().copied());
        }
        let mut out: Vec<(&str, &str)> = Vec::new();
        for name in &order {
            if let Some((k, v)) = self.fields.get_key_value(*name) {
                if !out.iter().any(|(n, _)| n == k) {
                    out.push((k.as_str(), v.as_str()));
                }
            }
        }
        for (k, v) in &self.fields {
            if !out.iter().any(|(n, _)| n == k) {
                out.push((k.as_str(), v.as_str()));
            }
        }
        out
    }

    pub fn to_bibtex(&self) -> String {
        let fields = self.ordered_fields();
        let width = fields.iter().map(|(k, _)| k.len()).max().unwrap_or(0);
        let mut s = format!("@{}{{{},\n", self.entry_type.to_ascii_lowercase(), self.key);
        for (k, v) in fields {
            let v = normalize_value(v);
            s.push_str(&format!("  {k:<width$} = {{{v}}},\n"));
        }
        s.push_str("}\n");
        s
    }

    /// Human readable title with LaTeX markup removed.
    pub fn display_title(&self) -> String {
        let t = latex_to_plain(self.get("title"));
        if t.is_empty() { "(untitled)".into() } else { t }
    }

    /// "Smith", "Smith & Jones" or "Smith et al.".
    pub fn display_authors(&self) -> String {
        let src = if self.get("author").is_empty() { self.get("editor") } else { self.get("author") };
        let names = split_authors(src);
        let last: Vec<String> = names.iter().map(|n| latex_to_plain(&last_name(n))).collect();
        match last.len() {
            0 => String::new(),
            1 => last[0].clone(),
            2 => format!("{} & {}", last[0], last[1]),
            _ => format!("{} et al.", last[0]),
        }
    }

    /// Venue: journal, booktitle, publisher, school… whichever exists first.
    pub fn display_venue(&self) -> String {
        for f in ["journal", "booktitle", "school", "institution", "publisher", "howpublished", "organization"] {
            let v = self.get(f);
            if !v.is_empty() {
                return latex_to_plain(v);
            }
        }
        String::new()
    }
}

/// Collapse internal newlines / runs of whitespace and make sure braces are
/// balanced so the written file always parses. BibTeX counts every brace
/// (even `\{`), so unmatched braces are dropped.
pub fn normalize_value(v: &str) -> String {
    let collapsed = v.split_whitespace().collect::<Vec<_>>().join(" ");
    if braces_balanced(&collapsed) {
        return collapsed;
    }
    // Drop closing braces without an opener, then the last unmatched openers.
    let mut kept: Vec<char> = Vec::with_capacity(collapsed.len());
    let mut open_positions = Vec::new();
    for c in collapsed.chars() {
        match c {
            '{' => {
                open_positions.push(kept.len());
                kept.push(c);
            }
            '}' => {
                if open_positions.pop().is_some() {
                    kept.push(c);
                }
            }
            _ => kept.push(c),
        }
    }
    for pos in open_positions.into_iter().rev() {
        kept.remove(pos);
    }
    let s: String = kept.into_iter().collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether braces are balanced the way BibTeX counts them.
pub fn braces_balanced(s: &str) -> bool {
    let mut depth: i64 = 0;
    for c in s.chars() {
        if c == '{' {
            depth += 1;
        } else if c == '}' {
            depth -= 1;
            if depth < 0 {
                return false;
            }
        }
    }
    depth == 0
}

/// Valid citation keys: non-empty, no whitespace, none of `{}(),"#%'=\~`.
pub fn is_valid_key(key: &str) -> bool {
    !key.is_empty()
        && !key.chars().any(|c| c.is_whitespace() || "{}(),\"#%'=\\~".contains(c))
}

// ---------------------------------------------------------------------------
// Names & plain-text conversion
// ---------------------------------------------------------------------------

/// Split a BibTeX author list on top-level " and ".
pub fn split_authors(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut cur = String::new();
    let words: Vec<&str> = s.split_whitespace().collect();
    for w in words {
        if depth == 0 && w.eq_ignore_ascii_case("and") {
            if !cur.trim().is_empty() {
                out.push(cur.trim().to_string());
            }
            cur.clear();
            continue;
        }
        for c in w.chars() {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(w);
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

/// Last name of "Last, First" or "First Last" (respects braces).
pub fn last_name(name: &str) -> String {
    let name = name.trim();
    if let Some((last, _)) = split_top_level_comma(name) {
        return last.trim().to_string();
    }
    if name.starts_with('{') && name.ends_with('}') && braces_balanced(&name[1..name.len() - 1]) {
        return name.to_string();
    }
    // last whitespace-separated token at brace depth 0
    let mut depth = 0;
    let mut split_at = 0;
    for (i, c) in name.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            c if c.is_whitespace() && depth == 0 => split_at = i + 1,
            _ => {}
        }
    }
    name[split_at..].to_string()
}

fn split_top_level_comma(s: &str) -> Option<(&str, &str)> {
    let mut depth = 0;
    for (i, c) in s.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            ',' if depth == 0 => return Some((&s[..i], &s[i + 1..])),
            _ => {}
        }
    }
    None
}

/// Remove LaTeX markup well enough for display and key generation:
/// accent macros (`{\"o}` → `ö`), braces, `\textit{..}` wrappers, `~`.
pub fn latex_to_plain(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '{' | '}' => i += 1,
            '~' => {
                out.push(' ');
                i += 1;
            }
            '\\' if i + 1 < chars.len() => {
                let n = chars[i + 1];
                if "\"'`^~=.".contains(n) || (n.is_ascii_alphabetic() && is_letter_accent(n) && i + 2 < chars.len() && !chars[i + 2].is_ascii_alphabetic()) {
                    // accent: \"o, \'{e}, \c c, \v{s}
                    let mut j = i + 2;
                    while j < chars.len() && (chars[j] == '{' || chars[j] == ' ') {
                        j += 1;
                    }
                    if j < chars.len() {
                        let base = if chars[j] == '\\' && j + 1 < chars.len() && (chars[j + 1] == 'i' || chars[j + 1] == 'j') {
                            j += 1;
                            chars[j]
                        } else {
                            chars[j]
                        };
                        out.push(apply_accent(n, base));
                        i = j + 1;
                    } else {
                        i = j;
                    }
                } else if n.is_ascii_alphabetic() {
                    let mut j = i + 1;
                    while j < chars.len() && chars[j].is_ascii_alphabetic() {
                        j += 1;
                    }
                    let name: String = chars[i + 1..j].iter().collect();
                    if let Some(rep) = named_symbol(&name) {
                        out.push_str(rep);
                    }
                    // skip one following space after a control word
                    if j < chars.len() && chars[j] == ' ' && named_symbol(&name).is_some() {
                        j += 1;
                    }
                    i = j;
                } else {
                    // escaped char like \& \% \_ \$
                    out.push(n);
                    i += 2;
                }
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_letter_accent(c: char) -> bool {
    matches!(c, 'c' | 'v' | 'u' | 'H' | 'k' | 'r' | 'd' | 'b')
}

fn named_symbol(name: &str) -> Option<&'static str> {
    Some(match name {
        "ss" => "ß",
        "o" => "ø",
        "O" => "Ø",
        "ae" => "æ",
        "AE" => "Æ",
        "oe" => "œ",
        "OE" => "Œ",
        "aa" => "å",
        "AA" => "Å",
        "l" => "ł",
        "L" => "Ł",
        "i" => "ı",
        "LaTeX" => "LaTeX",
        "TeX" => "TeX",
        "textendash" => "–",
        "textemdash" => "—",
        "and" => "and",
        _ => return None,
    })
}

fn apply_accent(accent: char, base: char) -> char {
    let table: &[(char, &str, &str)] = &[
        ('"', "aeiouyAEIOU", "äëïöüÿÄËÏÖÜ"),
        ('\'', "aeiouycnszAEIOUYCNSZ", "áéíóúýćńśźÁÉÍÓÚÝĆŃŚŹ"),
        ('`', "aeiouAEIOU", "àèìòùÀÈÌÒÙ"),
        ('^', "aeiouAEIOU", "âêîôûÂÊÎÔÛ"),
        ('~', "anoANO", "ãñõÃÑÕ"),
        ('c', "csCS", "çşÇŞ"),
        ('v', "csznrezCSZNREZ", "čšžňřěžČŠŽŇŘĚŽ"),
        ('H', "ouOU", "őűŐŰ"),
        ('r', "auAU", "åůÅŮ"),
        ('u', "agAG", "ăğĂĞ"),
        ('=', "aeiouAEIOU", "āēīōūĀĒĪŌŪ"),
        ('.', "zeZEI", "żėŻĖİ"),
        ('k', "aeAE", "ąęĄĘ"),
    ];
    for (a, from, to) in table {
        if *a == accent {
            if let Some(pos) = from.chars().position(|c| c == base) {
                return to.chars().nth(pos).unwrap_or(base);
            }
        }
    }
    base
}

/// Strip accents to plain ASCII (for citation keys).
pub fn to_ascii_key_part(s: &str) -> String {
    let plain = latex_to_plain(s);
    let mut out = String::new();
    for c in plain.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if let Some(r) = fold_char(c) {
            out.push_str(r);
        }
    }
    out
}

fn fold_char(c: char) -> Option<&'static str> {
    let s = match c {
        'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ā' | 'ă' | 'ą' | 'Á' | 'À' | 'Â' | 'Ä' | 'Ã' | 'Å' | 'Ā' | 'Ă' | 'Ą' => "a",
        'é' | 'è' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' | 'É' | 'È' | 'Ê' | 'Ë' | 'Ē' | 'Ė' | 'Ę' | 'Ě' => "e",
        'í' | 'ì' | 'î' | 'ï' | 'ī' | 'ı' | 'Í' | 'Ì' | 'Î' | 'Ï' | 'Ī' | 'İ' => "i",
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ō' | 'ő' | 'ø' | 'Ó' | 'Ò' | 'Ô' | 'Ö' | 'Õ' | 'Ō' | 'Ő' | 'Ø' => "o",
        'ú' | 'ù' | 'û' | 'ü' | 'ū' | 'ű' | 'ů' | 'Ú' | 'Ù' | 'Û' | 'Ü' | 'Ū' | 'Ű' | 'Ů' => "u",
        'ý' | 'ÿ' | 'Ý' => "y",
        'ç' | 'ć' | 'č' | 'Ç' | 'Ć' | 'Č' => "c",
        'ñ' | 'ń' | 'ň' | 'Ñ' | 'Ń' | 'Ň' => "n",
        'ś' | 'š' | 'ş' | 'Ś' | 'Š' | 'Ş' => "s",
        'ź' | 'ż' | 'ž' | 'Ź' | 'Ż' | 'Ž' => "z",
        'ř' | 'Ř' => "r",
        'ğ' | 'Ğ' => "g",
        'ł' | 'Ł' => "l",
        'ß' => "ss",
        'æ' | 'Æ' => "ae",
        'œ' | 'Œ' => "oe",
        _ => return None,
    };
    Some(s)
}

const STOP_WORDS: &[&str] = &[
    "a", "an", "the", "on", "of", "in", "for", "to", "and", "with", "towards", "toward", "from", "by", "at", "is", "are", "via",
];

/// Suggest a key like `smith2020deep` from author, year and title.
pub fn generate_key(entry: &BibEntry) -> String {
    let authors = if entry.get("author").is_empty() { entry.get("editor") } else { entry.get("author") };
    let first = split_authors(authors).into_iter().next().unwrap_or_default();
    let mut key = to_ascii_key_part(&last_name(&first));
    let year: String = entry.get("year").chars().filter(|c| c.is_ascii_digit()).take(4).collect();
    key.push_str(&year);
    let title = latex_to_plain(entry.get("title"));
    if let Some(word) = title
        .split(|c: char| !c.is_alphanumeric())
        .map(to_ascii_key_part)
        .find(|w| !w.is_empty() && !STOP_WORDS.contains(&w.as_str()))
    {
        key.push_str(&word);
    }
    if key.is_empty() { "ref".into() } else { key }
}

/// Make `base` unique against `exists` by appending a, b, c, … (then numbers).
pub fn unique_key(base: &str, exists: impl Fn(&str) -> bool) -> String {
    if !exists(base) {
        return base.to_string();
    }
    for c in 'a'..='z' {
        let k = format!("{base}{c}");
        if !exists(&k) {
            return k;
        }
    }
    let mut n = 2;
    loop {
        let k = format!("{base}_{n}");
        if !exists(&k) {
            return k;
        }
        n += 1;
    }
}

// ---------------------------------------------------------------------------
// Parser
// ---------------------------------------------------------------------------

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

fn default_strings() -> BTreeMap<String, String> {
    let months = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let full = [
        "January", "February", "March", "April", "May", "June", "July", "August", "September", "October",
        "November", "December",
    ];
    months.iter().zip(full).map(|(m, f)| (m.to_string(), f.to_string())).collect()
}

struct Parser<'a> {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(fields: &[(&str, &str)]) -> BibEntry {
        let mut e = BibEntry::default();
        for (k, v) in fields {
            e.set(k, v);
        }
        e
    }

    #[test]
    fn parses_basic_entries() {
        let src = r#"
            % a comment
            @article{smith2020,
              author = {Smith, John and Doe, Jane},
              title = "A {Deep} Study",
              year = 2020,
              journal = {J. Things},
            }
            @Book{knuth84, title={The {\TeX}book}, author={Donald E. Knuth}, publisher={Addison-Wesley}, year={1984}}
        "#;
        let r = parse_bibtex(src);
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        assert_eq!(r.entries.len(), 2);
        let a = &r.entries[0];
        assert_eq!(a.entry_type, "article");
        assert_eq!(a.key, "smith2020");
        assert_eq!(a.get("title"), "A {Deep} Study");
        assert_eq!(a.get("year"), "2020");
        assert_eq!(r.entries[1].entry_type, "book");
        assert_eq!(r.entries[1].get("title"), r"The {\TeX}book");
    }

    #[test]
    fn handles_strings_concatenation_and_months() {
        let src = r#"
            @string{ieee = "IEEE Transactions"}
            @comment{ this @article{ignored, title={x}} is skipped }
            @preamble{ "\newcommand{\foo}{bar}" }
            @article{k1, journal = ieee # " on Stuff", month = mar, title={T}, year={2001}}
        "#;
        let r = parse_bibtex(src);
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        assert_eq!(r.entries.len(), 1);
        assert_eq!(r.entries[0].get("journal"), "IEEE Transactions on Stuff");
        assert_eq!(r.entries[0].get("month"), "March");
    }

    #[test]
    fn recovers_from_broken_entries() {
        let src = "@article{bad, title = }\n@misc{good, title={Fine}}";
        let r = parse_bibtex(src);
        assert_eq!(r.entries.len(), 1);
        assert_eq!(r.entries[0].key, "good");
        assert_eq!(r.errors.len(), 1);
        assert!(r.errors[0].contains("line 1"));
    }

    #[test]
    fn parenthesis_delimited_entries() {
        let r = parse_bibtex("@misc(paren, title = {Hello (world)})");
        assert_eq!(r.entries.len(), 1);
        assert_eq!(r.entries[0].get("title"), "Hello (world)");
    }

    #[test]
    fn roundtrip_serialization() {
        let e = entry(&[("author", "Smith, John"), ("title", "On {GPU}s"), ("year", "2021"), ("journal", "JMLR"), ("zzz", "custom")]);
        let mut e = e;
        e.key = "smith2021gpus".into();
        let text = e.to_bibtex();
        assert!(text.starts_with("@article{smith2021gpus,\n"));
        // required fields come first, in spec order, custom fields last
        let author_pos = text.find("author").unwrap();
        let journal_pos = text.find("journal").unwrap();
        let zzz_pos = text.find("zzz").unwrap();
        assert!(author_pos < journal_pos && journal_pos < zzz_pos);
        let back = parse_bibtex(&text);
        assert_eq!(back.entries, vec![e]);
    }

    #[test]
    fn unbalanced_braces_are_escaped_on_write() {
        assert!(!braces_balanced("a { b"));
        assert!(braces_balanced("{a}{b}"));
        assert!(!braces_balanced("}{"));
        assert_eq!(normalize_value("}a {b} c{"), "a {b} c");
        let mut e = entry(&[("title", "broken { title")]);
        e.key = "x".into();
        let back = parse_bibtex(&e.to_bibtex());
        assert_eq!(back.entries.len(), 1);
        assert_eq!(back.entries[0].get("title"), "broken title");
    }

    #[test]
    fn set_removes_empty_values_and_lowercases() {
        let mut e = BibEntry::default();
        e.set("Title", "X");
        assert_eq!(e.get("title"), "X");
        e.set("title", "   ");
        assert!(e.fields.is_empty());
    }

    #[test]
    fn missing_required_fields_with_alternatives() {
        let mut e = BibEntry { entry_type: "book".into(), ..Default::default() };
        e.set("title", "T");
        e.set("publisher", "P");
        e.set("year", "2000");
        assert_eq!(e.missing_required(), vec!["author|editor"]);
        e.set("editor", "Someone");
        assert!(e.missing_required().is_empty());
        let misc = BibEntry { entry_type: "misc".into(), ..Default::default() };
        assert!(misc.missing_required().is_empty());
    }

    #[test]
    fn author_splitting_and_last_names() {
        let a = split_authors("Smith, John and {Barnes and Noble} and Jane van Doe");
        assert_eq!(a, vec!["Smith, John", "{Barnes and Noble}", "Jane van Doe"]);
        assert_eq!(last_name("Smith, John"), "Smith");
        assert_eq!(last_name("{Barnes and Noble}"), "{Barnes and Noble}");
        assert_eq!(last_name("Jane Doe"), "Doe");
        assert_eq!(last_name("Plato"), "Plato");
    }

    #[test]
    fn display_helpers() {
        let e = entry(&[("author", "Smith, J. and Doe, A. and Roe, B."), ("title", "The {LSTM} Paper"), ("booktitle", "NeurIPS")]);
        assert_eq!(e.display_authors(), "Smith et al.");
        assert_eq!(e.display_title(), "The LSTM Paper");
        assert_eq!(e.display_venue(), "NeurIPS");
        let two = entry(&[("author", "Ann Smith and Bob Jones")]);
        assert_eq!(two.display_authors(), "Smith & Jones");
        assert_eq!(BibEntry::default().display_title(), "(untitled)");
    }

    #[test]
    fn latex_to_plain_handles_accents() {
        assert_eq!(latex_to_plain(r#"G{\"o}del"#), "Gödel");
        assert_eq!(latex_to_plain(r"Erd\H{o}s"), "Erdős");
        assert_eq!(latex_to_plain(r"Fran\c{c}ois"), "François");
        assert_eq!(latex_to_plain(r"Andr\'e"), "André");
        assert_eq!(latex_to_plain(r"\textit{Deep} learning \& more"), "Deep learning & more");
        assert_eq!(latex_to_plain(r"Stra{\ss}e"), "Straße");
        assert_eq!(latex_to_plain("a~b"), "a b");
    }

    #[test]
    fn key_generation() {
        let e = entry(&[("author", r#"G{\"o}del, Kurt and Other, A."#), ("year", "1931"), ("title", "On Formally Undecidable Propositions")]);
        assert_eq!(generate_key(&e), "godel1931formally");
        let e = entry(&[("author", "Jürgen Schmidhuber"), ("year", "c. 2015"), ("title", "The Deep Learning")]);
        assert_eq!(generate_key(&e), "schmidhuber2015deep");
        assert_eq!(generate_key(&BibEntry::default()), "ref");
    }

    #[test]
    fn unique_keys() {
        let taken = ["k", "ka"];
        assert_eq!(unique_key("new", |k| taken.contains(&k)), "new");
        assert_eq!(unique_key("k", |k| taken.contains(&k)), "kb");
    }

    #[test]
    fn key_validation() {
        assert!(is_valid_key("smith2020:deep-learning_v2"));
        assert!(!is_valid_key(""));
        assert!(!is_valid_key("has space"));
        assert!(!is_valid_key("comma,key"));
        assert!(!is_valid_key("brace{"));
    }

    #[test]
    fn spec_lookup_is_case_insensitive() {
        assert_eq!(entry_spec("InProceedings").unwrap().name, "inproceedings");
        assert!(entry_spec("nonexistent").is_none());
    }
}
