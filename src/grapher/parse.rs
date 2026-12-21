//! Reading what the user typed: y = …, x = … or a parametric curve, into an
//! expression to evaluate.

use super::*;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Tok {
    Num(f64),
    Ident(String),
    Op(char),
    LParen,
    RParen,
}

pub(super) fn tokenize(s: &str) -> Result<Vec<Tok>, String> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() || (c == '.' && chars.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            // exponent: 1e-3 (but not "2e" = 2·e, or "2exp")
            if i < chars.len()
                && (chars[i] == 'e' || chars[i] == 'E')
                && (chars.get(i + 1).is_some_and(|d| d.is_ascii_digit())
                    || (matches!(chars.get(i + 1), Some('+' | '-')) && chars.get(i + 2).is_some_and(|d| d.is_ascii_digit())))
            {
                i += 2;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
            }
            let text: String = chars[start..i].iter().collect();
            out.push(Tok::Num(text.parse().map_err(|_| format!("“{text}” is not a number"))?));
        } else if c.is_alphabetic() {
            let start = i;
            while i < chars.len() && chars[i].is_alphanumeric() {
                i += 1;
            }
            out.push(Tok::Ident(chars[start..i].iter().collect()));
        } else {
            match c {
                '+' | '-' | '*' | '/' | '^' => out.push(Tok::Op(c)),
                '·' | '×' => out.push(Tok::Op('*')),
                '−' => out.push(Tok::Op('-')),
                '(' | '[' | '{' => out.push(Tok::LParen),
                ')' | ']' | '}' => out.push(Tok::RParen),
                'π' => out.push(Tok::Ident("pi".into())),
                _ => return Err(format!("Unexpected “{c}”")),
            }
            i += 1;
        }
    }
    Ok(out)
}

/// Split a run of letters such as `xsin` or `pix` into names the parser
/// knows (`x`, `sin`, `pi`), longest first. None when it can't.
pub(super) fn split_ident(s: &str, var: char) -> Option<Vec<String>> {
    if s.is_empty() {
        return Some(Vec::new());
    }
    let lower = s.to_lowercase();
    let mut names: Vec<&str> = FUNCTIONS.to_vec();
    names.extend(["pi", "e"]);
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    let var_s = var.to_string();
    for n in names.iter().copied().chain(std::iter::once(var_s.as_str())) {
        if lower.starts_with(n)
            && let Some(mut rest) = split_ident(&s[n.len()..], var)
        {
            rest.insert(0, n.to_string());
            return Some(rest);
        }
    }
    None
}

