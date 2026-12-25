//! What "Format document" must not read as LaTeX: code environments (also the
//! project's own) and the arguments of `\verb`, `\url`….

/// Environments whose content is kept as it is (without their `*`).
const VERBATIM: &[&str] = &[
    "verbatim", "Verbatim", "BVerbatim", "LVerbatim", "SaveVerbatim", "VerbatimOut", "alltt", "lstlisting", "minted", "comment",
    "filecontents", "tcblisting", "tcboutputlisting", "luacode", "pycode", "pyblock", "sagesilent", "sageblock", "asy", "gnuplot",
];

/// Commands that define a code environment, named by their first argument.
const DEFINE: &[&str] = &[
    "lstnewenvironment", "DefineVerbatimEnvironment", "CustomVerbatimEnvironment", "RecustomVerbatimEnvironment", "newtcblisting",
    "renewtcblisting", "NewTCBListing", "DeclareTCBListing", "excludecomment",
];

pub(super) fn is_verbatim(env: &str, own: &[String]) -> bool {
    VERBATIM.contains(&env.trim_end_matches('*')) || own.iter().any(|o| o == env)
}

/// The name of the command whose `\` is at `at`; "" for `\%` and the like.
pub(super) fn command_at(s: &str, at: usize) -> &str {
    let rest = &s[at + 1..];
    &rest[..rest.bytes().take_while(|c| c.is_ascii_alphabetic() || *c == b'@').count()]
}

/// The argument `open…close` at `at` (after spaces), and where it ends.
fn argument(s: &str, at: usize, open: u8, close: u8) -> Option<(&str, usize)> {
    let b = s.as_bytes();
    let start = at + b[at..].iter().take_while(|c| c.is_ascii_whitespace()).count();
    if b.get(start) != Some(&open) {
        return None;
    }
    let (mut depth, mut i) = (0usize, start);
    while i < b.len() {
        match b[i] {
            b'\\' => i += 1,
            c if c == close && depth <= 1 => return Some((&s[start + 1..i], i + 1)),
            c if c == open => depth += 1,
            c if c == close => depth -= 1,
            _ => {}
        }
        i += 1;
    }
    None
}

/// The `{…}` at `at`, and where it ends.
pub(super) fn group(s: &str, at: usize) -> Option<(&str, usize)> {
    argument(s, at, b'{', b'}')
}

fn option(s: &str, at: usize) -> Option<(&str, usize)> {
    argument(s, at, b'[', b']')
}

/// Where to read on after the command `name`, which ends at `at`: past the
/// argument when it isn't LaTeX (`\verb|{|`, `\url{a%20b}`, `\left[`).
pub(super) fn skip_argument(line: &str, name: &str, at: usize) -> usize {
    let b = line.as_bytes();
    let code = |at: usize| {
        // Between two of any character.
        let c = line[at..].chars().next()?;
        let from = at + c.len_utf8();
        line[from..].find(c).map(|n| from + n + c.len_utf8())
    };
    let end = match name {
        "verb" => code(at + usize::from(b.get(at) == Some(&b'*'))),
        "lstinline" | "mintinline" => {
            let at = option(line, at).map_or(at, |o| o.1);
            let at = if name == "mintinline" { group(line, at).map_or(at, |g| g.1) } else { at };
            if b.get(at) == Some(&b'{') { group(line, at).map(|g| g.1) } else { code(at) }
        }
        "url" | "href" | "path" | "nolinkurl" => group(line, option(line, at).map_or(at, |o| o.1)).map(|g| g.1),
        "left" | "right" | "middle" => matches!(b.get(at), Some(b'[' | b']')).then_some(at + 1),
        _ if name.to_ascii_lowercase().starts_with("big") => matches!(b.get(at), Some(b'[' | b']')).then_some(at + 1),
        _ => None,
    };
    end.unwrap_or(at)
}

/// The code environments that `text` defines, with listings, fancyvrb, minted
/// or tcolorbox, or as a `\newenvironment` around a known one.
pub(crate) fn verbatim_environments(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (at, _) in text.match_indices('\\') {
        let name = command_at(text, at);
        let after = at + 1 + name.len();
        let opt = option(text, after);
        let Some((arg, end)) = group(text, opt.map_or(after, |o| o.1)) else { continue };
        if DEFINE.contains(&name) {
            out.push(arg.trim().to_string());
        } else if name == "newminted" {
            out.push(opt.map_or(format!("{arg}code"), |o| o.0.trim().to_string()));
        } else if ["newenvironment", "renewenvironment", "NewDocumentEnvironment"].contains(&name) {
            // Its definition: up to a blank line, at most.
            let body = text[end..].split("\n\n").next().unwrap_or_default();
            let mut commands = body.match_indices('\\').map(|(i, _)| (command_at(body, i), i));
            if commands.any(|(c, i)| match c {
                "begin" => group(body, i + 1 + c.len()).is_some_and(|g| is_verbatim(g.0, &out)),
                "VerbatimEnvironment" => true,
                c => is_verbatim(c, &[]),
            }) {
                out.push(arg.trim().to_string());
            }
        }
    }
    out
}
