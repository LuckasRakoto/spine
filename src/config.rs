//! Global app preferences (theme, fonts, recent workspaces).
//!
//! Portable mode: if a `spine-data` folder or a `portable.txt` file
//! sits next to the executable (or next to the macOS `.app`), preferences are
//! stored there instead of the user's config directory, so the app can run
//! from a USB stick without leaving anything behind.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const PORTABLE_DIR: &str = "spine-data";
/// Names used before the app was called Spine.
const LEGACY_PORTABLE_DIR: &str = "thesis-studio-data";
const LEGACY_CONFIG_DIR: &str = "thesis-studio";
pub const PORTABLE_MARKER: &str = "portable.txt";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub recent_workspaces: Vec<PathBuf>,
    pub last_workspace: Option<PathBuf>,
    pub theme: crate::theme::ThemeChoice,
    /// The guided tour was finished or skipped.
    pub tour_seen: bool,
    /// Vim keybindings in the editor.
    pub vim_mode: bool,
    /// ⌘S (and :w) also compiles.
    pub compile_on_save: bool,
    /// Save edited files after this many seconds without typing (0 = off).
    pub autosave_secs: u32,
    pub editor_font_size: f32,
    pub ui_zoom: f32,
    pub word_wrap: bool,
    pub show_line_numbers: bool,
    /// Typing past the editor's width starts a new line (a real line break).
    pub hard_wrap: bool,
    /// Shortcuts the user changed: command id → bindings ("Cmd+Shift+G").
    /// Commands not listed use their defaults.
    pub keybindings: std::collections::BTreeMap<String, Vec<String>>,
    /// OpenRouter key and model for the AI features.
    pub ai: crate::ai::AiSettings,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            recent_workspaces: Vec::new(),
            last_workspace: None,
            theme: crate::theme::ThemeChoice::System,
            tour_seen: false,
            vim_mode: false,
            compile_on_save: true,
            autosave_secs: 30,
            editor_font_size: 14.0,
            ui_zoom: 1.0,
            word_wrap: true,
            show_line_numbers: true,
            hard_wrap: false,
            keybindings: Default::default(),
            ai: Default::default(),
        }
    }
}

impl AppConfig {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        crate::fsutil::write_atomic(path, json.as_bytes()).map_err(|e| e.to_string())
    }

    /// Move `ws` to the front of the recent list (max 10 entries).
    pub fn push_recent(&mut self, ws: &Path) {
        self.recent_workspaces.retain(|p| p != ws);
        self.recent_workspaces.insert(0, ws.to_path_buf());
        self.recent_workspaces.truncate(10);
        self.last_workspace = Some(ws.to_path_buf());
    }
}

/// Folders that may hold the portable marker for an executable in `exe_dir`.
pub fn portable_bases(exe_dir: &Path) -> Vec<PathBuf> {
    let mut v = vec![exe_dir.to_path_buf()];
    // macOS: <dir>/Spine.app/Contents/MacOS/spine
    if exe_dir.ends_with("Contents/MacOS")
        && let Some(outside_app) = exe_dir.parent().and_then(Path::parent).and_then(Path::parent) {
            v.push(outside_app.to_path_buf());
        }
    v
}

pub fn portable_data_dir(exe_dir: &Path) -> Option<PathBuf> {
    let base = portable_bases(exe_dir)
        .into_iter()
        .find(|b| b.join(PORTABLE_DIR).is_dir() || b.join(LEGACY_PORTABLE_DIR).is_dir() || b.join(PORTABLE_MARKER).is_file())?;
    let new = base.join(PORTABLE_DIR);
    let old = base.join(LEGACY_PORTABLE_DIR);
    if !new.exists() && old.is_dir() && std::fs::rename(&old, &new).is_err() {
        return Some(old); // read-only stick: keep using the old folder
    }
    Some(new)
}

