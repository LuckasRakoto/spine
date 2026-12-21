use super::*;

#[test]
fn page_layout_stacks_pages() {
    let sizes = vec![vec2(100.0, 200.0), vec2(100.0, 100.0)];
    let (tops, total) = page_tops(&sizes, 2.0);
    assert_eq!(tops, vec![PAGE_GAP, PAGE_GAP + 400.0 + PAGE_GAP]);
    assert_eq!(total, tops[1] + 200.0 + PAGE_GAP);
}

#[test]
fn visible_page_range() {
    let sizes = vec![vec2(100.0, 100.0); 10];
    let (tops, _) = page_tops(&sizes, 1.0);
    assert_eq!(visible_pages(&tops, &sizes, 1.0, 0.0, 50.0), Some((0, 0)));
    assert_eq!(visible_pages(&tops, &sizes, 1.0, 100.0, 250.0), Some((0, 2)));
    assert_eq!(visible_pages(&tops, &sizes, 1.0, 5000.0, 6000.0), None);
}

#[test]
fn scale_quantization_and_limits() {
    let a4 = vec2(595.0, 842.0);
    assert_eq!(quantize_scale(2.01, a4), 2.0);
    assert_eq!(quantize_scale(0.01, a4), 0.25);
    let max = quantize_scale(100.0, a4);
    assert!(842.0 * max <= MAX_TEXTURE_SIDE + 0.5);
}

#[test]
fn stroke_simplification_keeps_endpoints() {
    let pts = vec![[0.0, 0.0], [0.1, 0.0], [0.2, 0.0], [5.0, 0.0], [5.1, 0.0]];
    let s = simplify_stroke(&pts, 1.0);
    assert_eq!(s, vec![[0.0, 0.0], [5.0, 0.0], [5.1, 0.0]]);
    assert!(simplify_stroke(&[], 1.0).is_empty());
}

/// Renders a real LaTeX-produced PDF with hayro when TeX is available.
#[test]
fn hayro_renders_latex_output() {
    use crate::compiler::*;
    let tc = Toolchain::discover(None);
    let Some(pdflatex) = tc.find("pdflatex") else {
        eprintln!("skipping: pdflatex not installed");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("t.tex"), "\\documentclass{article}\\begin{document}Hello $x^2$\\end{document}").unwrap();
    let ok = std::process::Command::new(pdflatex)
        .args(["-interaction=nonstopmode", "t.tex"])
        .current_dir(dir.path())
        .output()
        .unwrap()
        .status
        .success();
    assert!(ok);
    let data = std::fs::read(dir.path().join("t.pdf")).unwrap();
    let pdf = hayro::hayro_syntax::Pdf::new(data).unwrap();
    let page = &pdf.pages()[0];
    let cache = hayro::RenderCache::new();
    let pix = hayro::render(
        page,
        &cache,
        &hayro::hayro_interpret::InterpreterSettings::default(),
        &hayro::RenderSettings::default(),
        &hayro::PixmapSettings { x_scale: 2.0, y_scale: 2.0, bg_color: hayro::vello_cpu::color::palette::css::WHITE },
    );
    assert!(pix.width() > 1000 && pix.height() > 1400);
    let dark = pix.data_as_u8_slice().chunks(4).filter(|p| p[0] < 128).count();
    assert!(dark > 100, "text should produce dark pixels, got {dark}");
    if let Ok(dir) = std::env::var("SPINE_RENDER_DUMP") {
        std::fs::write(Path::new(&dir).join("hayro_test.png"), pix.into_png().unwrap()).unwrap();
    }
}
