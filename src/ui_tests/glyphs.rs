//! Checks that the bundled fonts can draw the app's text.

use std::path::PathBuf;

/// Every non-ASCII character in UI strings must be drawable by the bundled
/// fonts (we ship no system font dependency, so this is checked statically).
#[test]
fn all_ui_glyphs_are_in_bundled_fonts() {
    let src_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut chars = std::collections::BTreeSet::new();
    // Modules split into folders (src/git/parse.rs) count too.
    let mut files = Vec::new();
    let mut dirs = vec![src_dir];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() { dirs.push(path) } else { files.push(path) }
        }
    }
    for path in files {
        // Text tables for TeX accents / transliteration are data, not UI.
        if path.file_name().is_some_and(|n| n == "bibtex.rs" || n == "ui_tests.rs") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        for line in text.lines().filter(|l| !l.trim_start().starts_with("//")) {
            chars.extend(line.chars().filter(|c| !c.is_ascii()));
        }
    }
    let ctx = egui::Context::default();
    crate::theme::install_fonts(&ctx);
    let mut missing: Vec<char> = Vec::new();
    let mut out = ctx.run_ui(Default::default(), |ui| {
        missing = ui.ctx().fonts_mut(|f| {
            chars
                .iter()
                .copied()
                .filter(|c| !f.has_glyph(&egui::FontId::proportional(14.0), *c))
                .collect()
        });
    });
    out.textures_delta.clear();
    assert!(missing.is_empty(), "glyphs missing from bundled fonts: {missing:?}");
}
