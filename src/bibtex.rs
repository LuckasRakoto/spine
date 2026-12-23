//! BibTeX data model: entry types and their fields, a tolerant parser for
//! importing existing `.bib` files, a serializer, and citation-key generation.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

mod escape;
mod parse;
mod text;

pub(crate) use escape::plain_to_latex;
pub(crate) use parse::parse_bibtex;
pub(crate) use text::{apply_accent, generate_key, is_letter_accent, last_name, latex_to_plain, named_symbol, split_authors, to_ascii_key_part, unique_key};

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
            if let Some((k, v)) = self.fields.get_key_value(*name)
                && !out.iter().any(|(n, _)| n == k) {
                    out.push((k.as_str(), v.as_str()));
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

#[cfg(test)]
mod tests;
