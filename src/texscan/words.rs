//! Counting the words of prose, leaving out commands, math and environments
//! that aren't text.

use super::*;

/// Commands whose arguments are not prose and must not be counted.
pub(super) const NON_PROSE: &[&str] = &[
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
