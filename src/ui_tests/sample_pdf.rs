//! A small PDF made by hand, for the paper of the demo library when
//! pdflatex isn't installed (CI): the viewer, the reader and the AI
//! overview's text extraction then run everywhere.

/// A two-page US Letter PDF: a title, a short paragraph in Helvetica and a
/// coloured box on each page.
pub(super) fn sample_pdf() -> Vec<u8> {
    let mut objects: Vec<String> = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>".into(),
        page(5),
        page(6),
    ];
    let first = content(
        "Attention Is All You Need",
        &[
            "Transformers use attention only, without recurrence or convolutions.",
            "They train faster and translate better than RNN baselines.",
            "On English to German translation the big model sets a new record,",
            "after training for three and a half days on eight GPUs.",
            "The same model also parses English constituency trees well.",
        ],
        "0.2 0.4 0.9",
    );
    let second = content(
        "Model",
        &[
            "Encoder and decoder stacks of self-attention layers.",
            "Multi-head attention looks at several positions at once,",
            "and positional encodings tell the model where each word is.",
            "Residual connections and layer normalisation wrap every sub-layer.",
        ],
        "0.9 0.3 0.3",
    );
    for c in [first, second] {
        objects.push(format!("<< /Length {} >>\nstream\n{c}\nendstream", c.len()));
    }
    objects.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into());

    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (i, o) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.push_str(&format!("{} 0 obj\n{o}\nendobj\n", i + 1));
    }
    let xref = out.len();
    out.push_str(&format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1));
    for o in offsets {
        out.push_str(&format!("{o:010} 00000 n \n"));
    }
    out.push_str(&format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1));
    out.into_bytes()
}

/// A page whose content is object `content`, with the font as object 7.
fn page(content: usize) -> String {
    format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents {content} 0 R /Resources << /Font << /F1 7 0 R >> >> >>")
}

/// A heading, lines of body text below it and a box filled with `rgb`.
fn content(title: &str, lines: &[&str], rgb: &str) -> String {
    let mut c = format!("BT /F1 24 Tf 72 700 Td ({title}) Tj ET\n");
    for (i, l) in lines.iter().enumerate() {
        c.push_str(&format!("BT /F1 12 Tf 72 {} Td ({l}) Tj ET\n", 660 - 18 * i));
    }
    c.push_str(&format!("{rgb} rg 72 360 468 200 re f"));
    c
}

/// The PDF opens, both pages draw, and its text can be read back.
#[test]
fn the_sample_pdf_renders_and_reads() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.pdf");
    std::fs::write(&path, sample_pdf()).unwrap();
    let pdf = hayro::hayro_syntax::Pdf::new(std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(pdf.pages().len(), 2);
    let cache = hayro::RenderCache::new();
    let settings = hayro::PixmapSettings { x_scale: 1.0, y_scale: 1.0, bg_color: hayro::vello_cpu::color::palette::css::WHITE };
    let pix = hayro::render(&pdf.pages()[0], &cache, &hayro::hayro_interpret::InterpreterSettings::default(), &hayro::RenderSettings::default(), &settings);
    let colored = pix.data_as_u8_slice().chunks(4).filter(|p| p[2] > 150 && p[0] < 100).count();
    assert!(colored > 10_000, "the blue box is drawn: {colored}");
    let text = crate::ai::pdf_text(&path).unwrap();
    assert!(text.contains("Attention Is All You Need") && text.contains("Multi-head"), "{text}");
}
