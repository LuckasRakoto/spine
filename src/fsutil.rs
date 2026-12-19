//! Small filesystem helpers.

use std::io::Write;
use std::path::{Component, Path, PathBuf};

/// Write a file atomically: write to a temporary sibling then rename over the
/// target, so a crash never leaves a half-written library or document.
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    let mut tmp_name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    tmp_name.push(".tmp~");
    let tmp = path.with_file_name(tmp_name);
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

/// Lexically normalise a path (resolve `.` and `..`) without touching the disk.
pub fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// `path` relative to `base` if it is inside it, using `/` separators.
pub fn relative_to(path: &Path, base: &Path) -> Option<String> {
    let p = normalize(path);
    let b = normalize(base);
    let rel = p.strip_prefix(&b).ok()?;
    Some(rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"))
}

/// `std::fs::canonicalize` without the `\\?\` prefix Windows adds to the
/// result: git, TeX and people reading the path don't understand it.
pub fn canonicalize(path: &Path) -> std::io::Result<PathBuf> {
    let canon = std::fs::canonicalize(path)?;
    #[cfg(windows)]
    if let Some(rest) = canon.to_str().and_then(|s| s.strip_prefix(r"\\?\"))
        && !rest.starts_with(r"UNC\")
    {
        return Ok(PathBuf::from(rest));
    }
    Ok(canon)
}

/// Open a file or folder with the operating system's default application.
pub fn open_external(path: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    let mut cmd = std::process::Command::new("open");
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", ""]);
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = std::process::Command::new("xdg-open");
    log::debug!("open with the system: {}", path.display());
    cmd.arg(path).spawn().map(|_| ()).inspect_err(|e| log::warn!("could not open {} with the system: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_creates_parents_and_replaces() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a/b/file.txt");
        write_atomic(&p, b"one").unwrap();
        write_atomic(&p, b"two").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "two");
        let leftovers: Vec<_> = std::fs::read_dir(p.parent().unwrap()).unwrap().collect();
        assert_eq!(leftovers.len(), 1, "temporary file must be renamed away");
    }

    #[test]
    fn normalize_paths() {
        assert_eq!(normalize(Path::new("/a/./b/../c")), PathBuf::from("/a/c"));
        assert_eq!(normalize(Path::new("./x/y/..")), PathBuf::from("x"));
    }

    #[test]
    fn relative_paths() {
        assert_eq!(relative_to(Path::new("/w/ch/./intro.tex"), Path::new("/w")).as_deref(), Some("ch/intro.tex"));
        assert_eq!(relative_to(Path::new("/other/x.tex"), Path::new("/w")), None);
    }
}
