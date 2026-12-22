use super::*;
use crate::pdfview::{entry, find};

/// Three pages made by hand (no TeX needed). The first has links to the
/// second source of the bibliography on the last page ("Cite"), to a heading
/// on the second page ("Section"), to a web page ("Web"), and one that would
/// run a program ("Run"), at 72, 172, 272 and 372 points from the left and
/// 72 from the top.
pub fn linked_pdf() -> Vec<u8> {
    let text = |lines: &[(u32, u32, &str)]| {
        let c: String = lines.iter().map(|(x, y, s)| format!("BT /F1 12 Tf {x} {y} Td ({s}) Tj ET\n")).collect();
        format!("<< /Length {} >>\nstream\n{c}\nendstream", c.len())
    };
    let page = |content: u32, more: &str| format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 9 0 R >> >> /Contents {content} 0 R {more} >>");
    let link = |x: u32, target: &str| format!("<< /Type /Annot /Subtype /Link /Rect [{x} 714 {} 730] {target} >>", x + 50);
    let links = [
        link(72, "/A << /S /GoTo /D (cite.second) >>"),
        link(172, "/Dest /heading"),
        link(272, "/A << /S /URI /URI (https://example.org/a) >>"),
        link(372, "/A << /S /Launch /F (calc.exe) >>"),
    ];
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R /Names << /Dests 10 0 R >> /Dests << /heading [4 0 R /FitH 740] >> >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R 4 0 R 5 0 R] /Count 3 >>".to_string(),
        page(6, &format!("/Annots [{}]", links.join(" "))),
        page(7, ""),
        page(8, ""),
        text(&[(72, 718, "Cite"), (172, 718, "Section"), (272, 718, "Web"), (372, 718, "Run")]),
        text(&[(72, 720, "Heading"), (72, 700, "Some text after the heading.")]),
        text(&[(72, 420, "[1] First source."), (72, 400, "[2] Second source, which is"), (90, 386, "two lines long."), (72, 366, "[3] Third source.")]),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        // The tree of names loops back to its root, as a broken file could.
        "<< /Kids [11 0 R 10 0 R] >>".to_string(),
        "<< /Names [(cite.first) [5 0 R /XYZ 72 433 null] (cite.second) << /D [5 0 R /XYZ 72 413 null] >> (cite.third) [5 0 R /XYZ 72 379 null]] >>".to_string(),
    ];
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

/// The text highlighted for a link to `place`.
fn highlighted(pdf: &Pdf, place: &Place, sources: &[Place]) -> String {
    let text = find::read_page(&pdf.pages()[place.page], &hayro::hayro_interpret::InterpreterCache::new());
    let b = entry::entry_at(&text, place, sources).expect("something to highlight").expand(0.5);
    text.chars.iter().zip(&text.rects).filter(|(_, r)| b.contains_rect(**r) || !r.is_positive()).map(|(c, _)| c).collect::<String>().trim().to_string()
}

fn places(links: &Links, page: usize) -> Vec<Place> {
    links.pages[page]
        .iter()
        .filter_map(|l| match &l.target {
            Target::Place(p) => Some(p.clone()),
            Target::Web(_) => None,
        })
        .collect()
}

#[test]
fn reads_where_links_are_and_where_they_go() {
    let pdf = Pdf::new(linked_pdf()).unwrap();
    let links = read_links(&pdf);
    assert_eq!(links.pages.iter().map(Vec::len).collect::<Vec<_>>(), [3, 0, 0], "the link that runs a program is left out");
    assert_eq!(links.pages[0][0].rect, Rect::from_min_max(Pos2::new(72.0, 62.0), Pos2::new(122.0, 78.0)));
    assert_eq!(links.pages[0][2].target, Target::Web("https://example.org/a".into()));
    let places = places(&links, 0);
    assert_eq!(places[0], Place { page: 2, x: Some(72.0), y: Some(379.0), source: true });
    assert_eq!(places[1], Place { page: 1, x: None, y: Some(52.0), source: false });
    assert_eq!(links.sources.len(), 3);
    assert_eq!(highlighted(&pdf, &places[0], &links.sources), "[2] Second source, which is two lines long.");
    assert_eq!(highlighted(&pdf, &places[1], &links.sources), "Heading");
}

#[test]
fn opens_only_web_and_mail_addresses() {
    assert!(is_web("https://doi.org/10.1000/1") && is_web("HTTP://a.org") && is_web("mailto:a@b.org"));
    assert!(!is_web("file:///etc/passwd") && !is_web("javascript:alert(1)") && !is_web("chapter2.pdf"));
}

/// What LaTeX makes with hyperref, in the bibliography styles most used.
#[test]
fn finds_the_cited_source_in_latex_output() {
    let tc = crate::compiler::Toolchain::discover(None);
    let Some(pdflatex) = tc.find("pdflatex") else {
        eprintln!("skipping: pdflatex not installed");
        return;
    };
    let item = |label: &str, key: &str, text: &str| format!("\\bibitem{label}{{{key}}} {text}\n");
    let long = "Second Author. A title long enough that it needs a second line in the bibliography. \\emph{A Journal of Long Titles}, 27:97--111, 1984.";
    for (class, natbib) in [("\\documentclass{article}", false), ("\\documentclass[twocolumn]{article}", true), ("\\documentclass[12pt]{report}\\linespread{1.6}", true)] {
        let label = |l: &str| if natbib { format!("[{l}]") } else { String::new() };
        let items = item(&label("First(1983)"), "one", "First Author. Short. 1983.") + &item(&label("Second(1984)"), "two", long) + &item(&label("Third(1985)"), "three", "Third Author. Last. 1985.");
        let package = if natbib { "\\usepackage{natbib}" } else { "" };
        let source = format!("{class}{package}\\usepackage[hidelinks]{{hyperref}}\\begin{{document}}See \\cite{{two}} and \\cite{{three}}.\\newpage\\begin{{thebibliography}}{{9}}\n{items}\\end{{thebibliography}}\\end{{document}}");
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("t.tex"), source).unwrap();
        for _ in 0..2 {
            assert!(std::process::Command::new(&pdflatex).args(["-interaction=nonstopmode", "t.tex"]).current_dir(dir.path()).output().unwrap().status.success());
        }
        let pdf = Pdf::new(std::fs::read(dir.path().join("t.pdf")).unwrap()).unwrap();
        let links = read_links(&pdf);
        // natbib links the author and the year on their own.
        let places = places(&links, 0);
        let (two, three) = (highlighted(&pdf, &places[0], &links.sources), highlighted(&pdf, places.last().unwrap(), &links.sources));
        assert!(two.contains("Second Author") && two.ends_with("1984."), "{class}: {two}");
        assert!(three.contains("Third Author") && three.ends_with("1985.") && !three.contains("1984"), "{class}: {three}");
        assert!(!two.contains("First Author"), "{class}: {two}");
    }
}
