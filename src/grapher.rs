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

mod parse;
mod tikz;

pub(crate) use parse::parse_definition;
pub(crate) use tikz::to_tikz;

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

#[cfg(test)]
mod tests;
