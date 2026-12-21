//! Finding the TeX tools: the folders TeX distributions install to on each
//! system, and the programs found there.

use super::*;

#[cfg(windows)]
pub(super) const EXE_SUFFIX: &str = ".exe";

#[cfg(not(windows))]
pub(super) const EXE_SUFFIX: &str = "";

#[cfg(windows)]
pub(super) const PATH_SEP: &str = ";";

#[cfg(not(windows))]
pub(super) const PATH_SEP: &str = ":";

/// Directories that may hold TeX binaries, most specific first.
pub fn candidate_bin_dirs(custom: Option<&Path>, exe_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(c) = custom {
        dirs.push(c.to_path_buf());
    }
    // Portable layouts: <app>/tex/bin[/<platform>], also for a macOS bundle
    // (Contents/MacOS/../Resources and the folder that contains the .app).
    if let Some(exe_dir) = exe_dir {
        let mut bases = vec![exe_dir.to_path_buf()];
        let mut cur = exe_dir;
        for _ in 0..3 {
            if let Some(p) = cur.parent() {
                bases.push(p.to_path_buf());
                cur = p;
            }
        }
        if let Some(contents) = exe_dir.parent() {
            bases.insert(1, contents.join("Resources"));
        }
        for base in bases {
            for sub in ["tex/bin", "texlive/bin", "tinytex/bin", "TinyTeX/bin", "tectonic"] {
                let d = base.join(sub);
                push_with_platform_subdirs(&mut dirs, &d);
            }
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    // GUI apps on macOS don't get the shell PATH: add well-known locations.
    let home = dirs::home_dir();
    #[cfg(target_os = "macos")]
    {
        dirs.push("/Library/TeX/texbin".into());
        dirs.push("/opt/homebrew/bin".into());
        dirs.push("/usr/local/bin".into());
        if let Some(h) = &home {
            push_with_platform_subdirs(&mut dirs, &h.join("Library/TinyTeX/bin"));
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        dirs.push("/usr/bin".into());
        dirs.push("/usr/local/bin".into());
        if let Some(h) = &home {
            push_with_platform_subdirs(&mut dirs, &h.join(".TinyTeX/bin"));
        }
    }
    #[cfg(windows)]
    {
        if let Some(local) = dirs::data_local_dir() {
            dirs.push(local.join("Programs/MiKTeX/miktex/bin/x64"));
        }
        dirs.push("C:/Program Files/MiKTeX/miktex/bin/x64".into());
        if let Some(appdata) = dirs::data_dir() {
            push_with_platform_subdirs(&mut dirs, &appdata.join("TinyTeX/bin"));
        }
        push_texlive_years(&mut dirs, Path::new("C:/texlive"));
    }
    #[cfg(unix)]
    push_texlive_years(&mut dirs, Path::new("/usr/local/texlive"));
    let _ = &home;
    let mut seen = std::collections::HashSet::new();
    dirs.retain(|d| seen.insert(d.clone()));
    dirs
}

/// Add `dir` and each `dir/<platform>` subdirectory (TeX Live layout).
pub(super) fn push_with_platform_subdirs(dirs: &mut Vec<PathBuf>, dir: &Path) {
    dirs.push(dir.to_path_buf());
    if let Ok(rd) = std::fs::read_dir(dir) {
        let mut subs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        subs.sort();
        dirs.extend(subs);
    }
}

/// `/usr/local/texlive/<year>/bin/<platform>`, newest year first.
pub(super) fn push_texlive_years(dirs: &mut Vec<PathBuf>, base: &Path) {
    if let Ok(rd) = std::fs::read_dir(base) {
        let mut years: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.join("bin").is_dir()).collect();
        years.sort();
        for y in years.into_iter().rev() {
            push_with_platform_subdirs(dirs, &y.join("bin"));
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Toolchain {
    pub dirs: Vec<PathBuf>,
}

impl Toolchain {
    pub fn discover(custom: Option<&Path>) -> Self {
        let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
        Self { dirs: candidate_bin_dirs(custom, exe_dir.as_deref()) }
    }

    pub fn find(&self, program: &str) -> Option<PathBuf> {
        let name = format!("{program}{EXE_SUFFIX}");
        self.dirs.iter().map(|d| d.join(&name)).find(|p| is_executable(p))
    }
}

pub(super) fn is_executable(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        p.metadata().map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        p.is_file()
    }
}
