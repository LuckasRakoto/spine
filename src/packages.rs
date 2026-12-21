//! What common LaTeX packages define, for the editor's completion: after
//! `\usepackage{amsmath}`, typing `\fr` offers `\frac{…}{…}`, and
//! `\begin{al` offers `align`. Commands are snippet bodies (`$1`, `${1:x}`,
//! `$0`, see `snippets`), so Tab moves between their arguments.
//!
//! This is a hand-picked list of what people use most, not every macro of
//! every package.

mod base;
mod common;
mod extras;

pub use base::BASE_COMMANDS;

/// A package Spine knows about.
pub struct Package {
    pub name: &'static str,
    pub description: &'static str,
    /// Packages this one loads by itself (mathtools loads amsmath).
    pub loads: &'static [&'static str],
    /// (snippet body, description)
    pub commands: &'static [(&'static str, &'static str)],
    pub environments: &'static [&'static str],
}

/// The command name a body starts with: `\frac{$1}{$2}` → `\frac`,
/// `\section*{$1}` → `\section*`.
pub fn command_name(body: &str) -> &str {
    let b = body.as_bytes();
    let mut j = 1;
    while j < b.len() && b[j].is_ascii_alphabetic() {
        j += 1;
    }
    if b.get(j) == Some(&b'*') {
        j += 1;
    }
    &body[..j]
}

/// Every package Spine knows about.
pub fn packages() -> impl Iterator<Item = &'static Package> {
    common::PACKAGES.iter().chain(extras::PACKAGES)
}


pub fn find(name: &str) -> Option<&'static Package> {
    packages().find(|p| p.name == name)
}

/// The packages in `names` and those they load, in order, each once.
pub fn with_dependencies<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<&'static Package> {
    let mut out: Vec<&'static Package> = Vec::new();
    let mut todo: Vec<&str> = names.into_iter().collect();
    todo.reverse();
    while let Some(n) = todo.pop() {
        let Some(p) = find(n) else { continue };
        if out.iter().any(|q| q.name == p.name) {
            continue;
        }
        out.push(p);
        todo.extend(p.loads.iter().rev());
    }
    out
}

/// A command offered by completion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// `\frac`
    pub name: String,
    /// Snippet body inserted: `\frac{$1}{$2}`.
    pub body: String,
    /// As shown in the list: `\frac{}{}`.
    pub signature: String,
    /// "fraction · amsmath"
    pub detail: String,
}

/// LaTeX's own commands and those of the imported packages (and what they
/// load), sorted by name; the first definition of a name wins.
pub fn commands_for<'a>(imported: impl IntoIterator<Item = &'a str>) -> Vec<Command> {
    let mut out: Vec<Command> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let pkgs = with_dependencies(imported);
    let base = BASE_COMMANDS.iter().map(|(b, d)| (*b, d.to_string()));
    let from_pkgs = pkgs.iter().flat_map(|p| p.commands.iter().map(move |(b, d)| (*b, format!("{d} · {}", p.name))));
    for (body, detail) in base.chain(from_pkgs) {
        // Bodies with different options (`\usepackage[…]`) share a name.
        let shown = signature(body);
        if !seen.insert(shown.clone()) {
            continue;
        }
        out.push(Command { name: command_name(body).to_string(), body: body.to_string(), signature: shown, detail });
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.name.len().cmp(&b.name.len())));
    out
}

/// A body as shown in the list: `\frac{$1}{$2}` → `\frac{}{}`,
/// `\textcolor{${1:red}}{$2}` → `\textcolor{red}{}`.
pub fn signature(body: &str) -> String {
    crate::snippets::expand(body, "").text
}

/// Environments of the imported packages (and what they load):
/// (environment, package).
pub fn environments_for<'a>(imported: impl IntoIterator<Item = &'a str>) -> Vec<(String, String)> {
    with_dependencies(imported).iter().flat_map(|p| p.environments.iter().map(|e| (e.to_string(), p.name.to_string()))).collect()
}

/// Every known package, for `\usepackage{…}`: (name, description).
pub fn all_packages() -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = packages().map(|p| (p.name.to_string(), p.description.to_string())).collect();
    v.sort();
    v
}

#[cfg(test)]
mod tests;
