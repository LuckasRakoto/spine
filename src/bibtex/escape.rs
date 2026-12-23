//! Plain text turned into LaTeX, the other way round from `latex_to_plain`.

/// Plain text as LaTeX: special characters escaped, straight quotes turned
/// into LaTeX's, and the symbols pdflatex doesn't know as math.
pub fn plain_to_latex(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = ' ';
    for c in text.chars() {
        match c {
            '&' | '%' | '$' | '#' | '_' | '{' | '}' => out.extend(['\\', c]),
            '\\' => out.push_str("\\textbackslash{}"),
            '~' => out.push_str("\\textasciitilde{}"),
            '^' => out.push_str("\\textasciicircum{}"),
            '<' => out.push_str("\\textless{}"),
            '>' => out.push_str("\\textgreater{}"),
            '|' => out.push_str("\\textbar{}"),
            '"' if last.is_whitespace() || "([".contains(last) => out.push_str("``"),
            '"' => out.push_str("''"),
            _ => match math(c) {
                Some(m) => out.push_str(&format!("${m}$")),
                None => out.push(c),
            },
        }
        last = c;
    }
    out
}

/// The math for symbols that stop pdflatex when typed as they are.
fn math(c: char) -> Option<&'static str> {
    const SYMBOLS: &str = "−- ≤\\leq ≥\\geq ≠\\neq ≈\\approx ≡\\equiv ∼\\sim ∝\\propto ∞\\infty ∈\\in ∉\\notin ⊂\\subset ⊆\\subseteq \
        ∪\\cup ∩\\cap ∅\\emptyset ∀\\forall ∃\\exists ∂\\partial ∇\\nabla ∑\\sum ∏\\prod ∫\\int √\\surd ∗* ⋅\\cdot ∘\\circ ⊕\\oplus ⊗\\otimes \
        →\\to ←\\leftarrow ↔\\leftrightarrow ⇒\\Rightarrow ⇔\\Leftrightarrow ↦\\mapsto ′' ℓ\\ell ℝ\\mathbb{R} \
        α\\alpha β\\beta γ\\gamma δ\\delta ε\\varepsilon ϵ\\epsilon ζ\\zeta η\\eta θ\\theta ϑ\\vartheta ι\\iota κ\\kappa λ\\lambda μ\\mu ν\\nu \
        ξ\\xi π\\pi ρ\\rho σ\\sigma τ\\tau υ\\upsilon φ\\varphi ϕ\\phi χ\\chi ψ\\psi ω\\omega \
        Γ\\Gamma Δ\\Delta Θ\\Theta Λ\\Lambda Ξ\\Xi Π\\Pi Σ\\Sigma Υ\\Upsilon Φ\\Phi Ψ\\Psi Ω\\Omega";
    SYMBOLS.split_whitespace().find_map(|s| s.strip_prefix(c)).filter(|_| !c.is_ascii())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn special_characters_are_escaped() {
        assert_eq!(plain_to_latex("50% of R&D_x costs $3 #1 {a}"), "50\\% of R\\&D\\_x costs \\$3 \\#1 \\{a\\}");
        assert_eq!(plain_to_latex("a\\b ~ ^ < > |"), "a\\textbackslash{}b \\textasciitilde{} \\textasciicircum{} \\textless{} \\textgreater{} \\textbar{}");
        assert_eq!(plain_to_latex("the \"best\" (\"so far\") one"), "the ``best'' (``so far'') one");
        assert_eq!(plain_to_latex("α ≤ −1, ℝ, café – “x”"), "$\\alpha$ $\\leq$ $-$1, $\\mathbb{R}$, café – “x”");
    }
}
