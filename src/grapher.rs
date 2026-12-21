//! Function grapher: plots of `y = f(x)` and `x = g(y)`, with a TikZ export
//! that draws exactly what the grapher shows. Stored per project in
//! `.spine/grapher.json`.
//!
//! Expressions use the usual notation: `+ - * / ^`, parentheses, implicit
//! multiplication (`2x`, `3(x+1)`, `x sin(x)`), the constants `pi` and `e`,
//! and the functions listed in [`FUNCTIONS`]. A definition may name its
//! side: `y = x^2`, `f(x) = x^2`, `x = y^2`; without one, an expression in
//! `y` only is a function of `y`, anything else a function of `x`.

use serde::{Deserialize, Serialize};
use std::path::Path;

// ---------------------------------------------------------------------------
// Expressions
// ---------------------------------------------------------------------------

/// Functions of one argument that expressions may call.
pub const FUNCTIONS: &[&str] = &[
    "sin", "cos", "tan", "asin", "acos", "atan", "sinh", "cosh", "tanh", "exp", "ln", "log", "sqrt", "abs", "floor", "ceil", "sign",
];

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Num(f64),
    /// The free variable (x or y).
    Var,
    Neg(Box<Expr>),
    Bin(Op, Box<Expr>, Box<Expr>),
    Call(&'static str, Box<Expr>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
}

impl Expr {
    pub fn eval(&self, v: f64) -> f64 {
        match self {
            Expr::Num(n) => *n,
            Expr::Var => v,
            Expr::Neg(a) => -a.eval(v),
            Expr::Bin(op, a, b) => {
                let (a, b) = (a.eval(v), b.eval(v));
                match op {
                    Op::Add => a + b,
                    Op::Sub => a - b,
                    Op::Mul => a * b,
                    Op::Div => a / b,
                    Op::Pow => pow(a, b),
                }
            }
            Expr::Call(f, a) => {
                let a = a.eval(v);
                match *f {
                    "sin" => a.sin(),
                    "cos" => a.cos(),
                    "tan" => a.tan(),
                    "asin" => a.asin(),
                    "acos" => a.acos(),
                    "atan" => a.atan(),
                    "sinh" => a.sinh(),
                    "cosh" => a.cosh(),
                    "tanh" => a.tanh(),
                    "exp" => a.exp(),
                    "ln" => a.ln(),
                    "log" => a.log10(),
                    "sqrt" => a.sqrt(),
                    "abs" => a.abs(),
                    "floor" => a.floor(),
                    "ceil" => a.ceil(),
                    "sign" => {
                        if a == 0.0 {
                            0.0
                        } else {
                            a.signum()
                        }
                    }
                    _ => f64::NAN,
                }
            }
        }
    }
}

/// `a^b`, with odd roots of negative numbers real: `x^(1/3)` is defined
/// for negative x, as a reader of the graph expects.
fn pow(a: f64, b: f64) -> f64 {
    if a < 0.0 && b.fract() != 0.0 {
        let inv = 1.0 / b;
        if (inv - inv.round()).abs() < 1e-9 && (inv.round() as i64) % 2 != 0 {
            return -(-a).powf(b);
        }
    }
    a.powf(b)
}

/// Which variable a curve is a function of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Kind {
    /// y = f(x)
    #[default]
    OfX,
    /// x = g(y)
    OfY,
}

