//! Images pasted or dropped into the editor: the file is copied into the
//! project (`figures/`, or the folder it already uses for pictures) and a
//! `figure` block that shows it is written for the editor to insert.

use std::path::{Path, PathBuf};

/// Pictures `\includegraphics` can show. (A dropped PDF is a paper for the
/// library, so it isn't one of them.)
const USABLE: &[&str] = &["png", "jpg", "jpeg", "eps"];
/// Pictures LaTeX can't show: the user is told to convert them.
const UNUSABLE: &[&str] = &["gif", "webp", "svg", "tif", "tiff", "bmp", "heic", "heif", "avif"];
/// Folders a project may keep its pictures in; the first is made if none exists.
const FOLDERS: &[&str] = &["figures", "figs", "images", "img", "graphics", "pictures"];

fn extension(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

/// A picture, whether or not LaTeX can show it.
pub fn is_image(path: &Path) -> bool {
    let ext = extension(path);
    USABLE.contains(&ext.as_str()) || UNUSABLE.contains(&ext.as_str())
}

/// The folder new pictures go in.
fn folder(root: &Path) -> PathBuf {
    FOLDERS.iter().map(|f| root.join(f)).find(|p| p.is_dir()).unwrap_or_else(|| root.join(FOLDERS[0]))
}

/// A file name without spaces, accents or characters special to LaTeX:
/// "Résultats (final).png" gives "resultats-final".
fn plain_stem(name: &str) -> String {
    let words = name.split(|c: char| !c.is_alphanumeric()).map(crate::bibtex::to_ascii_key_part);
    let stem = words.filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-");
    if stem.is_empty() { "image".into() } else { stem }
}

/// Write `data` as `stem.ext` in the pictures folder, or `stem-2.ext`… when
/// another picture has that name. The same picture isn't stored twice.
/// Returns its path in the project, with `/`.
fn store(root: &Path, stem: &str, ext: &str, data: &[u8]) -> Result<String, String> {
    let dir = folder(root);
    let mut n = 1;
    let path = loop {
        let path = dir.join(if n == 1 { format!("{stem}.{ext}") } else { format!("{stem}-{n}.{ext}") });
        if path.symlink_metadata().is_err() {
            crate::fsutil::write_atomic(&path, data).map_err(|e| format!("Couldn't save {}: {e}", path.display()))?;
            log::info!("saved a picture as {}", path.display());
            break path;
        }
        if std::fs::read(&path).is_ok_and(|old| old == data) {
            break path;
        }
        n += 1;
    };
    crate::fsutil::relative_to(&path, root).ok_or_else(|| format!("{} is outside the project", path.display()))
}

/// Copy the picture `src` into the project. One already in it stays where it
/// is, unless LaTeX would trip over its name.
pub fn import(root: &Path, src: &Path) -> Result<String, String> {
    let name = src.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let ext = extension(src);
    if !USABLE.contains(&ext.as_str()) {
        return Err(format!("LaTeX can't show {name}. Save it as PNG or JPEG, then add it again."));
    }
    let canon = |p: &Path| crate::fsutil::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    if src.is_file()
        && let Some(rel) = crate::fsutil::relative_to(&canon(src), &canon(root))
        && rel.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.'))
    {
        return Ok(rel);
    }
    let data = std::fs::read(src).map_err(|e| format!("Couldn't read {name}: {e}"))?;
    let stem = src.file_stem().unwrap_or_default().to_string_lossy();
    store(root, &plain_stem(&stem), &ext, &data)
}

/// Save a picture from the clipboard, which has no name, as a PNG.
pub fn save_pasted(root: &Path, image: &egui::ColorImage) -> Result<String, String> {
    let data = png(image).map_err(|e| format!("Couldn't save the pasted image: {e}"))?;
    store(root, "pasted-image", "png", &data)
}

fn png(image: &egui::ColorImage) -> Result<Vec<u8>, png::EncodingError> {
    let opaque = image.pixels().iter().all(|c| c.is_opaque());
    let channels = if opaque { 3 } else { 4 };
    let mut pixels = Vec::with_capacity(image.pixels().len() * channels);
    for c in image.pixels() {
        pixels.extend_from_slice(&c.to_srgba_unmultiplied()[..channels]);
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, image.width() as u32, image.height() as u32);
    encoder.set_color(if opaque { png::ColorType::Rgb } else { png::ColorType::Rgba });
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&pixels)?;
    writer.finish()?;
    Ok(out)
}

/// A label for the picture at `rel` that `taken` doesn't have yet.
fn label_for(rel: &str, taken: &dyn Fn(&str) -> bool) -> String {
    let stem = plain_stem(&Path::new(rel).file_stem().unwrap_or_default().to_string_lossy());
    let free = |s: &String| !taken(&format!("fig:{s}"));
    std::iter::once(stem.clone()).chain((2..).map(|n| format!("{stem}-{n}"))).find(free).expect("a free label")
}

/// The snippet that shows the pictures `rels`: a `figure` for each, with the
/// caption and the label as places to fill in, or only the
/// `\includegraphics` lines when the cursor is `in_figure` already.
pub fn snippet_body(rels: &[String], in_figure: bool, taken: &dyn Fn(&str) -> bool) -> String {
    if in_figure {
        return rels.iter().map(|r| format!("\\includegraphics[width=0.8\\linewidth]{{{r}}}")).collect::<Vec<_>>().join("\n");
    }
    let mut labels: Vec<String> = Vec::new();
    let mut blocks = Vec::new();
    // Snippets have nine places; figures after the fourth are plain text.
    let place = |n: usize, text: &str| if n <= 9 { format!("${{{n}:{text}}}") } else { text.to_string() };
    for (i, rel) in rels.iter().enumerate() {
        let label = label_for(rel, &|l| taken(l) || labels.iter().any(|x| x == l));
        blocks.push(format!(
            "\\begin{{figure}}[htbp]\n  \\centering\n  \\includegraphics[width=0.8\\linewidth]{{{rel}}}\n  \\caption{{{}}}\n  \\label{{fig:{}}}\n\\end{{figure}}",
            place(2 * i + 1, "Caption"),
            place(2 * i + 2, &label),
        ));
        labels.push(format!("fig:{label}"));
    }
    blocks.join("\n\n")
}

#[cfg(test)]
mod tests;
