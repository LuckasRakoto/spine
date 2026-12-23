//! Text in BibTeX fields: authors' names, LaTeX turned into plain text, and
//! citation keys made from them.

use super::*;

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

pub(super) fn split_top_level_comma(s: &str) -> Option<(&str, &str)> {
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

pub(crate) fn is_letter_accent(c: char) -> bool {
    matches!(c, 'c' | 'v' | 'u' | 'H' | 'k' | 'r' | 'd' | 'b')
}

pub(crate) fn named_symbol(name: &str) -> Option<&'static str> {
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

pub(crate) fn apply_accent(accent: char, base: char) -> char {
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
        if *a == accent
            && let Some(pos) = from.chars().position(|c| c == base) {
                return to.chars().nth(pos).unwrap_or(base);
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

pub(super) fn fold_char(c: char) -> Option<&'static str> {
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

pub(super) const STOP_WORDS: &[&str] = &[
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
