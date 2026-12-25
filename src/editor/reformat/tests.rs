use super::*;

/// Format with two spaces a level, checking that a second time changes nothing.
fn fmt(s: &str) -> String {
    let (out, _) = format_document(s, 0, "  ", &[]);
    assert_eq!(pass(&out, 0, "  ", &[]).0, out, "formatting twice is the same");
    // Only spaces and blank lines may change.
    let words = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
    assert_eq!(words(&out), words(s));
    out
}

/// Already as it should be.
fn stays(s: &str) {
    assert_eq!(fmt(s), s);
}

#[test]
fn environments_indent_and_the_document_does_not() {
    assert_eq!(
        fmt("\\begin{document}\n\\begin{figure}\n\\centering\n      \\begin{tabular}{l}\na & b \\\\\n\\end{tabular}\n   \\end{figure}\nText.\n\\end{document}\n"),
        "\\begin{document}\n\\begin{figure}\n  \\centering\n  \\begin{tabular}{l}\n    a & b \\\\\n  \\end{tabular}\n\\end{figure}\nText.\n\\end{document}\n"
    );
    // Two on a line are one level.
    stays("\\begin{figure}\\begin{center}\n  x\n\\end{center}\\end{figure}\ny\n");
    let (tabs, _) = format_document("\\begin{a}\n  x\n\\end{a}\n", 0, "\t", &[]);
    assert_eq!(tabs, "\\begin{a}\n\tx\n\\end{a}\n");
}

#[test]
fn spaces_and_blank_lines() {
    assert_eq!(fmt("\n\none  \n\n \t\n\ntwo\t\n\n\n"), "one\n\ntwo\n");
    assert_eq!(fmt("no new line at the end"), "no new line at the end\n");
    assert_eq!(fmt("  \n\n"), "");
    // `\ ` keeps its space, `\\` doesn't need one.
    assert_eq!(fmt("a\\  \nb\\\\  \n"), "a\\ \nb\\\\\n");
}

#[test]
fn code_stays_as_it_is() {
    stays("\\begin{figure}\n  \\begin{lstlisting}[language=C]\nif (x) {   \n\n\n        y();\n    \\end{lstlisting}\n  z\n\\end{figure}\n");
    stays("\\begin{verbatim}\n  \\begin{itemize}\n\\end{verbatim}\nafter\n");
    stays("\\begin{filecontents*}{a.bib}\n    @book{x,\n\\end{filecontents*}\nafter\n");
    // On one line, or only named in a definition.
    stays("\\begin{comment} { \\end{comment}\nx\n");
    stays("\\newenvironment{x}{\\begin{verbatim}}{}\ny\n");
    // After the end of the document too.
    stays("\\end{document}\n   notes   \n\n\n  more");
    // The project's own.
    let s = "\\begin{code}\n    x\n\n\n  y\n\\end{code}\n";
    assert_eq!(format_document(s, 0, "  ", &["code".into()]).0, s);
}

#[test]
fn own_code_environments_are_found() {
    let names = verbatim_environments(
        "\\lstnewenvironment{code}[1][]{}{}\n\\DefineVerbatimEnvironment{shell}{Verbatim}{}\n\\newtcblisting[auto counter]{tcb}{}\n\\newminted{python}{}\n\\newminted[rs]{rust}{}\n\\newenvironment{wrap}{\\VerbatimEnvironment\\begin{minted}{c}}{\\end{minted}}\n\n\\newenvironment{rem}{\\begin{quote}}{\\end{quote}}\n",
    );
    assert_eq!(names, ["code", "shell", "tcb", "pythoncode", "rs", "wrap"]);
}

