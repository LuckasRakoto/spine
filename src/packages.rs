//! What common LaTeX packages define, for the editor's completion: after
//! `\usepackage{amsmath}`, typing `\fr` offers `\frac{…}{…}`, and
//! `\begin{al` offers `align`. Commands are snippet bodies (`$1`, `${1:x}`,
//! `$0`, see `snippets`), so Tab moves between their arguments.
//!
//! This is a hand-picked list of what people use most, not every macro of
//! every package.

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

/// Commands of LaTeX itself (and of the standard classes), always offered.
pub const BASE_COMMANDS: &[(&str, &str)] = &[
    ("\\documentclass[$1]{${2:article}}", "document class"),
    ("\\usepackage{$1}", "load a package"),
    ("\\usepackage[$1]{$2}", "load a package with options"),
    ("\\begin{$1}", "start an environment"),
    ("\\end{$1}", "end an environment"),
    ("\\part{$1}", "part"),
    ("\\chapter{$1}", "chapter"),
    ("\\chapter*{$1}", "unnumbered chapter"),
    ("\\section{$1}", "section"),
    ("\\section*{$1}", "unnumbered section"),
    ("\\subsection{$1}", "subsection"),
    ("\\subsection*{$1}", "unnumbered subsection"),
    ("\\subsubsection{$1}", "subsubsection"),
    ("\\paragraph{$1}", "paragraph heading"),
    ("\\label{$1}", "label"),
    ("\\ref{$1}", "reference"),
    ("\\pageref{$1}", "page of a label"),
    ("\\eqref{$1}", "equation reference"),
    ("\\cite{$1}", "citation"),
    ("\\nocite{$1}", "add to the bibliography without citing"),
    ("\\footnote{$1}", "footnote"),
    ("\\textbf{$1}", "bold"),
    ("\\textit{$1}", "italic"),
    ("\\texttt{$1}", "typewriter"),
    ("\\textsc{$1}", "small caps"),
    ("\\textrm{$1}", "roman"),
    ("\\textsf{$1}", "sans serif"),
    ("\\emph{$1}", "emphasis"),
    ("\\underline{$1}", "underline"),
    ("\\item ", "list item"),
    ("\\caption{$1}", "caption"),
    ("\\centering", "centre the content"),
    ("\\title{$1}", "title"),
    ("\\author{$1}", "author"),
    ("\\date{$1}", "date"),
    ("\\maketitle", "print the title"),
    ("\\tableofcontents", "table of contents"),
    ("\\listoffigures", "list of figures"),
    ("\\listoftables", "list of tables"),
    ("\\appendix", "start the appendices"),
    ("\\bibliography{$1}", "bibliography file"),
    ("\\bibliographystyle{${1:plain}}", "bibliography style"),
    ("\\input{$1}", "insert a file"),
    ("\\include{$1}", "insert a file on a new page"),
    ("\\newcommand{\\$1}{$2}", "define a command"),
    ("\\renewcommand{\\$1}{$2}", "redefine a command"),
    ("\\newenvironment{$1}{$2}{$3}", "define an environment"),
    ("\\newpage", "new page"),
    ("\\clearpage", "new page, after the floats"),
    ("\\noindent", "no paragraph indent"),
    ("\\vspace{$1}", "vertical space"),
    ("\\hspace{$1}", "horizontal space"),
    ("\\hfill", "fill horizontal space"),
    ("\\vfill", "fill vertical space"),
    ("\\linewidth", "width of a line"),
    ("\\textwidth", "width of the text"),
    ("\\frac{$1}{$2}", "fraction"),
    ("\\sqrt{$1}", "square root"),
    ("\\sum_{$1}^{$2}", "sum"),
    ("\\prod_{$1}^{$2}", "product"),
    ("\\int_{$1}^{$2}", "integral"),
    ("\\lim_{$1}", "limit"),
    ("\\infty", "infinity"),
    ("\\alpha", "α"),
    ("\\beta", "β"),
    ("\\gamma", "γ"),
    ("\\delta", "δ"),
    ("\\epsilon", "epsilon"),
    ("\\varepsilon", "ε"),
    ("\\theta", "θ"),
    ("\\lambda", "λ"),
    ("\\mu", "μ"),
    ("\\sigma", "σ"),
    ("\\omega", "ω"),
    ("\\Delta", "Δ"),
    ("\\Sigma", "Σ"),
    ("\\Omega", "Ω"),
    ("\\cdot", "centred dot"),
    ("\\times", "times"),
    ("\\leq", "≤"),
    ("\\geq", "≥"),
    ("\\neq", "≠"),
    ("\\approx", "≈"),
    ("\\in", "element of"),
    ("\\subseteq", "subset or equal"),
    ("\\rightarrow", "right arrow"),
    ("\\Rightarrow", "implies"),
    ("\\left( $1 \\right)", "growing parentheses"),
    ("\\mathrm{$1}", "upright in math"),
    ("\\mathbf{$1}", "bold in math"),
    ("\\mathcal{$1}", "calligraphic"),
    ("\\hat{$1}", "hat accent"),
    ("\\bar{$1}", "bar accent"),
    ("\\overline{$1}", "line over"),
    ("\\ldots", "…"),
    ("\\dots", "…"),
];

