//! Tests of the text read from a PDF, and of finding in it.

use super::*;

/// A one-page PDF with two lines in Helvetica (no TeX needed).
pub fn tiny_pdf() -> Vec<u8> {
    let content = "BT /F1 12 Tf 72 720 Td (Hello brave world) Tj 0 -20 Td (second line) Tj ET";
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>".to_string(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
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

fn line(text: &mut PageText, words: &[&str], y: f32) {
    let mut x = 0.0;
    for w in words {
        for c in w.chars() {
            text.push_glyph(&c.to_string(), Rect::from_min_max(Pos2::new(x, y), Pos2::new(x + 5.0, y + 10.0)));
            x += 5.0;
        }
        x += 4.0; // a word gap
    }
}

#[test]
fn spaces_come_from_gaps_and_new_lines() {
    let mut t = PageText::default();
    line(&mut t, &["Hello", "world"], 0.0);
    line(&mut t, &["again"], 20.0);
    assert_eq!(t.chars.iter().collect::<String>(), "Hello world again");
    assert_eq!(t.chars.len(), t.rects.len());
}

#[test]
fn finds_matches_ignoring_case_and_across_lines() {
    let mut t = PageText::default();
    line(&mut t, &["The", "Spine", "of"], 0.0);
    line(&mut t, &["the", "book"], 20.0);
    let ms = find_in_page(3, &t, &normalize("the", false), false);
    assert_eq!(ms.len(), 2);
    assert_eq!(ms[0].page, 3);
    assert_eq!(find_in_page(0, &t, &normalize("the", true), true).len(), 1);
    let across = find_in_page(0, &t, &normalize("of  the", false), false);
    assert_eq!(across.len(), 1);
    assert_eq!(across[0].rects.len(), 2, "one box per line");
    assert!(find_in_page(0, &t, &normalize("  ", false), false).is_empty());
}

#[test]
fn ligatures_split_into_letters() {
    let mut t = PageText::default();
    t.push_glyph("e", Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(5.0, 10.0)));
    t.push_glyph("\u{FB03}", Rect::from_min_max(Pos2::new(5.0, 0.0), Pos2::new(14.0, 10.0)));
    assert_eq!(t.chars.iter().collect::<String>(), "effi");
    assert_eq!(find_in_page(0, &t, &normalize("ffi", false), false).len(), 1);
}

#[test]
fn reads_words_and_where_they_are_from_a_pdf() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.pdf");
    std::fs::write(&path, tiny_pdf()).unwrap();
    let (tx, rx) = mpsc::channel();
    read_text(path, 7, tx, egui::Context::default());
    let (generation, page, pages, text) = rx.recv().unwrap();
    assert_eq!((generation, page, pages), (7, 0, 1));
    assert_eq!(text.chars.iter().collect::<String>(), "Hello brave world second line");
    let ms = find_in_page(0, &text, &normalize("BRAVE", false), false);
    assert_eq!(ms.len(), 1);
    let r = ms[0].rects[0];
    // x from 72 pt, on the first line 72 pt below the top (792 - 720).
    assert!(r.min.x > 90.0 && r.max.x < 200.0, "{r:?}");
    assert!(r.min.y > 60.0 && r.max.y < 80.0 && r.min.y < 72.0 && r.max.y > 72.0, "{r:?}");
    let second = find_in_page(0, &text, &normalize("second", false), false);
    assert!(second[0].rects[0].center().y > r.center().y + 15.0, "the second line is lower");
}

#[test]
fn goes_to_a_match_read_after_typing() {
    let mut t = PageText::default();
    line(&mut t, &["a"], 0.0);
    let mut f = PdfFind { query: "a".into(), pages: vec![None, None], ..Default::default() };
    f.search(1);
    assert_eq!(f.pick_match(1), None, "nothing read yet");
    f.pages[0] = Some(t);
    f.matches = find_in_page(0, f.pages[0].as_ref().unwrap(), &['a'], false);
    assert_eq!(f.pick_match(1), None, "page 2 may still have one");
    f.pages[1] = Some(PageText::default());
    assert_eq!(f.pick_match(1).map(|t| t.0), Some(0));
    assert_eq!(f.pick_match(1), None, "only once");
}

#[test]
fn steps_wrap_around() {
    let mut f = PdfFind::default();
    let mut t = PageText::default();
    line(&mut t, &["a", "b", "a"], 0.0);
    f.pages = vec![None, Some(t)];
    f.query = "a".into();
    f.search(0);
    assert_eq!(f.current, Some(0));
    f.step(false);
    assert_eq!(f.current, Some(1));
    assert_eq!(f.step(false).map(|t| t.0), Some(1));
    assert_eq!(f.current, Some(0), "wraps to the first");
    f.step(true);
    assert_eq!(f.current, Some(1), "and back to the last");
}

#[test]
fn a_word_hyphenated_over_two_lines_is_found() {
    let mut t = PageText::default();
    line(&mut t, &["self-", "atten-"], 0.0);
    line(&mut t, &["tion", "layers"], 20.0);
    let ms = find_in_page(0, &t, &normalize("attention lay", false), false);
    assert_eq!(ms.len(), 1);
    assert_eq!(ms[0].rects.len(), 2, "a box on each line");
}

#[test]
fn goes_to_a_match_found_elsewhere_once_its_page_is_read() {
    let mut t = PageText::default();
    line(&mut t, &["a", "b", "a"], 0.0);
    let mut f = PdfFind { pages: vec![Some(t.clone()), None], ..Default::default() };
    f.go_to("a", 1, 1);
    assert!(f.open);
    assert_eq!(f.arrive(), None, "page 2 isn't read yet");
    f.pages[1] = Some(t);
    f.search(0);
    assert_eq!(f.arrive().map(|t| t.0), Some(1));
    assert_eq!(f.current, Some(3), "the second match of page 2");
    assert_eq!(f.arrive(), None, "only once");

    f.go_to("a", 9, 0);
    assert_eq!(f.arrive(), None);
    assert_eq!(f.going_to, None, "the PDF changed and has no such page: given up");
}