pub(super) struct Parser {
    toks: Vec<Tok>,
    pos: usize,
    var: char,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }
    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        self.pos += 1;
        t
    }
    // sum := term (('+'|'-') term)*
    fn sum(&mut self) -> Result<Expr, String> {
        let mut a = self.term()?;
        while let Some(Tok::Op(c @ ('+' | '-'))) = self.peek() {
            let op = if *c == '+' { Op::Add } else { Op::Sub };
            self.pos += 1;
            let b = self.term()?;
            a = Expr::Bin(op, Box::new(a), Box::new(b));
        }
        Ok(a)
    }
    // term := unary (('*'|'/'| implicit) unary)*
    fn term(&mut self) -> Result<Expr, String> {
        let mut a = self.unary()?;
        loop {
            match self.peek() {
                Some(Tok::Op(c @ ('*' | '/'))) => {
                    let op = if *c == '*' { Op::Mul } else { Op::Div };
                    self.pos += 1;
                    let b = self.unary()?;
                    a = Expr::Bin(op, Box::new(a), Box::new(b));
                }
                // 2x, 2(x+1), (x+1)(x-1), x sin(x)
                Some(Tok::Num(_) | Tok::Ident(_) | Tok::LParen) => {
                    let b = self.power()?;
                    a = Expr::Bin(Op::Mul, Box::new(a), Box::new(b));
                }
                _ => return Ok(a),
            }
        }
    }
    // unary := '-' unary | '+' unary | power
    fn unary(&mut self) -> Result<Expr, String> {
        match self.peek() {
            Some(Tok::Op('-')) => {
                self.pos += 1;
                Ok(Expr::Neg(Box::new(self.unary()?)))
            }
            Some(Tok::Op('+')) => {
                self.pos += 1;
                self.unary()
            }
            _ => self.power(),
        }
    }
    // power := atom ('^' unary)?   (right associative: 2^3^2 = 2^9)
    fn power(&mut self) -> Result<Expr, String> {
        let base = self.atom()?;
        if let Some(Tok::Op('^')) = self.peek() {
            self.pos += 1;
            let exp = self.unary()?;
            return Ok(Expr::Bin(Op::Pow, Box::new(base), Box::new(exp)));
        }
        Ok(base)
    }
    fn atom(&mut self) -> Result<Expr, String> {
        match self.next() {
            Some(Tok::Num(n)) => Ok(Expr::Num(n)),
            Some(Tok::LParen) => {
                let e = self.sum()?;
                match self.next() {
                    Some(Tok::RParen) => Ok(e),
                    _ => Err("A “)” is missing".into()),
                }
            }
            Some(Tok::Ident(name)) => {
                let Some(parts) = split_ident(&name, self.var) else {
                    return Err(format!("Unknown name “{name}” (the variable is {})", self.var));
                };
                // "xsin" → x · sin(…): every part but the last is a value
                // multiplied in; the last may be a function taking what follows.
                let mut out: Option<Expr> = None;
                let n = parts.len();
                for (i, p) in parts.into_iter().enumerate() {
                    let e = self.name(&p, i + 1 == n)?;
                    out = Some(match out {
                        None => e,
                        Some(a) => Expr::Bin(Op::Mul, Box::new(a), Box::new(e)),
                    });
                }
                out.ok_or_else(|| "Empty name".into())
            }
            Some(Tok::RParen) => Err("Unexpected “)”".into()),
            Some(Tok::Op(c)) => Err(format!("Unexpected “{c}”")),
            None => Err("The expression ends too early".into()),
        }
    }
    fn name(&mut self, p: &str, last: bool) -> Result<Expr, String> {
        if let Some(f) = FUNCTIONS.iter().find(|f| **f == p) {
            if !last {
                return Err(format!("{f} needs an argument, as in {f}(x)"));
            }
            // sin^2(x) = (sin x)^2
            let mut square = None;
            if let Some(Tok::Op('^')) = self.peek() {
                self.pos += 1;
                square = Some(self.atom()?);
            }
            // sin(x), or sin x (one factor: sin 2x is (sin 2)·x)
            let arg = if let Some(Tok::LParen) = self.peek() { self.atom()? } else { self.power()? };
            let call = Expr::Call(f, Box::new(arg));
            return Ok(match square {
                Some(e) => Expr::Bin(Op::Pow, Box::new(call), Box::new(e)),
                None => call,
            });
        }
        match p {
            "pi" => Ok(Expr::Num(std::f64::consts::PI)),
            "e" => Ok(Expr::Num(std::f64::consts::E)),
            v if v.len() == 1 && v.starts_with(self.var) => Ok(Expr::Var),
            other => Err(format!("Unknown name “{other}”")),
        }
    }
}

/// Parse an expression in the variable `var`.
pub fn parse_expr(s: &str, var: char) -> Result<Expr, String> {
    let toks = tokenize(s)?;
    if toks.is_empty() {
        return Err("Type a function, such as x^2".into());
    }
    let mut p = Parser { toks, pos: 0, var };
    let e = p.sum()?;
    match p.peek() {
        None => Ok(e),
        Some(Tok::RParen) => Err("Unexpected “)”".into()),
        Some(_) => Err("Unexpected text after the expression".into()),
    }
}

/// Does the text mention the letter `v` as a variable (not inside a name
/// like "exp")?
pub(super) fn mentions(s: &str, v: char) -> bool {
    let toks = tokenize(s).unwrap_or_default();
    toks.iter().any(|t| match t {
        Tok::Ident(name) => split_ident(name, v).is_some_and(|parts| parts.iter().any(|p| p.len() == 1 && p.starts_with(v))),
        _ => false,
    })
}

/// Parse a definition: `y = …`, `f(x) = …`, `x = …`, `g(y) = …`, or a bare
/// expression (in y only → a function of y, otherwise of x).
pub fn parse_definition(s: &str) -> Result<(Kind, Expr), String> {
    let (lhs, rhs) = match s.split_once('=') {
        Some((l, r)) => (Some(l.trim()), r),
        None => (None, s),
    };
    let kind = match lhs {
        Some(l) => {
            let l = l.replace(' ', "");
            if l == "y" || l.ends_with("(x)") {
                Kind::OfX
            } else if l == "x" || l.ends_with("(y)") {
                Kind::OfY
            } else {
                return Err(format!("Write y = … or x = … (not “{l} = …”)"));
            }
        }
        None if mentions(rhs, 'y') && !mentions(rhs, 'x') => Kind::OfY,
        None => Kind::OfX,
    };
    let other = if kind == Kind::OfX { 'y' } else { 'x' };
    match parse_expr(rhs, kind.var()) {
        Ok(e) => Ok((kind, e)),
        Err(_) if mentions(rhs, other) => Err(format!("A function of {} can't use {other}", kind.var())),
        Err(e) => Err(e),
    }
}