#[test]
fn braces_brackets_and_math() {
    assert_eq!(
        fmt("\\newcommand{\\x}[1]{%\n#1\n}\n\\begin{tikzpicture}[\nscale=2,\n]\n\\draw (0,0);\n\\end{tikzpicture}\n\\[\nx\n\\]\n$$\ny\n$$\nz\n"),
        "\\newcommand{\\x}[1]{%\n  #1\n}\n\\begin{tikzpicture}[\n    scale=2,\n  ]\n  \\draw (0,0);\n\\end{tikzpicture}\n\\[\n  x\n\\]\n$$\n  y\n$$\nz\n"
            .replace("[\n    scale=2,\n  ]", "[\n  scale=2,\n  ]")
    );
    stays("\\newenvironment{x}{\n  \\begin{center}\n}{\n\\end{center}}\ny\n");
    stays("\\newcommand{\\be}{\\begin{equation}}\n\\newcommand{\\ee}{\\end{equation}}\ny\n");
    // Not opened: escaped, in a comment, in \verb, in a URL, an interval.
    for s in ["\\{", "50\\% \\{", "% \\begin{a} {", "\\verb|{|", "\\url{a%7B}", "$x \\in ]0, 1[", "$x = \\left[", "$a$$b$", "\\lstinline!{!"] {
        stays(&format!("{s}\nnext\n"));
    }
}

#[test]
fn wrapped_text_keeps_its_layout() {
    // A paragraph that wraps inside braces isn't a block...
    stays("Some \\emph{long\ntext} here\n");
    // ... but options lined up under a command stay so.
    assert_eq!(fmt("\\hypersetup{colorlinks,\n      linkcolor=blue,\n   urlcolor=red}\nx\n"), "\\hypersetup{colorlinks,\n  linkcolor=blue,\n  urlcolor=red}\nx\n");
    // The same for items, with or without a hanging indent.
    stays("\\begin{itemize}\n  \\item one\n  more\n  \\item two\n\\end{itemize}\n");
    assert_eq!(
        fmt("\\begin{itemize}\n\\item one\n   more\n\\item two\n   \\begin{enumerate}\n\\item in\n\\end{enumerate}\n\\end{itemize}\nx\n"),
        "\\begin{itemize}\n  \\item one\n    more\n  \\item two\n    \\begin{enumerate}\n      \\item in\n    \\end{enumerate}\n\\end{itemize}\nx\n"
    );
}

#[test]
fn mistakes_do_not_spread() {
    stays("\\end{figure}\n}\nx\n");
    assert_eq!(fmt("\\begin{a}\n{\nx\n\\end{a}\ny\n"), "\\begin{a}\n  {\n    x\n\\end{a}\ny\n");
    assert_eq!(fmt("\\[\nx\n\ny\n"), "\\[\n  x\n\ny\n");
}

#[test]
fn the_cursor_stays_on_its_text() {
    let at = |s: &str| {
        let (t, c) = format_document(&s.replace('|', ""), s.find('|').unwrap(), "  ", &[]);
        format!("{}|{}", &t[..c], &t[c..])
    };
    assert_eq!(at("\\begin{a}\nh\u{e9}|llo  \n\\end{a}"), "\\begin{a}\n  h\u{e9}|llo\n\\end{a}\n");
    assert_eq!(at("\\begin{a}\nhello   |\n\\end{a}"), "\\begin{a}\n  hello|\n\\end{a}\n");
    assert_eq!(at("a\n\n\n|\nb"), "a\n|\nb\n");
    assert_eq!(at("a\n\n|"), "a\n|");
    assert_eq!(at("|\n\na"), "|a\n");
    assert_eq!(at("\\begin{verbatim}\n  x|\n\\end{verbatim}"), "\\begin{verbatim}\n  x|\n\\end{verbatim}\n");
    assert_eq!(at("\n\n\\end{document}\n x|y"), "\\end{document}\n x|y");
}

#[test]
fn only_documents_are_formatted() {
    for (file, yes) in [("a.tex", true), ("A.TEX", true), ("fig.tikz", true), ("a.sty", false), ("a.bib", false), ("notes.md", false)] {
        assert_eq!(formats(Path::new(file)), yes, "{file}");
    }
}