/// Copy preferences from the pre-Spine config folder the first time.
fn migrate_config_dir(old: &Path, new: &Path) {
    if new.join("config.json").exists() || !old.join("config.json").is_file() {
        return;
    }
    if std::fs::create_dir_all(new).is_ok() {
        let _ = std::fs::copy(old.join("config.json"), new.join("config.json"));
    }
}

/// Remember which config file this run uses, for Settings > Help.
pub fn set_active_path(ctx: &egui::Context, path: &Path) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("spine-config-path"), path.to_path_buf()));
}

pub fn active_path(ctx: &egui::Context) -> PathBuf {
    ctx.data(|d| d.get_temp(egui::Id::unique("spine-config-path"))).unwrap_or_else(config_path)
}

/// Where `config.json` lives.
pub fn config_path() -> PathBuf {
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    let dir = exe_dir
        .as_deref()
        .and_then(portable_data_dir)
        .or_else(|| {
            dirs::config_dir().map(|d| {
                migrate_config_dir(&d.join(LEGACY_CONFIG_DIR), &d.join("spine"));
                d.join("spine")
            })
        })
        .unwrap_or_else(|| PathBuf::from(PORTABLE_DIR));
    dir.join("config.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_detection() {
        let dir = tempfile::tempdir().unwrap();
        let exe_dir = dir.path().join("bin");
        std::fs::create_dir_all(&exe_dir).unwrap();
        assert_eq!(portable_data_dir(&exe_dir), None);
        std::fs::write(exe_dir.join(PORTABLE_MARKER), "").unwrap();
        assert_eq!(portable_data_dir(&exe_dir), Some(exe_dir.join(PORTABLE_DIR)));
    }

    #[test]
    fn portable_detection_next_to_macos_bundle() {
        let dir = tempfile::tempdir().unwrap();
        let exe_dir = dir.path().join("Spine.app/Contents/MacOS");
        std::fs::create_dir_all(&exe_dir).unwrap();
        std::fs::create_dir_all(dir.path().join(PORTABLE_DIR)).unwrap();
        assert_eq!(portable_data_dir(&exe_dir), Some(dir.path().join(PORTABLE_DIR)));
    }

    #[test]
    fn old_names_are_migrated() {
        let dir = tempfile::tempdir().unwrap();
        // portable folder next to the app
        let exe_dir = dir.path().join("bin");
        std::fs::create_dir_all(exe_dir.join(LEGACY_PORTABLE_DIR)).unwrap();
        std::fs::write(exe_dir.join(LEGACY_PORTABLE_DIR).join("config.json"), "{}").unwrap();
        assert_eq!(portable_data_dir(&exe_dir), Some(exe_dir.join(PORTABLE_DIR)));
        assert!(exe_dir.join(PORTABLE_DIR).join("config.json").is_file());
        // user config folder: copied once, never over newer settings
        let old = dir.path().join("old");
        let new = dir.path().join("new");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("config.json"), "old").unwrap();
        migrate_config_dir(&old, &new);
        assert_eq!(std::fs::read_to_string(new.join("config.json")).unwrap(), "old");
        std::fs::write(new.join("config.json"), "newer").unwrap();
        migrate_config_dir(&old, &new);
        assert_eq!(std::fs::read_to_string(new.join("config.json")).unwrap(), "newer");
    }

    #[test]
    fn save_load_and_recent_list() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("cfg/config.json");
        let mut c = AppConfig::default();
        for i in 0..12 {
            c.push_recent(Path::new(&format!("/ws{i}")));
        }
        c.push_recent(Path::new("/ws5"));
        assert_eq!(c.recent_workspaces.len(), 10);
        assert_eq!(c.recent_workspaces[0], PathBuf::from("/ws5"));
        assert_eq!(c.recent_workspaces.iter().filter(|p| p.as_path() == Path::new("/ws5")).count(), 1);
        c.save(&p).unwrap();
        assert_eq!(AppConfig::load(&p), c);
        assert_eq!(AppConfig::load(&dir.path().join("none.json")), AppConfig::default());
    }
}
