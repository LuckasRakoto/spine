use super::*;
use super::document::*;
use std::collections::HashMap;

#[test]
fn packages_and_definitions() {
    assert_eq!(packages_in_line("\\usepackage[utf8]{inputenc} \\usepackage{amsmath, amssymb}"), vec!["inputenc", "amsmath", "amssymb"]);
    assert_eq!(packages_in_line("\\RequirePackage{xcolor}"), vec!["xcolor"]);
    assert!(packages_in_line("\\usepackage").is_empty());
    assert_eq!(macros_in_line("\\newcommand{\\R}{\\mathbb{R}}"), vec![("\\R".to_string(), 0)]);
    assert_eq!(macros_in_line("\\newcommand*\\vect[1]{\\mathbf{#1}}"), vec![("\\vect".to_string(), 1)]);
    assert_eq!(macros_in_line("\\renewcommand{\\pair}[2][x]{(#1,#2)}"), vec![("\\pair".to_string(), 2)]);
    assert_eq!(macros_in_line("\\DeclareMathOperator*{\\argmax}{arg\\,max}"), vec![("\\argmax".to_string(), 0)]);
    assert_eq!(macros_in_line("\\def\\half#1{#1/2}"), vec![("\\half".to_string(), 1)]);
    assert_eq!(macros_in_line("\\NewDocumentCommand{\\norm}{o m}{…}"), vec![("\\norm".to_string(), 1)]);
    assert_eq!(environments_in_line("\\newenvironment{note}{}{} \\newtheorem{thm}{Theorem}"), vec!["note", "thm"]);
}

#[test]
fn local_style_files_count() {
    let files: HashMap<PathBuf, String> = [
        (PathBuf::from("/p/main.tex"), "\\usepackage{mystyle}\n\\begin{document}\n\\end{document}\n".to_string()),
        (PathBuf::from("/p/mystyle.sty"), "\\RequirePackage{booktabs}\n\\newcommand{\\R}{\\mathbb{R}}\n".to_string()),
    ]
    .into();
    let res = scan_document(Path::new("/p"), Path::new("/p/main.tex"), &|p: &Path| files.get(p).cloned());
    assert_eq!(res.packages, vec!["mystyle", "booktabs"]);
    assert_eq!(res.macros, vec![("\\R".to_string(), 0)]);
    assert_eq!(res.files, vec![PathBuf::from("/p/main.tex")]);
}

#[test]
fn comments_are_stripped() {
    assert_eq!(strip_comment("text % comment"), "text ");
    assert_eq!(strip_comment(r"50\% of it % c"), r"50\% of it ");
    assert_eq!(strip_comment(r"a \\% comment"), r"a \\");
    assert_eq!(strip_comment("no comment"), "no comment");
}

#[test]
fn finds_cite_keys() {
    assert_eq!(cite_keys_in_line(r"see \cite{a, b} and \citep[p.~3]{c}"), vec!["a", "b", "c"]);
    assert_eq!(cite_keys_in_line(r"\parencite[see][12]{d}\textcite*{e}"), vec!["d", "e"]);
    assert_eq!(cite_keys_in_line(r"\cites[a]{x}[b]{y,z}"), vec!["x", "y", "z"]);
    assert_eq!(cite_keys_in_line(r"\Citeauthor{f} \nocite{*}"), vec!["f", "*"]);
    assert!(cite_keys_in_line(r"\citestyle{numeric} \label{x}").is_empty());
    assert!(cite_keys_in_line(r"\\cite").is_empty());
}

#[test]
fn finds_includes() {
    assert_eq!(includes_in_line(r"\input{chapters/intro}\include{appendix.tex}"), vec!["chapters/intro", "appendix.tex"]);
    assert_eq!(includes_in_line(r"\import{sections/}{results}"), vec!["sections/results"]);
    assert!(includes_in_line(r"\inputencoding{utf8}").is_empty());
}