pub const PACKAGES: &[Package] = &[
    Package {
        name: "amsmath",
        description: "AMS mathematics",
        loads: &[],
        commands: &[
            ("\\text{$1}", "text in math"),
            ("\\eqref{$1}", "equation reference"),
            ("\\tag{$1}", "equation tag"),
            ("\\notag", "no number for this line"),
            ("\\dfrac{$1}{$2}", "display fraction"),
            ("\\tfrac{$1}{$2}", "text fraction"),
            ("\\binom{$1}{$2}", "binomial"),
            ("\\operatorname{$1}", "operator name"),
            ("\\DeclareMathOperator{\\$1}{$2}", "define an operator"),
            ("\\intertext{$1}", "text between aligned lines"),
            ("\\boxed{$1}", "boxed formula"),
            ("\\overset{$1}{$2}", "symbol over"),
            ("\\underset{$1}{$2}", "symbol under"),
            ("\\numberwithin{${1:equation}}{${2:section}}", "number within sections"),
            ("\\iint", "double integral"),
            ("\\iiint", "triple integral"),
        ],
        environments: &[
            "align", "align*", "equation*", "gather", "gather*", "multline", "multline*", "split", "aligned", "cases",
            "matrix", "pmatrix", "bmatrix", "vmatrix", "Vmatrix", "subequations", "flalign", "alignat",
        ],
    },
    Package {
        name: "amssymb",
        description: "AMS symbols",
        loads: &["amsfonts"],
        commands: &[
            ("\\varnothing", "empty set"),
            ("\\leqslant", "≤, slanted"),
            ("\\geqslant", "≥, slanted"),
            ("\\therefore", "therefore"),
            ("\\because", "because"),
            ("\\square", "empty square"),
            ("\\blacksquare", "filled square"),
            ("\\checkmark", "check mark"),
            ("\\nexists", "there is no"),
            ("\\complement", "complement"),
            ("\\lesssim", "less than or about"),
            ("\\gtrsim", "greater than or about"),
            ("\\triangleq", "equal by definition"),
            ("\\mathfrak{$1}", "fraktur"),
        ],
        environments: &[],
    },
    Package {
        name: "amsfonts",
        description: "AMS fonts",
        loads: &[],
        commands: &[("\\mathbb{$1}", "blackboard bold (R, N)"), ("\\mathfrak{$1}", "fraktur")],
        environments: &[],
    },
    Package {
        name: "amsthm",
        description: "theorems and proofs",
        loads: &[],
        commands: &[
            ("\\newtheorem{${1:theorem}}{${2:Theorem}}", "define a theorem"),
            ("\\newtheorem{${1:lemma}}[${2:theorem}]{${3:Lemma}}", "theorem sharing a counter"),
            ("\\theoremstyle{${1:definition}}", "theorem style"),
            ("\\qedhere", "QED here"),
            ("\\qedsymbol", "QED symbol"),
        ],
        environments: &["proof", "theorem", "lemma", "corollary", "definition", "proposition", "remark", "example"],
    },
    Package {
        name: "mathtools",
        description: "amsmath, improved",
        loads: &["amsmath"],
        commands: &[
            ("\\coloneqq", "defined as (:=)"),
            ("\\DeclarePairedDelimiter{\\$1}{$2}{$3}", "define delimiters"),
            ("\\mathclap{$1}", "zero-width math"),
            ("\\shortintertext{$1}", "short text between lines"),
            ("\\prescript{$1}{$2}{$3}", "prescripts"),
        ],
        environments: &["dcases", "rcases", "pmatrix*", "bmatrix*", "multlined"],
    },
    Package {
        name: "bm",
        description: "bold math",
        loads: &[],
        commands: &[("\\bm{$1}", "bold symbol")],
        environments: &[],
    },
    Package {
        name: "physics",
        description: "physics notation",
        loads: &[],
        commands: &[
            ("\\abs{$1}", "absolute value"),
            ("\\norm{$1}", "norm"),
            ("\\dv{$1}{$2}", "derivative"),
            ("\\pdv{$1}{$2}", "partial derivative"),
            ("\\bra{$1}", "bra"),
            ("\\ket{$1}", "ket"),
            ("\\braket{$1}{$2}", "braket"),
            ("\\expval{$1}", "expectation value"),
            ("\\vb{$1}", "bold vector"),
            ("\\grad", "gradient"),
            ("\\curl", "curl"),
            ("\\div", "divergence"),
            ("\\tr", "trace"),
            ("\\qty($1)", "auto-sized brackets"),
        ],
        environments: &[],
    },
    Package {
        name: "graphicx",
        description: "pictures",
        loads: &["graphics"],
        commands: &[
            ("\\includegraphics[width=${1:\\linewidth}]{$2}", "insert a picture"),
            ("\\graphicspath{{${1:figures/}}}", "where pictures are"),
            ("\\rotatebox{${1:90}}{$2}", "rotate"),
            ("\\scalebox{${1:0.8}}{$2}", "scale"),
            ("\\resizebox{${1:\\linewidth}}{!}{$2}", "resize"),
        ],
        environments: &[],
    },
    Package {
        name: "hyperref",
        description: "links and PDF bookmarks",
        loads: &["url"],
        commands: &[
            ("\\href{$1}{$2}", "link with text"),
            ("\\url{$1}", "web address"),
            ("\\hyperref[$1]{$2}", "link to a label"),
            ("\\autoref{$1}", "reference with its name"),
            ("\\nameref{$1}", "reference by title"),
            ("\\hypersetup{$1}", "link and PDF settings"),
            ("\\phantomsection", "anchor for a link"),
        ],
        environments: &[],
    },
    Package {
        name: "url",
        description: "web addresses",
        loads: &[],
        commands: &[("\\url{$1}", "web address")],
        environments: &[],
    },
    Package {
        name: "cleveref",
        description: "smart references",
        loads: &[],
        commands: &[
            ("\\cref{$1}", "reference with its name"),
            ("\\Cref{$1}", "reference, capitalised"),
            ("\\crefrange{$1}{$2}", "range of references"),
            ("\\cpageref{$1}", "page reference"),
            ("\\crefname{$1}{$2}{$3}", "name of a reference type"),
        ],
        environments: &[],
    },
    Package {
        name: "xcolor",
        description: "colours",
        loads: &[],
        commands: &[
            ("\\textcolor{${1:red}}{$2}", "coloured text"),
            ("\\color{${1:red}}", "switch colour"),
            ("\\colorbox{${1:yellow}}{$2}", "coloured box"),
            ("\\definecolor{$1}{${2:HTML}}{$3}", "define a colour"),
            ("\\pagecolor{$1}", "page colour"),
        ],
        environments: &[],
    },
    Package {
        name: "color",
        description: "colours",
        loads: &[],
        commands: &[("\\textcolor{${1:red}}{$2}", "coloured text"), ("\\color{${1:red}}", "switch colour")],
        environments: &[],
    },
    Package {
        name: "booktabs",
        description: "good-looking tables",
        loads: &[],
        commands: &[
            ("\\toprule", "top rule"),
            ("\\midrule", "middle rule"),
            ("\\bottomrule", "bottom rule"),
            ("\\cmidrule(${1:lr}){${2:1-2}}", "partial rule"),
            ("\\addlinespace", "extra space between rows"),
        ],
        environments: &[],
    },
    Package {
        name: "multirow",
        description: "cells over several rows",
        loads: &[],
        commands: &[("\\multirow{${1:2}}{${2:*}}{$3}", "cell over rows")],
        environments: &[],
    },
    Package {
        name: "tabularx",
        description: "tables of a given width",
        loads: &["array"],
        commands: &[],
        environments: &["tabularx"],
    },
    Package {
        name: "longtable",
        description: "tables over several pages",
        loads: &[],
        commands: &[("\\endhead", "end of the repeated header"), ("\\endfoot", "end of the footer")],
        environments: &["longtable"],
    },
    Package {
        name: "array",
        description: "table columns",
        loads: &[],
        commands: &[("\\newcolumntype{$1}{$2}", "define a column type")],
        environments: &[],
    },
    Package {
        name: "caption",
        description: "caption layout",
        loads: &[],
        commands: &[("\\captionsetup{$1}", "caption settings"), ("\\captionof{${1:figure}}{$2}", "caption outside a float")],
        environments: &[],
    },
    Package {
        name: "subcaption",
        description: "sub-figures",
        loads: &["caption"],
        commands: &[("\\subcaption{$1}", "sub-caption"), ("\\subcaptionbox{$1}{$2}", "box with a sub-caption")],
        environments: &["subfigure", "subtable"],
    },
    Package {
        name: "float",
        description: "float placement",
        loads: &[],
        commands: &[("\\floatstyle{$1}", "float style"), ("\\restylefloat{$1}", "restyle a float")],
        environments: &[],
    },
    Package {
        name: "wrapfig",
        description: "text around figures",
        loads: &[],
        commands: &[],
        environments: &["wrapfigure", "wraptable"],
    },
    Package {
        name: "geometry",
        description: "page margins",
        loads: &[],
        commands: &[("\\geometry{${1:margin=2.5cm}}", "page layout"), ("\\newgeometry{$1}", "change the layout"), ("\\restoregeometry", "back to the layout")],
        environments: &[],
    },
    Package {
        name: "fancyhdr",
        description: "headers and footers",
        loads: &[],
        commands: &[
            ("\\pagestyle{${1:fancy}}", "page style"),
            ("\\fancyhf{}", "clear headers and footers"),
            ("\\fancyhead[$1]{$2}", "header"),
            ("\\fancyfoot[$1]{$2}", "footer"),
            ("\\lhead{$1}", "left header"),
            ("\\rhead{$1}", "right header"),
            ("\\cfoot{$1}", "centre footer"),
        ],
        environments: &[],
    },
    Package {
        name: "setspace",
        description: "line spacing",
        loads: &[],
        commands: &[("\\onehalfspacing", "1.5 line spacing"), ("\\doublespacing", "double spacing"), ("\\singlespacing", "single spacing"), ("\\setstretch{$1}", "line spacing")],
        environments: &["singlespace", "doublespace", "spacing"],
    },
    Package {
        name: "enumitem",
        description: "list layout",
        loads: &[],
        commands: &[("\\setlist{$1}", "list settings"), ("\\newlist{$1}{${2:itemize}}{${3:3}}", "define a list")],
        environments: &[],
    },
    Package {
        name: "csquotes",
        description: "quotation marks",
        loads: &[],
        commands: &[("\\enquote{$1}", "quote"), ("\\textquote{$1}", "quotation"), ("\\blockquote{$1}", "block quotation")],
        environments: &["displayquote"],
    },
    Package {
        name: "biblatex",
        description: "bibliography",
        loads: &[],
        commands: &[
            ("\\addbibresource{${1:references.bib}}", "bibliography file"),
            ("\\printbibliography", "print the bibliography"),
            ("\\parencite{$1}", "citation in parentheses"),
            ("\\textcite{$1}", "citation in the text"),
            ("\\autocite{$1}", "citation, styled"),
            ("\\footcite{$1}", "citation in a footnote"),
            ("\\citeauthor{$1}", "author"),
            ("\\citeyear{$1}", "year"),
            ("\\fullcite{$1}", "full reference"),
        ],
        environments: &["refsection"],
    },
    Package {
        name: "natbib",
        description: "author-year citations",
        loads: &[],
        commands: &[
            ("\\citet{$1}", "citation in the text"),
            ("\\citep{$1}", "citation in parentheses"),
            ("\\citeauthor{$1}", "author"),
            ("\\citeyear{$1}", "year"),
            ("\\citealt{$1}", "citation without parentheses"),
        ],
        environments: &[],
    },
    Package {
        name: "siunitx",
        description: "numbers and units",
        loads: &[],
        commands: &[
            ("\\SI{$1}{$2}", "number with a unit (old)"),
            ("\\qty{$1}{$2}", "quantity"),
            ("\\num{$1}", "number"),
            ("\\unit{$1}", "unit"),
            ("\\si{$1}", "unit (old)"),
            ("\\qtyrange{$1}{$2}{$3}", "range of quantities"),
            ("\\sisetup{$1}", "settings"),
            ("\\ang{$1}", "angle"),
        ],
        environments: &[],
    },
    Package {
        name: "tikz",
        description: "drawings",
        loads: &["pgf"],
        commands: &[
            ("\\usetikzlibrary{$1}", "load TikZ libraries"),
            ("\\draw $1;", "draw a path"),
            ("\\node[$1] (${2:name}) at (${3:0,0}) {$4};", "node"),
            ("\\fill $1;", "fill a path"),
            ("\\path $1;", "path"),
            ("\\coordinate (${1:name}) at (${2:0,0});", "coordinate"),
            ("\\foreach \\${1:x} in {$2} {$3}", "loop"),
            ("\\tikzset{$1}", "TikZ styles"),
            ("\\tikz $1;", "inline drawing"),
        ],
        environments: &["tikzpicture", "scope"],
    },
    Package {
        name: "pgfplots",
        description: "plots",
        loads: &["tikz"],
        commands: &[
            ("\\pgfplotsset{${1:compat=1.18}}", "settings"),
            ("\\addplot[$1] ${2:coordinates} {$3};", "plot"),
            ("\\addplot table[$1] {$2};", "plot from a file"),
            ("\\addlegendentry{$1}", "legend entry"),
        ],
        environments: &["axis", "semilogxaxis", "semilogyaxis", "loglogaxis", "groupplot"],
    },
    Package {
        name: "listings",
        description: "source code",
        loads: &[],
        commands: &[("\\lstinputlisting[language=$1]{$2}", "code from a file"), ("\\lstinline|$1|", "inline code"), ("\\lstset{$1}", "settings"), ("\\lstlistoflistings", "list of listings")],
        environments: &["lstlisting"],
    },
    Package {
        name: "minted",
        description: "highlighted source code",
        loads: &[],
        commands: &[("\\inputminted{$1}{$2}", "code from a file"), ("\\mintinline{$1}{$2}", "inline code"), ("\\setminted{$1}", "settings")],
        environments: &["minted", "listing"],
    },
    Package {
        name: "algorithm",
        description: "algorithm floats",
        loads: &["float"],
        commands: &[("\\listofalgorithms", "list of algorithms")],
        environments: &["algorithm"],
    },
    Package {
        name: "algpseudocode",
        description: "pseudocode",
        loads: &["algorithmicx"],
        commands: &[
            ("\\State $1", "statement"),
            ("\\If{$1}", "if"),
            ("\\ElsIf{$1}", "else if"),
            ("\\Else", "else"),
            ("\\EndIf", "end if"),
            ("\\For{$1}", "for"),
            ("\\EndFor", "end for"),
            ("\\While{$1}", "while"),
            ("\\EndWhile", "end while"),
            ("\\Function{$1}{$2}", "function"),
            ("\\EndFunction", "end function"),
            ("\\Procedure{$1}{$2}", "procedure"),
            ("\\EndProcedure", "end procedure"),
            ("\\Return $1", "return"),
            ("\\Require $1", "input"),
            ("\\Ensure $1", "output"),
            ("\\Comment{$1}", "comment"),
            ("\\Call{$1}{$2}", "call"),
        ],
        environments: &["algorithmic"],
    },
    Package {
        name: "algorithm2e",
        description: "algorithms",
        loads: &[],
        commands: &[
            ("\\KwIn{$1}", "input"),
            ("\\KwOut{$1}", "output"),
            ("\\KwData{$1}", "data"),
            ("\\KwResult{$1}", "result"),
            ("\\KwRet{$1}", "return"),
            ("\\If{$1}{$2}", "if"),
            ("\\eIf{$1}{$2}{$3}", "if/else"),
            ("\\For{$1}{$2}", "for"),
            ("\\While{$1}{$2}", "while"),
            ("\\ForEach{$1}{$2}", "for each"),
            ("\\SetKwFunction{$1}{$2}", "define a function name"),
            ("\\tcp{$1}", "comment"),
        ],
        environments: &["algorithm", "algorithm*", "procedure", "function"],
    },
    Package {
        name: "todonotes",
        description: "notes in the margin",
        loads: &["xcolor", "tikz"],
        commands: &[("\\todo{$1}", "note in the margin"), ("\\todo[inline]{$1}", "note in the text"), ("\\missingfigure{$1}", "placeholder figure"), ("\\listoftodos", "list of notes")],
        environments: &[],
    },
    Package {
        name: "glossaries",
        description: "glossaries and acronyms",
        loads: &[],
        commands: &[
            ("\\makeglossaries", "make the glossaries"),
            ("\\newglossaryentry{$1}{name={$2}, description={$3}}", "glossary entry"),
            ("\\newacronym{$1}{$2}{$3}", "acronym"),
            ("\\gls{$1}", "use an entry"),
            ("\\Gls{$1}", "use an entry, capitalised"),
            ("\\glspl{$1}", "plural"),
            ("\\acrshort{$1}", "short form"),
            ("\\acrlong{$1}", "long form"),
            ("\\acrfull{$1}", "full form"),
            ("\\printglossaries", "print the glossaries"),
            ("\\printglossary", "print the glossary"),
        ],
        environments: &[],
    },
    Package {
        name: "acronym",
        description: "acronyms",
        loads: &[],
        commands: &[("\\ac{$1}", "acronym"), ("\\acs{$1}", "short form"), ("\\acl{$1}", "long form"), ("\\acf{$1}", "full form"), ("\\acro{$1}{$2}", "define an acronym")],
        environments: &["acronym"],
    },
    Package {
        name: "babel",
        description: "languages",
        loads: &[],
        commands: &[("\\selectlanguage{$1}", "switch language"), ("\\foreignlanguage{$1}{$2}", "text in a language")],
        environments: &["otherlanguage"],
    },
    Package {
        name: "microtype",
        description: "finer typesetting",
        loads: &[],
        commands: &[("\\microtypesetup{$1}", "settings")],
        environments: &[],
    },
    Package {
        name: "soul",
        description: "highlight and strike out",
        loads: &[],
        commands: &[("\\hl{$1}", "highlight"), ("\\st{$1}", "strike out"), ("\\ul{$1}", "underline")],
        environments: &[],
    },
    Package {
        name: "ulem",
        description: "underline and strike out",
        loads: &[],
        commands: &[("\\uline{$1}", "underline"), ("\\sout{$1}", "strike out"), ("\\uwave{$1}", "wavy underline")],
        environments: &[],
    },
    Package {
        name: "multicol",
        description: "columns",
        loads: &[],
        commands: &[("\\columnbreak", "next column")],
        environments: &["multicols", "multicols*"],
    },
    Package {
        name: "titlesec",
        description: "heading layout",
        loads: &[],
        commands: &[("\\titleformat{$1}{$2}{$3}{$4}{$5}", "heading format"), ("\\titlespacing*{$1}{$2}{$3}{$4}", "heading spacing")],
        environments: &[],
    },
    Package {
        name: "pdfpages",
        description: "insert PDF pages",
        loads: &[],
        commands: &[("\\includepdf[pages=${1:-}]{$2}", "insert PDF pages")],
        environments: &[],
    },
    Package {
        name: "lipsum",
        description: "dummy text",
        loads: &[],
        commands: &[("\\lipsum[${1:1}]", "dummy paragraphs")],
        environments: &[],
    },
    Package {
        name: "xspace",
        description: "space after macros",
        loads: &[],
        commands: &[("\\xspace", "space if needed")],
        environments: &[],
    },
    Package {
        name: "appendix",
        description: "appendices",
        loads: &[],
        commands: &[("\\appendixpage", "appendix title page")],
        environments: &["appendices", "subappendices"],
    },
    Package {
        name: "nicefrac",
        description: "slanted fractions",
        loads: &[],
        commands: &[("\\nicefrac{$1}{$2}", "slanted fraction")],
        environments: &[],
    },
    Package {
        name: "mhchem",
        description: "chemical formulas",
        loads: &[],
        commands: &[("\\ce{$1}", "chemical formula")],
        environments: &[],
    },
];

