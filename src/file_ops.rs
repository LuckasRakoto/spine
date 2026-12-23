//! File operations from the Files tree: rename, copy, move, duplicate,
//! new folder, delete (to the Trash) and show in Finder / Explorer.

use std::path::{Path, PathBuf};

/// A file or folder name the user typed: one name, no path.
pub fn check_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("Type a name.".into());
    }
    if name != name.trim() {
        return Err("A name can't start or end with a space.".into());
    }
    if name == "." || name == ".." || name.contains(['/', '\\']) {
        return Err("A name can't contain / or \\.".into());
    }
    if name.starts_with('.') {
        return Err("Names starting with a dot are hidden from the list.".into());
    }
    if name.contains([':', '*', '?', '"', '<', '>', '|']) || name.chars().any(char::is_control) {
        return Err("A name can't contain : * ? \" < > |.".into());
    }
    Ok(())
}

/// `dir/name`, or "name copy", "name copy 2"… if that's taken.
pub fn free_name(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if first.symlink_metadata().is_err() {
        return first;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    (1..)
        .map(|i| dir.join(if i == 1 { format!("{stem} copy{ext}") } else { format!("{stem} copy {i}{ext}") }))
        .find(|p| p.symlink_metadata().is_err())
        .expect("a free name")
}

fn name_of(p: &Path) -> Result<String, String> {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).ok_or_else(|| format!("{} has no name", p.display()))
}

/// `dir` is `src` or inside it (a folder can't go into itself).
fn is_within(dir: &Path, src: &Path) -> bool {
    let canon = |p: &Path| crate::fsutil::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    canon(dir).starts_with(canon(src))
}

