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
    /// Panels slide in and out, and menus fade (quickly); off: nothing moves.
    pub animations: bool,
    pub word_wrap: bool,
    pub show_line_numbers: bool,
    /// Typing past the editor's width starts a new line (a real line break).
    pub hard_wrap: bool,
    /// Tab inserts spaces (`indent_spaces` of them) instead of a tab.
    pub indent_with_spaces: bool,
    pub indent_spaces: u8,
    /// Vertical lines at each level of indentation in the editor.
    pub indent_guides: bool,
    /// Shortcuts the user changed: command id → bindings ("Cmd+Shift+G").
    /// Commands not listed use their defaults.
    pub keybindings: std::collections::BTreeMap<String, Vec<String>>,
    /// OpenRouter key and model for the AI features.
    pub ai: crate::ai::AiSettings,
    /// Tools left out of the sidebar (ids from [`SIDEBAR_TOOLS`]). Their
    /// shortcuts still work.
    pub hidden_tools: Vec<String>,
    /// Ask before deleting a paper (and moving its PDF to the Trash).
    pub confirm_paper_delete: bool,
}

/// Sidebar tools that can be hidden: id, name. Write and Settings always show.
pub const SIDEBAR_TOOLS: [(&str, &str); 4] = [("library", "Library"), ("grapher", "Function grapher"), ("git", "Source control"), ("whiteboard", "Whiteboard")];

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
            animations: true,
            word_wrap: true,
            show_line_numbers: true,
            hard_wrap: false,
            indent_with_spaces: false,
            // As in the environments the editor completes.
            indent_spaces: 2,
            indent_guides: true,
            keybindings: Default::default(),
            ai: Default::default(),
            hidden_tools: Vec::new(),
            confirm_paper_delete: true,
        }
    }
}

impl AppConfig {
    /// Plain read and write, for tests: the app goes through [`ConfigFile`],
    /// which never loses what it didn't change.
    #[cfg(test)]
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    #[cfg(test)]
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        crate::fsutil::write_atomic(path, json.as_bytes()).map_err(|e| e.to_string())
    }

    /// Is the sidebar tool `id` shown?
    pub fn shows_tool(&self, id: &str) -> bool {
        !self.hidden_tools.iter().any(|t| t == id)
    }

    pub fn set_tool_shown(&mut self, id: &str, shown: bool) {
        self.hidden_tools.retain(|t| t != id);
        if !shown {
            self.hidden_tools.push(id.to_string());
        }
    }

    /// Move `ws` to the front of the recent list (max 10 entries).
    pub fn push_recent(&mut self, ws: &Path) {
        self.recent_workspaces.retain(|p| p != ws);
        self.recent_workspaces.insert(0, ws.to_path_buf());
        self.recent_workspaces.truncate(10);
        self.last_workspace = Some(ws.to_path_buf());
    }
}

/// The preferences file as this run of the app knows it. Saving merges with
/// what is on disk, so nothing is lost that this run didn't change: settings
/// saved meanwhile by another copy of Spine, or settings of a newer version
/// this one doesn't know (an older version would drop them, the AI keys of a
/// provider it doesn't have, say). A file that can't be read is kept aside
/// instead of being overwritten.
pub struct ConfigFile {
    pub path: PathBuf,
    /// The file as last read or written.
    base: serde_json::Value,
}

impl ConfigFile {
    pub fn open(path: PathBuf) -> (Self, AppConfig) {
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => Some(t),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => {
                log::error!("could not read the preferences {}: {e}", path.display());
                None
            }
        };
        let parsed = text.as_deref().map(|t| {
            serde_json::from_str::<serde_json::Value>(t)
                .map_err(|e| e.to_string())
                .and_then(|v| serde_json::from_value::<AppConfig>(v.clone()).map(|c| (v, c)).map_err(|e| e.to_string()))
        });
        let (base, config) = match parsed {
            // Settings missing from the file count as their defaults.
            Some(Ok((v, c))) => (overlay(&v, serde_json::to_value(&c).unwrap_or_default()), c),
            Some(Err(e)) => {
                let aside = broken_path(&path);
                log::error!("could not read the preferences {}: {e}; kept as {}", path.display(), aside.display());
                let _ = std::fs::copy(&path, &aside);
                (serde_json::Value::Null, AppConfig::default())
            }
            None => (serde_json::Value::Null, AppConfig::default()),
        };
        (Self { path, base }, config)
    }

    /// Write `config`, keeping what changed on disk since it was read and
    /// this run didn't change; `config` picks those changes up.
    pub fn save(&mut self, config: &mut AppConfig) -> Result<(), String> {
        let ours = overlay(&self.base, serde_json::to_value(&*config).map_err(|e| e.to_string())?);
        // A setting missing on disk wasn't removed: a version that doesn't
        // know it (an older one) wrote the file.
        let disk = std::fs::read_to_string(&self.path).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).map(|d| overlay(&self.base, d));
        let merged = match disk {
            Some(disk) if disk != self.base && self.base.is_object() => crate::json_merge::merge(Some(&self.base), &ours, &disk),
            _ => ours,
        };
        if let Ok(c) = serde_json::from_value::<AppConfig>(merged.clone()) {
            *config = c;
        }
        let json = serde_json::to_string_pretty(&merged).map_err(|e| e.to_string())?;
        crate::fsutil::write_atomic(&self.path, json.as_bytes()).map_err(|e| e.to_string())?;
        self.base = merged;
        Ok(())
    }
}