impl Kind {
    pub fn var(self) -> char {
        match self {
            Kind::OfX => 'x',
            Kind::OfY => 'y',
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Ident(String),
    Op(char),
    LParen,
    RParen,
}

fn tokenize(s: &str) -> Result<Vec<Tok>, String> {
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
fn split_ident(s: &str, var: char) -> Option<Vec<String>> {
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

struct Parser {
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
fn mentions(s: &str, v: char) -> bool {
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

// ---------------------------------------------------------------------------
// The graph
// ---------------------------------------------------------------------------

pub type Rgb = [u8; 3];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LineStyle {
    #[default]
    Solid,
    Dashed,
    Dotted,
}

impl LineStyle {
    pub const ALL: [LineStyle; 3] = [LineStyle::Solid, LineStyle::Dashed, LineStyle::Dotted];
    pub fn label(self) -> &'static str {
        match self {
            LineStyle::Solid => "Solid",
            LineStyle::Dashed => "Dashed",
            LineStyle::Dotted => "Dotted",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Curve {
    pub expr: String,
    pub color: Rgb,
    /// Line width in points.
    pub width: f32,
    pub style: LineStyle,
    pub visible: bool,
}

impl Default for Curve {
    fn default() -> Self {
        Curve { expr: String::new(), color: PALETTE[0], width: 1.2, style: LineStyle::Solid, visible: true }
    }
}

/// Colours given to new curves in turn.
pub const PALETTE: [Rgb; 6] = [[33, 102, 172], [214, 39, 40], [44, 160, 44], [255, 127, 14], [148, 103, 189], [23, 190, 207]];

/// The part of the plane shown.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Window {
    pub x_min: f64,
    pub x_max: f64,
    pub y_min: f64,
    pub y_max: f64,
}

impl Default for Window {
    fn default() -> Self {
        Window { x_min: -5.0, x_max: 5.0, y_min: -3.75, y_max: 3.75 }
    }
}

impl Window {
    pub fn width(&self) -> f64 {
        self.x_max - self.x_min
    }
    pub fn height(&self) -> f64 {
        self.y_max - self.y_min
    }
    pub fn is_valid(&self) -> bool {
        [self.x_min, self.x_max, self.y_min, self.y_max].iter().all(|v| v.is_finite()) && self.width() > 1e-9 && self.height() > 1e-9
    }
    /// Zoom by `factor` (> 1 zooms out) keeping the point (cx, cy) in place.
    pub fn zoom_at(&mut self, cx: f64, cy: f64, factor: f64) {
        let next = Window {
            x_min: cx + (self.x_min - cx) * factor,
            x_max: cx + (self.x_max - cx) * factor,
            y_min: cy + (self.y_min - cy) * factor,
            y_max: cy + (self.y_max - cy) * factor,
        };
        if next.is_valid() && next.width() < 1e9 && next.height() < 1e9 && next.width() > 1e-6 && next.height() > 1e-6 {
            *self = next;
        }
    }
    pub fn pan(&mut self, dx: f64, dy: f64) {
        self.x_min += dx;
        self.x_max += dx;
        self.y_min += dy;
        self.y_max += dy;
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Graph {
    pub curves: Vec<Curve>,
    pub window: Window,
    pub background: Rgb,
    pub axis_color: Rgb,
    pub grid_color: Rgb,
    pub show_grid: bool,
    pub show_axes: bool,
    pub show_ticks: bool,
    /// Size of the TikZ picture, in centimetres. The grapher shows the same
    /// shape.
    pub width_cm: f32,
    pub height_cm: f32,
}

impl Default for Graph {
    fn default() -> Self {
        Graph {
            curves: vec![Curve { expr: "sin(x)".into(), ..Default::default() }],
            window: Window::default(),
            background: [255, 255, 255],
            axis_color: [40, 40, 40],
            grid_color: [220, 220, 220],
            show_grid: true,
            show_axes: true,
            show_ticks: true,
            width_cm: 8.0,
            height_cm: 6.0,
        }
    }
}

impl Graph {
    pub fn load(path: &Path) -> Result<Self, String> {
        match std::fs::read_to_string(path) {
            Ok(s) => serde_json::from_str(&s).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        crate::fsutil::write_atomic(path, json.as_bytes()).map_err(|e| e.to_string())
    }

    /// Add an empty curve in the next colour of the palette.
    pub fn add_curve(&mut self) {
        let color = PALETTE.iter().copied().find(|c| !self.curves.iter().any(|k| k.color == *c)).unwrap_or(PALETTE[self.curves.len() % PALETTE.len()]);
        self.curves.push(Curve { color, ..Default::default() });
    }

    /// Width / height of the picture (and of the plot on screen).
    pub fn aspect(&self) -> f32 {
        if self.width_cm > 0.0 && self.height_cm > 0.0 { self.width_cm / self.height_cm } else { 4.0 / 3.0 }
    }
}

/// A grid step of 1, 2 or 5 × 10^k giving about `target` divisions of `span`.
pub fn nice_step(span: f64, target: f64) -> f64 {
    if span.is_nan() || span <= 0.0 || !span.is_finite() {
        return 1.0;
    }
    let raw = span / target.max(1.0);
    let mag = 10f64.powf(raw.log10().floor());
    let norm = raw / mag;
    let m = if norm < 1.5 {
        1.0
    } else if norm < 3.5 {
        2.0
    } else if norm < 7.5 {
        5.0
    } else {
        10.0
    };
    m * mag
}

/// Multiples of `step` within [lo, hi].
pub fn ticks(lo: f64, hi: f64, step: f64) -> Vec<f64> {
    if step.is_nan() || step <= 0.0 || !lo.is_finite() || !hi.is_finite() || (hi - lo) / step > 1000.0 {
        return Vec::new();
    }
    let first = (lo / step).ceil() as i64;
    let last = (hi / step).floor() as i64;
    (first..=last).map(|k| clean(k as f64 * step)).collect()
}

/// Round away floating-point noise (0.30000000000000004 → 0.3).
fn clean(v: f64) -> f64 {
    let r = (v * 1e9).round() / 1e9;
    if r == 0.0 { 0.0 } else { r }
}

/// A number for labels and TikZ: at most 4 decimals, no trailing zeros.
pub fn fmt_num(v: f64) -> String {
    let s = format!("{:.4}", clean(v));
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    if s == "-0" { "0".into() } else { s }
}

/// The curve as polylines, in plane coordinates, cut where it leaves the
/// window by far or is undefined. Points just outside the window are kept
/// (clipped when drawn) so lines run to the edge.
pub fn sample(expr: &Expr, kind: Kind, w: &Window, samples: usize) -> Vec<Vec<[f64; 2]>> {
    let (lo, hi) = match kind {
        Kind::OfX => (w.x_min, w.x_max),
        Kind::OfY => (w.y_min, w.y_max),
    };
    // The band of the other coordinate that counts as "near the window".
    let (blo, bhi) = match kind {
        Kind::OfX => (w.y_min - w.height(), w.y_max + w.height()),
        Kind::OfY => (w.x_min - w.width(), w.x_max + w.width()),
    };
    let n = samples.max(2);
    let pt = |t: f64, v: f64| match kind {
        Kind::OfX => [t, v],
        Kind::OfY => [v, t],
    };
    let inside = |v: f64| v.is_finite() && v >= blo && v <= bhi;
    let mut out: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut cur: Vec<[f64; 2]> = Vec::new();
    let mut prev: Option<(f64, f64)> = None;
    for i in 0..=n {
        let t = lo + (hi - lo) * i as f64 / n as f64;
        let v = expr.eval(t);
        match prev {
            Some((pt0, pv)) => {
                let (a_in, b_in) = (inside(pv), inside(v));
                if a_in && b_in {
                    cur.push(pt(t, v));
                } else if a_in && v.is_finite() {
                    // leaving the band: run to its edge, then stop
                    let edge = if v > bhi { bhi } else { blo };
                    cur.push(pt(lerp_at(pt0, pv, t, v, edge), edge));
                    out.push(std::mem::take(&mut cur));
                } else if a_in {
                    out.push(std::mem::take(&mut cur));
                } else if b_in && pv.is_finite() {
                    // entering the band from its edge
                    let edge = if pv > bhi { bhi } else { blo };
                    cur.push(pt(lerp_at(pt0, pv, t, v, edge), edge));
                    cur.push(pt(t, v));
                } else if b_in {
                    cur.push(pt(t, v));
                }
            }
            None => {
                if inside(v) {
                    cur.push(pt(t, v));
                }
            }
        }
        prev = Some((t, v));
    }
    out.push(cur);
    out.retain(|s| s.len() >= 2);
    out
}

/// The t at which the line from (t0, v0) to (t1, v1) reaches v.
fn lerp_at(t0: f64, v0: f64, t1: f64, v1: f64, v: f64) -> f64 {
    if v1 == v0 { t0 } else { t0 + (t1 - t0) * (v - v0) / (v1 - v0) }
}

// ---------------------------------------------------------------------------
// TikZ
// ---------------------------------------------------------------------------

fn html(c: Rgb) -> String {
    format!("{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

fn coord(p: [f64; 2]) -> String {
    format!("({},{})", fmt_num(p[0]), fmt_num(p[1]))
}

/// How many points TikZ gets per curve.
pub const TIKZ_SAMPLES: usize = 300;

/// A `tikzpicture` drawing the graph as the grapher shows it. Needs only
/// `\usepackage{tikz}`.
pub fn to_tikz(g: &Graph) -> String {
    let w = &g.window;
    let mut s = String::new();
    s.push_str("% Made with Spine's function grapher. Needs \\usepackage{tikz}.\n");
    for c in g.curves.iter().filter(|c| c.visible && !c.expr.trim().is_empty()) {
        s.push_str(&format!("% {}\n", c.expr.trim().replace('\n', " ")));
    }
    let xu = g.width_cm as f64 / w.width();
    let yu = g.height_cm as f64 / w.height();
    s.push_str(&format!("\\begin{{tikzpicture}}[x={}cm, y={}cm]\n", fmt_unit(xu), fmt_unit(yu)));
    s.push_str(&format!("  \\definecolor{{graphaxis}}{{HTML}}{{{}}}\n", html(g.axis_color)));
    s.push_str(&format!("  \\definecolor{{graphgrid}}{{HTML}}{{{}}}\n", html(g.grid_color)));
    let curves: Vec<(usize, &Curve, Kind, Expr)> = g
        .curves
        .iter()
        .enumerate()
        .filter(|(_, c)| c.visible)
        .filter_map(|(i, c)| parse_definition(&c.expr).ok().map(|(k, e)| (i, c, k, e)))
        .collect();
    for (i, c, _, _) in &curves {
        s.push_str(&format!("  \\definecolor{{graphcurve{}}}{{HTML}}{{{}}}\n", i + 1, html(c.color)));
    }
    let corner_lo = coord([w.x_min, w.y_min]);
    let corner_hi = coord([w.x_max, w.y_max]);
    if g.background != [255, 255, 255] {
        s.push_str(&format!("  \\definecolor{{graphbg}}{{HTML}}{{{}}}\n", html(g.background)));
        s.push_str(&format!("  \\fill[graphbg] {corner_lo} rectangle {corner_hi};\n"));
    }
    let xstep = nice_step(w.width(), 10.0);
    let ystep = nice_step(w.height(), 10.0 / g.aspect() as f64);
    let xt = ticks(w.x_min, w.x_max, xstep);
    let yt = ticks(w.y_min, w.y_max, ystep);
    if g.show_grid {
        let mut path = String::new();
        for x in &xt {
            path.push_str(&format!("\n    {} -- {}", coord([*x, w.y_min]), coord([*x, w.y_max])));
        }
        for y in &yt {
            path.push_str(&format!("\n    {} -- {}", coord([w.x_min, *y]), coord([w.x_max, *y])));
        }
        if !path.is_empty() {
            s.push_str(&format!("  \\draw[graphgrid, very thin]{path};\n"));
        }
    }
    // The axes sit on 0, or on the edge when 0 is out of view.
    let ax_y = 0f64.clamp(w.y_min, w.y_max);
    let ax_x = 0f64.clamp(w.x_min, w.x_max);
    if g.show_axes {
        s.push_str(&format!("  \\draw[graphaxis, ->] {} -- {} node[below left] {{$x$}};\n", coord([w.x_min, ax_y]), coord([w.x_max, ax_y])));
        s.push_str(&format!("  \\draw[graphaxis, ->] {} -- {} node[below left] {{$y$}};\n", coord([ax_x, w.y_min]), coord([ax_x, w.y_max])));
        if g.show_ticks {
            // Leave out 0 and the ticks at the ends (the arrow heads, the edges).
            for x in xt.iter().filter(|x| **x != 0.0 && (w.x_max - **x) > xstep * 0.3 && (**x - w.x_min) > xstep * 0.3) {
                s.push_str(&format!(
                    "  \\draw[graphaxis] ({x},{a}) ++(0,-2pt) -- ++(0,4pt) node[pos=0, below] {{\\scriptsize ${x}$}};\n",
                    x = fmt_num(*x),
                    a = fmt_num(ax_y)
                ));
            }
            for y in yt.iter().filter(|y| **y != 0.0 && (w.y_max - **y) > ystep * 0.3 && (**y - w.y_min) > ystep * 0.3) {
                s.push_str(&format!(
                    "  \\draw[graphaxis] ({a},{y}) ++(-2pt,0) -- ++(4pt,0) node[pos=0, left] {{\\scriptsize ${y}$}};\n",
                    y = fmt_num(*y),
                    a = fmt_num(ax_x)
                ));
            }
        }
    }
    if !curves.is_empty() {
        s.push_str("  \\begin{scope}\n");
        s.push_str(&format!("    \\clip {corner_lo} rectangle {corner_hi};\n"));
        for (i, c, kind, e) in &curves {
            let style = match c.style {
                LineStyle::Solid => "",
                LineStyle::Dashed => ", dashed",
                LineStyle::Dotted => ", dotted",
            };
            for seg in sample(e, *kind, w, TIKZ_SAMPLES) {
                s.push_str(&format!("    \\draw[graphcurve{}, line width={}pt{style}, line join=round]", i + 1, fmt_num(c.width as f64)));
                for (k, p) in seg.iter().enumerate() {
                    if k % 6 == 0 {
                        s.push_str("\n      ");
                    }
                    if k > 0 {
                        s.push_str(" -- ");
                    }
                    s.push_str(&coord(*p));
                }
                s.push_str(";\n");
            }
        }
        s.push_str("  \\end{scope}\n");
    }
    s.push_str("\\end{tikzpicture}\n");
    s
}

/// A unit length with enough digits for small windows.
fn fmt_unit(v: f64) -> String {
    let s = format!("{v:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(s: &str, x: f64) -> f64 {
        parse_expr(s, 'x').unwrap().eval(x)
    }

    #[test]
    fn arithmetic_and_precedence() {
        assert_eq!(ev("1 + 2 * 3", 0.0), 7.0);
        assert_eq!(ev("(1 + 2) * 3", 0.0), 9.0);
        assert_eq!(ev("2^3^2", 0.0), 512.0);
        assert_eq!(ev("-x^2", 3.0), -9.0);
        assert_eq!(ev("2^-1", 0.0), 0.5);
        assert_eq!(ev("10 / 4", 0.0), 2.5);
        assert_eq!(ev("1e-3 * 1000", 0.0), 1.0);
    }

    #[test]
    fn implicit_multiplication() {
        assert_eq!(ev("2x", 3.0), 6.0);
        assert_eq!(ev("2(x+1)", 3.0), 8.0);
        assert_eq!(ev("(x+1)(x-1)", 3.0), 8.0);
        assert!((ev("2pi", 0.0) - std::f64::consts::TAU).abs() < 1e-12);
        assert!((ev("x sin(x)", 2.0) - 2.0 * 2f64.sin()).abs() < 1e-12);
        assert!((ev("xsin(x)", 2.0) - 2.0 * 2f64.sin()).abs() < 1e-12);
        assert!((ev("2e", 0.0) - 2.0 * std::f64::consts::E).abs() < 1e-12);
        assert_eq!(ev("3x^2", 2.0), 12.0);
    }

    #[test]
    fn functions() {
        assert!((ev("sin(pi/2)", 0.0) - 1.0).abs() < 1e-12);
        assert!((ev("ln(e)", 0.0) - 1.0).abs() < 1e-12);
        assert!((ev("log(100)", 0.0) - 2.0).abs() < 1e-12);
        assert_eq!(ev("sqrt(16)", 0.0), 4.0);
        assert_eq!(ev("abs(-x)", 2.0), 2.0);
        assert!((ev("sin^2(x) + cos^2(x)", 0.7) - 1.0).abs() < 1e-12);
        assert!((ev("sin x", 1.0) - 1f64.sin()).abs() < 1e-12);
        assert!((ev("exp(x)", 1.0) - std::f64::consts::E).abs() < 1e-12);
        assert!(ev("sqrt(x)", -1.0).is_nan());
    }

    #[test]
    fn odd_roots_of_negatives_are_real() {
        assert!((ev("x^(1/3)", -8.0) + 2.0).abs() < 1e-9);
        assert!(ev("x^(1/2)", -4.0).is_nan());
    }

    #[test]
    fn errors_are_readable() {
        assert!(parse_expr("", 'x').is_err());
        assert!(parse_expr("(x + 1", 'x').unwrap_err().contains(")"));
        assert!(parse_expr("x + ", 'x').is_err());
        assert!(parse_expr("foo(x)", 'x').unwrap_err().contains("foo"));
        assert!(parse_expr("x $ 2", 'x').is_err());
        assert!(parse_expr("sin", 'x').is_err());
    }

    #[test]
    fn definitions_choose_the_variable() {
        assert_eq!(parse_definition("x^2").unwrap().0, Kind::OfX);
        assert_eq!(parse_definition("y = x^2").unwrap().0, Kind::OfX);
        assert_eq!(parse_definition("f(x) = x^2").unwrap().0, Kind::OfX);
        let (k, e) = parse_definition("x = y^2").unwrap();
        assert_eq!(k, Kind::OfY);
        assert_eq!(e.eval(3.0), 9.0);
        assert_eq!(parse_definition("y^2 + 1").unwrap().0, Kind::OfY);
        assert_eq!(parse_definition("g(y) = exp(y)").unwrap().0, Kind::OfY);
        // "exp" contains no variable on its own: a function of x by default
        assert_eq!(parse_definition("exp(1)").unwrap().0, Kind::OfX);
        assert!(parse_definition("y = x + y").unwrap_err().contains("can't use y"));
        assert!(parse_definition("z = x").is_err());
    }

    #[test]
    fn nice_steps_and_ticks() {
        assert_eq!(nice_step(10.0, 10.0), 1.0);
        assert_eq!(nice_step(20.0, 10.0), 2.0);
        assert_eq!(nice_step(0.5, 10.0), 0.05);
        assert_eq!(ticks(-1.0, 1.0, 0.5), vec![-1.0, -0.5, 0.0, 0.5, 1.0]);
        assert_eq!(ticks(0.05, 0.35, 0.1), vec![0.1, 0.2, 0.3]);
        assert_eq!(fmt_num(0.30000000000000004), "0.3");
        assert_eq!(fmt_num(-0.0), "0");
        assert_eq!(fmt_num(2.0), "2");
    }

    #[test]
    fn sampling_breaks_at_asymptotes_and_gaps() {
        let w = Window::default();
        let (k, e) = parse_definition("1/x").unwrap();
        let segs = sample(&e, k, &w, 400);
        assert_eq!(segs.len(), 2, "1/x has two branches");
        for s in &segs {
            for p in s {
                assert!(p[1] >= w.y_min - w.height() - 1e-9 && p[1] <= w.y_max + w.height() + 1e-9);
            }
        }
        let (k, e) = parse_definition("sqrt(x)").unwrap();
        let segs = sample(&e, k, &w, 400);
        assert_eq!(segs.len(), 1);
        assert!(segs[0][0][0] >= 0.0);
        let (k, e) = parse_definition("tan(x)").unwrap();
        // four asymptotes in [-5, 5]: ±π/2, ±3π/2 → 5 branches
        assert_eq!(sample(&e, k, &w, 800).len(), 5);
    }

    #[test]
    fn functions_of_y_swap_coordinates() {
        let w = Window::default();
        let (k, e) = parse_definition("x = y^2").unwrap();
        let segs = sample(&e, k, &w, 100);
        assert!(!segs.is_empty());
        for p in segs.iter().flatten() {
            assert!((p[0] - p[1] * p[1]).abs() < 1e-6 || p[0] >= w.x_max);
        }
    }

    #[test]
    fn tikz_has_colours_clip_and_curves() {
        let mut g = Graph::default();
        g.curves[0].color = [255, 0, 0];
        g.curves[0].style = LineStyle::Dashed;
        g.add_curve();
        g.curves[1].expr = "x = y^2".into();
        g.axis_color = [0, 0, 255];
        let t = to_tikz(&g);
        assert!(t.starts_with("% Made with Spine"));
        assert!(t.contains("\\begin{tikzpicture}[x=0.8cm, y=0.8cm]"), "{t}");
        assert!(t.contains("\\definecolor{graphcurve1}{HTML}{FF0000}"));
        assert!(t.contains("\\definecolor{graphaxis}{HTML}{0000FF}"));
        assert!(t.contains("\\definecolor{graphcurve2}"));
        assert!(t.contains("\\clip (-5,-3.75) rectangle (5,3.75);"));
        assert!(t.contains("dashed"));
        assert!(t.contains("node[below left] {$x$}"));
        assert!(t.trim_end().ends_with("\\end{tikzpicture}"));
        assert!(!t.contains("graphbg"), "white background is not filled");
        // Balanced braces, so it compiles.
        assert_eq!(t.matches('{').count(), t.matches('}').count());
    }

    #[test]
    fn tikz_leaves_out_hidden_and_broken_curves() {
        let mut g = Graph::default();
        g.curves[0].visible = false;
        g.add_curve();
        g.curves[1].expr = "x +".into();
        let t = to_tikz(&g);
        assert!(!t.contains("graphcurve"));
        assert!(!t.contains("\\clip"));
    }

    #[test]
    fn graph_round_trips_and_fills_missing_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("grapher.json");
        let mut g = Graph::default();
        g.add_curve();
        g.curves[1].expr = "x^2".into();
        g.save(&path).unwrap();
        assert_eq!(Graph::load(&path).unwrap(), g);
        std::fs::write(&path, r#"{"curves":[{"expr":"x"}]}"#).unwrap();
        let g = Graph::load(&path).unwrap();
        assert_eq!(g.curves[0].expr, "x");
        assert!(g.curves[0].visible);
        assert_eq!(g.width_cm, 8.0);
        assert_eq!(Graph::load(&dir.path().join("missing.json")).unwrap(), Graph::default());
    }

    #[test]
    fn zoom_keeps_the_point_under_the_cursor() {
        let mut w = Window::default();
        w.zoom_at(1.0, 1.0, 0.5);
        assert!((w.x_min - -2.0).abs() < 1e-12 && (w.x_max - 3.0).abs() < 1e-12);
        w.pan(1.0, 0.0);
        assert!((w.x_min - -1.0).abs() < 1e-12);
    }
}
