//! The library's files: backups, dates, and PDFs imported into the papers
//! folder under their citation key.

use super::*;

pub(super) fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".bak");
    path.with_file_name(name)
}

pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Format unix seconds as `YYYY-MM-DD` (UTC).
pub fn format_date(secs: u64) -> String {
    // Howard Hinnant's civil_from_days.
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

/// A first guess at a paper's title from its file name: "attention_is-all.pdf"
/// gives "attention is all".
pub fn title_from_file_name(path: &Path) -> String {
    let stem = path.file_stem().map(|s| s.to_string_lossy().replace(['_', '-'], " ")).unwrap_or_default();
    let title = stem.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() { "Untitled".into() } else { title }
}

/// A safe file name for an attached PDF, based on the citation key.
pub fn pdf_file_name(key: &str) -> String {
    let base: String = key
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let base = if base.is_empty() { "paper".to_string() } else { base };
    format!("{base}.pdf")
}

/// Copy a PDF into the papers folder (named after the citation key) and
/// return its path relative to the workspace root. A file already inside the
/// papers folder is used in place.
pub fn import_pdf(root: &Path, papers_dir: &Path, key: &str, src: &Path) -> Result<String, String> {
    let src_norm = crate::fsutil::canonicalize(src).unwrap_or_else(|_| src.to_path_buf());
    let papers_norm = crate::fsutil::canonicalize(papers_dir).unwrap_or_else(|_| papers_dir.to_path_buf());
    let root_norm = crate::fsutil::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    if src_norm.starts_with(&papers_norm) {
        return crate::fsutil::relative_to(&src_norm, &root_norm).ok_or_else(|| "bad path".to_string());
    }
    std::fs::create_dir_all(papers_dir).map_err(|e| format!("{}: {e}", papers_dir.display()))?;
    let name = pdf_file_name(key);
    let stem = name.trim_end_matches(".pdf").to_string();
    let mut dest = papers_dir.join(&name);
    let mut n = 2;
    while dest.exists() {
        dest = papers_dir.join(format!("{stem}-{n}.pdf"));
        n += 1;
    }
    log::info!("import PDF {} as {}", src.display(), dest.display());
    std::fs::copy(src, &dest).map_err(|e| format!("copying {}: {e}", src.display()))?;
    // Compare canonical paths: on macOS /var is a symlink to /private/var.
    let dest_norm = crate::fsutil::canonicalize(&dest).unwrap_or(dest);
    crate::fsutil::relative_to(&dest_norm, &root_norm).ok_or_else(|| format!("{} is outside the workspace", dest_norm.display()))
}
