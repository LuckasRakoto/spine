//! Exporting a graph as a TikZ / pgfplots picture for the thesis.

use super::*;

pub(super) fn html(c: Rgb) -> String {
    format!("{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

pub(super) fn coord(p: [f64; 2]) -> String {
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
pub(super) fn fmt_unit(v: f64) -> String {
    let s = format!("{v:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}