pub fn find(name: &str) -> Option<&'static Package> {
    PACKAGES.iter().find(|p| p.name == name)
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
    let mut v: Vec<(String, String)> = PACKAGES.iter().map(|p| (p.name.to_string(), p.description.to_string())).collect();
    v.sort();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_bodies() {
        assert_eq!(command_name("\\frac{$1}{$2}"), "\\frac");
        assert_eq!(command_name("\\section*{$1}"), "\\section*");
        assert_eq!(command_name("\\toprule"), "\\toprule");
        assert_eq!(command_name("\\item "), "\\item");
        assert_eq!(signature("\\textcolor{${1:red}}{$2}"), "\\textcolor{red}{}");
        assert_eq!(signature("\\newcommand{\\$1}{$2}"), "\\newcommand{\\}{}");
    }

    #[test]
    fn imported_packages_add_commands() {
        let none = commands_for([]);
        assert!(none.iter().any(|c| c.name == "\\section"));
        assert!(!none.iter().any(|c| c.name == "\\toprule"));
        let with = commands_for(["booktabs", "mathtools"]);
        assert!(with.iter().any(|c| c.name == "\\toprule" && c.detail.contains("booktabs")));
        // mathtools loads amsmath
        assert!(with.iter().any(|c| c.name == "\\text"));
        // \eqref is in LaTeX's list and amsmath's: once
        assert_eq!(with.iter().filter(|c| c.name == "\\eqref").count(), 1);
        let envs = environments_for(["mathtools"]);
        assert!(envs.iter().any(|(e, p)| e == "align" && p == "amsmath"));
        assert!(envs.iter().any(|(e, _)| e == "dcases"));
    }

    #[test]
    fn every_package_is_sound() {
        for p in PACKAGES {
            assert_eq!(PACKAGES.iter().filter(|q| q.name == p.name).count(), 1, "{} listed twice", p.name);
            for (body, _) in p.commands {
                assert!(body.starts_with('\\') && command_name(body).len() > 1, "{body}");
            }
        }
        for (body, _) in BASE_COMMANDS {
            assert!(command_name(body).len() > 1, "{body}");
        }
    }
}
