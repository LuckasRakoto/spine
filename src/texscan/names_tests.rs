//! Finding and renaming labels and citation keys.

use super::*;

fn found(text: &str, kind: NameKind) -> Vec<&str> {
    names(text, false).into_iter().filter(|u| u.kind == kind).map(|u| &text[u.at]).collect()
}

fn renamed(text: &str, kind: NameKind) -> String {
    rename(text, false, kind, "old", "brand-new").map_or_else(|| text.to_string(), |(t, _)| t)
}

#[test]
fn every_kind_of_reference_is_found() {
    let refs = [
        r"\label{old}", r"\ref{old}", r"\ref*{old}", r"\eqref{ old }", r"\pageref{old}", r"\autoref{old}", r"\nameref{old}",
        r"\cref{a,old}", r"\Cref{old, b}", r"\crefrange{a}{old}", r"\vref{old}", r"\figref{old}", r"\hyperref[old]{see {this} here}",
        r"\begin{lstlisting}[language=C, label=old]", r"\begin{frame}[label={old}]", r"\label[appendix]{old}", "% \\ref{old}",
    ];
    for r in refs {
        assert!(found(r, NameKind::Label).contains(&"old"), "{r}");
        assert!(found(r, NameKind::Cite).is_empty(), "{r}");
        assert_eq!(renamed(r, NameKind::Label), r.replace("old", "brand-new"));
        assert_eq!(renamed(r, NameKind::Cite), r, "a key of the same name is something else");
    }
    let cites = [
        r"\cite{old}", r"\citep[see][p.~3]{a, old ,b}", r"\Textcite*{old}", r"\nocite{old}", r"\cites[1]{a}[2]{old}", r"\cites(x)(y)[1]{old}",
        r"\bibitem[Old(1999)]{old}", r"\citetext{see \citealp{old}}", "\\cite{a, % the first {\n  old}", r"50\% \cite{old}",
    ];
    for c in cites {
        assert!(found(c, NameKind::Cite).contains(&"old"), "{c}");
        assert_eq!(renamed(c, NameKind::Cite), c.replace("old}", "brand-new}").replace("old ,", "brand-new ,"));
        assert!(found(c, NameKind::Label).is_empty(), "{c}");
    }
}

#[test]
fn only_whole_names_and_only_names_change() {
    let same = [
        r"old \emph{old} \ref{older} \ref{fig:old} \ref{Old} \section{old} \href{old}{old} \input{old}",
        r"\newcommand{\figref}[1]{Figure~\ref{#1}} \nocite{*} \begin{enumerate}[label=(\roman*)]",
        r"\ref{old", r"\ref", r"\hyperref[old", "\\cite[",
    ];
    for s in same {
        assert_eq!(rename(s, false, NameKind::Label, "old", "new"), None, "{s}");
        assert_eq!(rename(s, false, NameKind::Cite, "old", "new"), None, "{s}");
    }
    let text = "é \\ref{old}\r\n% \\ref{old} {\r\n\\eqref{old} \\ref{b}";
    assert_eq!(rename(text, false, NameKind::Label, "old", "n"), Some(("é \\ref{n}\r\n% \\ref{n} {\r\n\\eqref{n} \\ref{b}".into(), 3)));
}

#[test]
fn the_name_under_the_cursor() {
    let text = r"See \citep[p. 2]{one, two} and \label{fig:x}.";
    let at = |s: &str| name_at(text, false, text.find(s).unwrap() + 1).map(|u| (u.kind, &text[u.at], u.defines));
    assert_eq!(at("one"), Some((NameKind::Cite, "one", false)));
    assert_eq!(at("two"), Some((NameKind::Cite, "two", false)));
    assert_eq!(at("fig:x"), Some((NameKind::Label, "fig:x", true)));
    assert_eq!(at("See"), None);
    assert_eq!(at("p. 2"), None);
    let end = text.find("}.").unwrap();
    assert!(name_at(text, false, end).is_some(), "right after the name");
}

#[test]
fn bib_entries_and_what_points_to_them() {
    let bib = "@book{old,\n  title = {old},\n  note = {mail@book{x}},\n}\n@Inbook( part ,\n  CrossRef = {old},\n related = \"a,old\"\n)\n@string{old = {x}}\n";
    let (text, n) = rename(bib, true, NameKind::Cite, "old", "new").unwrap();
    assert_eq!(n, 3);
    assert_eq!(text, "@book{new,\n  title = {old},\n  note = {mail@book{x}},\n}\n@Inbook( part ,\n  CrossRef = {new},\n related = \"a,new\"\n)\n@string{old = {x}}\n");
    let defined: Vec<&str> = names(bib, true).into_iter().filter(|u| u.defines).map(|u| &bib[u.at]).collect();
    assert_eq!(defined, ["old", "part"]);

    let mut e = crate::bibtex::BibEntry::default();
    e.set("xdata", "a, old");
    assert!(rename_links(&mut e, "old", "new"));
    assert_eq!(e.get("xdata"), "a,new");
    assert!(!rename_links(&mut e, "old", "new"));
}