#[test]
fn outline_and_todos() {
    let mut r = ScanResult::default();
    let text = "\\chapter{Intro}\n\\section*[short]{Long \\emph{Title}}\n% TODO: fix this\n\\todo{add figure}\n";
    scan_text(text, Path::new("a.tex"), &mut r);
    assert_eq!(r.outline.len(), 2);
    assert_eq!(r.outline[0], OutlineItem { level: 1, title: "Intro".into(), file: "a.tex".into(), line: 1 });
    assert_eq!(r.outline[1].title, "Long Title");
    assert_eq!(r.outline[1].level, 2);
    let todos: Vec<_> = r.todos.iter().map(|t| (t.text.as_str(), t.line)).collect();
    assert_eq!(todos, vec![("fix this", 3), ("add figure", 4)]);
}

#[test]
fn word_count_ignores_markup_and_math() {
    assert_eq!(count_words("Hello world"), 2);
    assert_eq!(count_words(r"\section{Two words} and \emph{three} here"), 5);
    assert_eq!(count_words(r"Euler $e^{i\pi}+1=0$ is nice"), 3);
    assert_eq!(count_words(r"As shown \cite{smith2020} in \ref{fig:x}."), 3);
    assert_eq!(count_words("one % two three\nfour"), 2);
    assert_eq!(count_words("\\begin{equation}\nx = y + z\n\\end{equation}\nafter"), 1);
    assert_eq!(count_words(r"state-of-the-art isn't 3D"), 3);
    assert_eq!(count_words(r"Before \[ a + b \] after"), 2);
}

#[test]
fn document_scan_follows_includes_in_order() {
    let mut files: HashMap<PathBuf, String> = HashMap::new();
    let root = PathBuf::from("/proj");
    files.insert(
        root.join("main.tex"),
        "\\documentclass{report}\n\\usepackage{x}\n\\begin{document}\n\\chapter{One}\n\\input{ch/two}\n\\chapter{Three}\n\\cite{a}\n\\input{main}\n\\end{document}\n".into(),
    );
    files.insert(root.join("ch/two.tex"), "\\chapter{Two}\nText \\cite{a,b}\n% TODO later\n".into());
    let read = |p: &Path| files.get(p).cloned();
    let r = scan_document(&root, &root.join("main.tex"), &read);
    assert_eq!(r.files, vec![root.join("main.tex"), root.join("ch/two.tex")], "cycles are ignored");
    let titles: Vec<_> = r.outline.iter().map(|o| o.title.as_str()).collect();
    assert_eq!(titles, vec!["One", "Two", "Three"]);
    assert_eq!(r.outline[2].line, 6);
    assert_eq!(r.citations["a"].len(), 2);
    assert_eq!(r.citations["a"][0], CiteUse { file: root.join("ch/two.tex"), line: 2 });
    assert_eq!(r.citations["a"][1], CiteUse { file: root.join("main.tex"), line: 7 });
    assert_eq!(r.citations["b"].len(), 1);
    assert_eq!(r.todos.len(), 1);
    assert!(r.words >= 4, "words: {}", r.words);
}

#[test]
fn labels_are_collected_with_lines() {
    assert_eq!(labels_in_line(r"\section{A}\label{sec:a} \label{ x }"), vec!["sec:a", "x"]);
    let mut r = ScanResult::default();
    scan_text("text\n\\label{eq:1}", Path::new("m.tex"), &mut r);
    assert_eq!(r.labels, vec![("eq:1".to_string(), PathBuf::from("m.tex"), 2)]);
}

#[test]
fn nocite_star_is_flagged() {
    let mut r = ScanResult::default();
    scan_text(r"\nocite{*}", Path::new("m.tex"), &mut r);
    assert!(r.nocite_all);
    assert!(r.citations.is_empty());
}

#[test]
fn include_resolution_adds_tex_extension() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("fig.tikz"), "").unwrap();
    assert_eq!(resolve_include(dir.path(), "ch/intro"), dir.path().join("ch/intro.tex"));
    assert_eq!(resolve_include(dir.path(), "fig.tikz"), dir.path().join("fig.tikz"));
}