/// Settings groups (objects inside the file) that are structs, whose unknown
/// fields are kept. Maps such as `keybindings` are not: a key gone from them
/// was removed.
const SETTINGS_GROUPS: [&str; 1] = ["ai"];

/// `ours` with the settings it doesn't know taken from `base`, so settings of
/// a newer version stay in the file.
fn overlay(base: &serde_json::Value, ours: serde_json::Value) -> serde_json::Value {
    fn keep_unknown(base: &serde_json::Value, ours: &mut serde_json::Value) {
        if let (Some(b), Some(o)) = (base.as_object(), ours.as_object_mut()) {
            for (k, v) in b {
                o.entry(k.clone()).or_insert_with(|| v.clone());
            }
        }
    }
    let mut ours = ours;
    keep_unknown(base, &mut ours);
    for group in SETTINGS_GROUPS {
        if let (Some(b), Some(o)) = (base.get(group), ours.get_mut(group)) {
            keep_unknown(b, o);
        }
    }
    ours
}

/// Where an unreadable preferences file is kept: `config.json.broken`, or
/// `config.json.broken-2`, … so an earlier one isn't replaced.
fn broken_path(path: &Path) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "config.json".into());
    let mut aside = path.with_file_name(format!("{name}.broken"));
    let mut n = 2;
    while aside.exists() {
        aside = path.with_file_name(format!("{name}.broken-{n}"));
        n += 1;
    }
    aside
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
    fn saving_keeps_what_others_wrote() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let write = |v: serde_json::Value| std::fs::write(&path, v.to_string()).unwrap();
        let read = || serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(&path).unwrap()).unwrap();
        // Written by a newer version: a setting and an AI key this one doesn't know.
        write(serde_json::json!({
            "tour_seen": true, "future_setting": 7, "keybindings": {"compile": ["Cmd+K"]},
            "ai": {"api_key": "sk-or-v1-a", "model": "openrouter/free", "mistral_key": "m-1"}
        }));
        let (mut file, mut cfg) = ConfigFile::open(path.clone());
        assert!(cfg.tour_seen && cfg.ai.api_key == "sk-or-v1-a");

        // Meanwhile another copy of Spine adds a Groq key.
        let mut other = read();
        other["ai"]["groq_key"] = "gsk_b".into();
        write(other);

        // This copy changes the theme and resets a shortcut.
        cfg.theme = crate::theme::ThemeChoice::Dark;
        cfg.keybindings.clear();
        file.save(&mut cfg).unwrap();
        let v = read();
        assert_eq!(v["theme"], "Dark");
        assert_eq!((v["ai"]["api_key"].as_str(), v["ai"]["groq_key"].as_str()), (Some("sk-or-v1-a"), Some("gsk_b")), "both keys kept");
        assert_eq!(cfg.ai.groq_key, "gsk_b", "and this copy knows the new key now");
        assert_eq!((v["future_setting"].as_i64(), v["ai"]["mistral_key"].as_str()), (Some(7), Some("m-1")), "a newer version's settings stay");
        assert_eq!(v["keybindings"], serde_json::json!({}), "a reset shortcut stays reset");

        // An older version, which has no Groq, saves without the Groq key.
        let mut older = read();
        older["ai"].as_object_mut().unwrap().remove("groq_key");
        older["ai"]["model"] = "z-ai/glm-5.3:free".into();
        write(older);
        cfg.word_wrap = !cfg.word_wrap;
        file.save(&mut cfg).unwrap();
        let v = read();
        assert_eq!((v["ai"]["groq_key"].as_str(), v["ai"]["model"].as_str()), (Some("gsk_b"), Some("z-ai/glm-5.3:free")), "its change kept, the Groq key too");

        // When both changed the same setting, this copy wins.
        let mut other = read();
        other["vim_mode"] = true.into();
        other["ai"]["api_key"] = "sk-or-v1-other".into();
        write(other);
        cfg.ai.api_key = "sk-or-v1-mine".into();
        file.save(&mut cfg).unwrap();
        assert_eq!((read()["ai"]["api_key"].as_str(), cfg.vim_mode), (Some("sk-or-v1-mine"), true));
    }

    #[test]
    fn an_unreadable_file_is_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(&path, r#"{"ai": {"api_key": "sk-or-v1-a"}, "theme": 3"#).unwrap();
        let (mut file, mut cfg) = ConfigFile::open(path.clone());
        assert_eq!(cfg, AppConfig::default());
        let aside = dir.path().join("config.json.broken");
        assert!(std::fs::read_to_string(&aside).unwrap().contains("sk-or-v1-a"), "the key can still be found");
        file.save(&mut cfg).unwrap();
        assert!(aside.exists());
        // Valid JSON of the wrong shape is kept aside too, under a new name.
        std::fs::write(&path, r#"{"theme": 3}"#).unwrap();
        let _ = ConfigFile::open(path.clone());
        assert!(dir.path().join("config.json.broken-2").exists());
        // A missing file is just the defaults.
        let (_, cfg) = ConfigFile::open(dir.path().join("none.json"));
        assert_eq!(cfg, AppConfig::default());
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
