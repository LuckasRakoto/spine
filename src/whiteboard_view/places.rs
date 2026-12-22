//! Where you were on the whiteboards: the open board and each board's
//! scroll position and zoom. Kept next to the preferences, by project, and
//! not in `.spine/whiteboards.json`: that file is tracked by git, and
//! looking around a board isn't a change to it.

use crate::whiteboard::Whiteboards;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Place {
    pan: [f32; 2],
    zoom: f32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct ProjectPlaces {
    active: Option<u64>,
    /// By board id.
    boards: BTreeMap<u64, Place>,
}

type AllPlaces = BTreeMap<String, ProjectPlaces>;

/// The file the places are in, next to this run's `config.json`.
pub fn path(ctx: &egui::Context) -> PathBuf {
    crate::config::active_path(ctx).with_file_name("whiteboard-places.json")
}

/// Missing or unreadable: nothing remembered, which only costs the view.
fn read(file: &Path) -> AllPlaces {
    std::fs::read_to_string(file).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Put `boards` back where they were left in the project at `root`.
pub fn restore(file: &Path, root: &Path, boards: &mut Whiteboards) {
    if let Some(places) = read(file).remove(root.to_string_lossy().as_ref()) {
        boards.active = places.active.or(boards.active);
        for b in &mut boards.boards {
            if let Some(p) = places.boards.get(&b.id) {
                b.pan = p.pan;
                b.zoom = p.zoom;
            }
        }
    }
    if boards.active().is_none() {
        boards.active = boards.boards.first().map(|b| b.id);
    }
}

/// Remember where `boards` are; the other projects' places are kept.
pub fn save(file: &Path, root: &Path, boards: &Whiteboards) -> Result<(), String> {
    let mut all = read(file);
    let places = boards.boards.iter().map(|b| (b.id, Place { pan: b.pan, zoom: b.zoom })).collect();
    all.insert(root.to_string_lossy().into_owned(), ProjectPlaces { active: boards.active, boards: places });
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?;
    crate::fsutil::write_atomic(file, json.as_bytes()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_kept_by_project() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config/whiteboard-places.json");
        let mut wb = Whiteboards::default();
        let a = wb.create("A");
        let b = wb.create("B");
        wb.boards[0].pan = [-300.0, 12.5];
        wb.boards[0].zoom = 2.0;
        wb.active = Some(a);
        save(&file, Path::new("/one"), &wb).unwrap();
        wb.active = Some(b);
        save(&file, Path::new("/two"), &wb).unwrap();

        let mut fresh = Whiteboards::default();
        fresh.create("A");
        fresh.create("B");
        restore(&file, Path::new("/one"), &mut fresh);
        assert_eq!((fresh.active, fresh.boards[0].pan, fresh.boards[0].zoom), (Some(a), [-300.0, 12.5], 2.0));

        // The board that was open is gone (deleted in a pull): the first one.
        fresh.boards.remove(0);
        restore(&file, Path::new("/one"), &mut fresh);
        assert_eq!(fresh.active, Some(b));
        // An unreadable file is as good as none.
        std::fs::write(&file, "{broken").unwrap();
        restore(&file, Path::new("/one"), &mut fresh);
        assert_eq!(fresh.active, Some(b));
    }
}
