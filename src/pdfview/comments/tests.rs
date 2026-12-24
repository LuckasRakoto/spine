use super::*;

/// Two pages made by hand, with comments as other apps save them. On the
/// first: a note at 72, 72 with two replies (one to the other) and a status,
/// a two-line highlight below it, a highlight without a comment, and a link.
/// On the second: a text box in UTF-16 and a hidden note.
pub fn commented_pdf() -> Vec<u8> {
    let page = |annots: &str| format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Annots [{annots}] >>");
    let annot = |subtype: &str, rect: &str, more: &str| format!("<< /Type /Annot /Subtype /{subtype} /Rect [{rect}] {more} >>");
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>".to_string(),
        page("8 0 R 9 0 R 7 0 R 6 0 R 5 0 R 10 0 R 11 0 R 14 0 R"),
        page("12 0 R 13 0 R"),
        annot("Text", "72 700 92 720", "/T (Dr. Reed) /Contents (Is this claim\\rsupported?) /C [1 0 0] /CreationDate (D:20260314153000+01'00')"),
        // Acrobat hides replies: they only show in the comment's window.
        annot("Text", "72 700 92 720", "/F 30 /IRT 5 0 R /T (Sam) /Contents (Yes, see \\2052.) /CreationDate (D:20260315090000Z)"),
        annot("Text", "72 700 92 720", "/F 30 /IRT 6 0 R /T (Dr. Reed) /Contents (Good.) /CreationDate (D:20260316090000Z)"),
        annot("Text", "72 700 92 720", "/F 30 /IRT 5 0 R /StateModel (Review) /State (Accepted) /Contents (Accepted set by Sam)"),
        annot("Highlight", "72 600 300 640", "/T (Dr. Reed) /Contents (Rephrase) /C [0 1 0] /QuadPoints [200 640 300 640 200 622 300 622 72 618 150 618 72 600 150 600]"),
        annot("Highlight", "72 500 300 520", "/T (Dr. Reed)"),
        annot("Link", "72 400 300 420", "/Contents (A link)"),
        annot("FreeText", "72 700 200 720", "/Contents <FEFF00E9007400E9>"),
        annot("Text", "72 600 92 620", "/F 2 /Contents (Hidden)"),
        // A broken file: a reply to itself.
        annot("Text", "400 100 400 100", "/IRT 14 0 R /Contents (Loop)"),
    ];
    let mut out = String::from("%PDF-1.7\n");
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

#[test]
fn reads_comments_with_their_replies() {
    let comments = read_comments(&Pdf::new(commented_pdf()).unwrap());
    let texts: Vec<_> = comments.iter().map(|c| (c.page, c.kind, c.remark.text.as_str())).collect();
    assert_eq!(texts, [(0, "Note", "Is this claim\nsupported?"), (0, "Highlight", "Rephrase"), (0, "Note", "Loop"), (1, "Text box", "été")]);

    let note = &comments[0];
    assert_eq!((note.remark.author.as_str(), note.remark.date.as_str(), note.color), ("Dr. Reed", "2026-03-14", [255, 0, 0]));
    let replies: Vec<_> = note.replies.iter().map(|r| (r.author.as_str(), r.text.as_str())).collect();
    assert_eq!(replies, [("Sam", "Yes, see –2."), ("Dr. Reed", "Good.")], "in order, without the status");
    assert_eq!(note.boxes, [[72.0, 72.0, 92.0, 92.0]]);

    let highlight = &comments[1];
    assert_eq!(highlight.boxes, [[200.0, 152.0, 300.0, 170.0], [72.0, 174.0, 150.0, 192.0]]);
    assert!(highlight.hit(210.0, 160.0) && !highlight.hit(80.0, 160.0), "only over its lines");
    assert_eq!(comments[2].boxes, [[400.0, 692.0, 418.0, 710.0]], "a note without a size can still be clicked");
}

#[test]
fn reads_the_encodings_and_dates_of_pdf() {
    assert_eq!(text::decode(b"\xFF\xFEa\0b\0"), "ab");
    assert_eq!(text::decode("\u{FEFF}naïve".as_bytes()), "naïve");
    assert_eq!(text::decode(b"\x8Dcaf\xE9\x8E \xA0\r\n5"), "“café” €\n5");
    assert_eq!(text::day("D:20260102"), Some("2026-01-02".into()));
    assert_eq!(text::day("20260102101112Z"), Some("2026-01-02".into()));
    assert_eq!((text::day("D:2026"), text::day("yesterday"), text::day("Mär 2026 x")), (None, None, None));
}
