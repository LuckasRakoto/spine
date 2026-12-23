//! Matching a query against a page's text: the find bar's rules, which
//! searching inside the library's papers shares, so both find the same.

use std::ops::Range;

/// A character as it is compared.
pub(crate) fn fold(c: char, case_sensitive: bool) -> char {
    if case_sensitive { c } else { c.to_lowercase().next().unwrap_or(c) }
}

/// The query as it is matched: trimmed, runs of white space as one space.
pub(crate) fn normalize(query: &str, case_sensitive: bool) -> Vec<char> {
    let words: Vec<&str> = query.split_whitespace().collect();
    words.join(" ").chars().map(|c| fold(c, case_sensitive)).collect()
}

/// The first match of a [`normalize`]d query in `hay` at or after `from`.
/// `hay` is folded, with one space between words and `\n` between lines.
pub(crate) fn next_match(hay: &[char], query: &[char], from: usize) -> Option<Range<usize>> {
    let first = *query.first()?;
    (from..hay.len()).filter(|&i| hay[i] == first).find_map(|i| Some(i..match_end(hay, query, i)?))
}

/// Where the match starting at `start` ends, if there is one. A line break
/// is a space; after a hyphen it is nothing, and the hyphen may be left out:
/// "atten-/tion" is "attention" and "self-/attention" is "self-attention".
fn match_end(hay: &[char], query: &[char], start: usize) -> Option<usize> {
    let mut at = start;
    for (j, &q) in query.iter().enumerate() {
        if j > 0 && hay.get(at) == Some(&'\n') && q != ' ' && is_hyphen(hay[at - 1]) {
            at += 1;
        }
        if j > 0 && hay.get(at).is_some_and(|c| is_hyphen(*c) && *c != q) && hay.get(at + 1) == Some(&'\n') {
            at += 2;
        }
        let c = *hay.get(at)?;
        if c != q && !(c == '\n' && q == ' ') {
            return None;
        }
        at += 1;
    }
    Some(at)
}

fn is_hyphen(c: char) -> bool {
    matches!(c, '-' | '\u{AD}' | '\u{2010}')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(hay: &str, query: &str) -> Option<String> {
        let hay: Vec<char> = hay.chars().map(|c| fold(c, false)).collect();
        next_match(&hay, &normalize(query, false), 0).map(|m| hay[m].iter().collect())
    }

    #[test]
    fn line_breaks_are_spaces_or_hyphenation() {
        assert_eq!(found("Deep\nlearning", "deep  LEARNING").as_deref(), Some("deep\nlearning"));
        assert_eq!(found("the atten-\ntion layer", "attention").as_deref(), Some("atten-\ntion"));
        assert_eq!(found("self-\nattention", "self-attention").as_deref(), Some("self-\nattention"));
        assert_eq!(found("self-\nattention", "self attention"), None);
        assert_eq!(found("a self- made", "selfmade"), None, "not at the end of a line");
        assert_eq!(found("self-\nmade", "self-").as_deref(), Some("self-"));
    }

    #[test]
    fn starts_where_asked_and_ends_with_the_text() {
        let hay: Vec<char> = "abab".chars().collect();
        assert_eq!(next_match(&hay, &['a', 'b'], 1), Some(2..4));
        assert_eq!(next_match(&hay, &['a', 'b'], 3), None);
        assert_eq!(next_match(&hay, &['b', 'a', 'b', 'a'], 0), None, "cut short");
        assert_eq!(next_match(&hay, &[], 0), None);
    }
}