fn copy_all(src: &Path, dest: &Path) -> std::io::Result<()> {
    if src.is_dir() {
        std::fs::create_dir(dest)?;
        for e in std::fs::read_dir(src)? {
            let e = e?;
            copy_all(&e.path(), &dest.join(e.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(src, dest).map(drop)
    }
}

/// Copy a file or folder into `dir`, renaming it if the name is taken.
pub fn copy_into(src: &Path, dir: &Path) -> Result<PathBuf, String> {
    if src.is_dir() && is_within(dir, src) {
        return Err("A folder can't be copied into itself.".into());
    }
    let dest = free_name(dir, &name_of(src)?);
    log::info!("copy {} to {}", src.display(), dest.display());
    copy_all(src, &dest).map_err(|e| {
        log::warn!("copy of {} failed: {e}", src.display());
        let _ = if dest.is_dir() { std::fs::remove_dir_all(&dest) } else { std::fs::remove_file(&dest) };
        format!("Couldn't copy {}: {e}", name_of(src).unwrap_or_default())
    })?;
    Ok(dest)
}

/// Move a file or folder into `dir`. Refuses to replace anything.
pub fn move_into(src: &Path, dir: &Path) -> Result<PathBuf, String> {
    let name = name_of(src)?;
    if src.parent() == Some(dir) {
        return Ok(src.to_path_buf());
    }
    if src.is_dir() && is_within(dir, src) {
        return Err("A folder can't be moved into itself.".into());
    }
    let dest = dir.join(&name);
    if dest.symlink_metadata().is_ok() {
        return Err(format!("There is already a {name} there."));
    }
    log::info!("move {} to {}", src.display(), dest.display());
    std::fs::rename(src, &dest).map_err(|e| format!("Couldn't move {name}: {e}"))?;
    Ok(dest)
}

/// Give a file or folder a new name in the same folder.
pub fn rename(src: &Path, new_name: &str) -> Result<PathBuf, String> {
    check_name(new_name)?;
    let old = name_of(src)?;
    let dest = src.with_file_name(new_name);
    if new_name == old {
        return Ok(dest);
    }
    // Only the case changes: on macOS and Windows that's the same file.
    let case_only = new_name.to_lowercase() == old.to_lowercase();
    if !case_only && dest.symlink_metadata().is_ok() {
        return Err(format!("There is already a {new_name} there."));
    }
    log::info!("rename {} to {new_name}", src.display());
    std::fs::rename(src, &dest).map_err(|e| format!("Couldn't rename {old}: {e}"))?;
    Ok(dest)
}

/// A copy next to the original ("name copy.tex").
pub fn duplicate(src: &Path) -> Result<PathBuf, String> {
    copy_into(src, src.parent().ok_or("No folder")?)
}

pub fn new_folder(dir: &Path, name: &str) -> Result<PathBuf, String> {
    check_name(name)?;
    let p = dir.join(name);
    if p.symlink_metadata().is_ok() {
        return Err(format!("There is already a {name} there."));
    }
    log::info!("new folder {}", p.display());
    std::fs::create_dir_all(&p).map_err(|e| format!("Couldn't create {name}: {e}"))?;
    Ok(p)
}

/// What the bin is called here.
pub fn trash_name() -> &'static str {
    if cfg!(windows) { "Recycle Bin" } else { "Trash" }
}

/// Move to the Trash / Recycle Bin, so it can be restored.
pub fn trash(path: &Path) -> Result<(), String> {
    #[allow(unused_mut)]
    let mut ctx = trash::TrashContext::default();
    #[cfg(target_os = "macos")]
    {
        // Without asking for permission to control Finder.
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        ctx.set_delete_method(DeleteMethod::NsFileManager);
    }
    log::info!("move {} to the {}", path.display(), trash_name());
    ctx.delete(path).map_err(|e| format!("Couldn't move {} to the {}: {e}", name_of(path).unwrap_or_default(), trash_name()))
}

/// Show the item selected in Finder / Explorer (its folder elsewhere).
pub fn reveal(path: &Path) -> Result<(), String> {
    let mut cmd;
    #[cfg(target_os = "macos")]
    {
        cmd = std::process::Command::new("open");
        cmd.arg("-R").arg(path);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd = std::process::Command::new("explorer");
        // Explorer wants the quotes around the path only.
        cmd.raw_arg(format!("/select,\"{}\"", path.display()));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        cmd = std::process::Command::new("xdg-open");
        cmd.arg(if path.is_dir() { path } else { path.parent().unwrap_or(path) });
    }
    cmd.spawn().map(drop).map_err(|e| e.to_string())
}

/// "Show in Finder" in the local dialect.
pub fn reveal_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "Show in Finder"
    } else if cfg!(windows) {
        "Show in Explorer"
    } else {
        "Show in file manager"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        for ok in ["intro.tex", "Chapter 1.tex", "notes", "ünïcode.bib"] {
            assert!(check_name(ok).is_ok(), "{ok}");
        }
        for bad in ["", " ", " a.tex", "a.tex ", ".", "..", "a/b.tex", r"a\b", ".hidden", "a:b", "what?"] {
            assert!(check_name(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn free_names_count_up() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        assert_eq!(free_name(dir, "a.tex"), dir.join("a.tex"));
        std::fs::write(dir.join("a.tex"), "").unwrap();
        assert_eq!(free_name(dir, "a.tex"), dir.join("a copy.tex"));
        std::fs::write(dir.join("a copy.tex"), "").unwrap();
        assert_eq!(free_name(dir, "a.tex"), dir.join("a copy 2.tex"));
        std::fs::create_dir(dir.join("figs")).unwrap();
        assert_eq!(free_name(dir, "figs"), dir.join("figs copy"));
        std::fs::write(dir.join(".latexmkrc"), "").unwrap();
        assert_eq!(free_name(dir, ".latexmkrc"), dir.join(".latexmkrc copy"));
    }

    #[test]
    fn copy_move_rename_duplicate() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        std::fs::create_dir_all(root.join("chapters/sub")).unwrap();
        std::fs::write(root.join("chapters/intro.tex"), "intro").unwrap();
        std::fs::write(root.join("chapters/sub/x.tex"), "x").unwrap();
        std::fs::write(root.join("main.tex"), "main").unwrap();

        // Copy a folder, with what's inside, next to itself.
        let c = copy_into(&root.join("chapters"), root).unwrap();
        assert_eq!(c, root.join("chapters copy"));
        assert_eq!(std::fs::read_to_string(c.join("sub/x.tex")).unwrap(), "x");
        assert!(copy_into(&root.join("chapters"), &root.join("chapters/sub")).unwrap_err().contains("itself"));

        // Move: into another folder; never over an existing file.
        let m = move_into(&root.join("main.tex"), &root.join("chapters")).unwrap();
        assert_eq!(m, root.join("chapters/main.tex"));
        assert!(!root.join("main.tex").exists());
        std::fs::write(root.join("intro.tex"), "other").unwrap();
        assert!(move_into(&root.join("intro.tex"), &root.join("chapters")).unwrap_err().contains("already"));
        assert_eq!(std::fs::read_to_string(root.join("chapters/intro.tex")).unwrap(), "intro");
        assert!(move_into(&root.join("chapters"), &root.join("chapters/sub")).unwrap_err().contains("itself"));
        assert_eq!(move_into(&m, &root.join("chapters")).unwrap(), m, "same folder: nothing to do");

        // Rename, including a change of case only.
        let r = rename(&root.join("chapters/intro.tex"), "Introduction.tex").unwrap();
        assert_eq!(std::fs::read_to_string(&r).unwrap(), "intro");
        let r = rename(&r, "introduction.tex").unwrap();
        assert!(std::fs::read_dir(root.join("chapters")).unwrap().any(|e| e.unwrap().file_name() == "introduction.tex"));
        assert!(rename(&r, "main.tex").unwrap_err().contains("already"));
        assert!(rename(&r, "a/b.tex").is_err());

        let dup = duplicate(&r).unwrap();
        assert_eq!(dup, root.join("chapters/introduction copy.tex"));
        assert_eq!(std::fs::read_to_string(dup).unwrap(), "intro");

        let f = new_folder(root, "figures").unwrap();
        assert!(f.is_dir());
        assert!(new_folder(root, "figures").is_err());
    }
}
