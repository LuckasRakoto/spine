use super::*;
use super::parse::*;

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
