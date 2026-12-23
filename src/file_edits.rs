//! One change made to several project files at once (search and replace),
//! which can be undone as a whole. A file open in the editor changes in its
//! tab, so its unsaved edits stay and ⌘Z works there too; the others change
//! on disk.

use crate::editor::Editor;
use std::path::PathBuf;

/// A file's whole text, before and after.
#[derive(Clone, Debug, PartialEq)]
pub struct FileEdit {
    pub path: PathBuf,
    pub before: String,
    pub after: String,
}

#[derive(Debug, Default)]
pub struct Outcome {
    /// The files that changed.
    pub done: Vec<FileEdit>,
    /// The files left as they were, each with the reason.
    pub failed: Vec<String>,
}

/// Make the edits. A file whose text isn't `before` any more is left alone:
/// it changed since the edit was worked out.
pub fn apply(editor: &mut Editor, edits: Vec<FileEdit>) -> Outcome {
    let mut out = Outcome::default();
    for e in edits {
        match swap(editor, &e, &e.before, &e.after) {
            Ok(()) => out.done.push(e),
            Err(why) => out.failed.push(why),
        }
    }
    out
}

/// Take the edits back, except in files changed again since.
pub fn undo(editor: &mut Editor, edits: &[FileEdit]) -> Outcome {
    let mut out = Outcome::default();
    for e in edits {
        match swap(editor, e, &e.after, &e.before) {
            Ok(()) => out.done.push(e.clone()),
            Err(why) => out.failed.push(why),
        }
    }
    out
}

fn swap(editor: &mut Editor, edit: &FileEdit, from: &str, to: &str) -> Result<(), String> {
    let name = edit.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let open = editor.find_doc(&edit.path);
    let now = match open {
        Some(i) => editor.docs[i].text.clone(),
        None => std::fs::read_to_string(&edit.path).map_err(|e| format!("{name}: {e}"))?,
    };
    // The file may have been opened or closed in between, and the editor
    // turns Windows line ends into plain ones.
    let plain = |s: &str| s.replace("\r\n", "\n");
    if plain(&now) == plain(to) {
        return Ok(()); // already so (undone in its tab, say)
    }
    if plain(&now) != plain(from) {
        return Err(format!("{name} has changed since, so it was left as it is"));
    }
    match open {
        Some(i) => editor.set_text(i, plain(to)),
        None => {
            crate::fsutil::write_atomic(&edit.path, to.as_bytes()).map_err(|e| format!("{name}: {e}"))?;
            log::info!("changed {}", edit.path.display());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(path: PathBuf, before: &str, after: &str) -> FileEdit {
        FileEdit { path, before: before.into(), after: after.into() }
    }

    #[test]
    fn open_files_change_in_their_tab_and_others_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.tex"), dir.path().join("b.tex"));
        std::fs::write(&a, "one\r\ntwo\r\n").unwrap();
        std::fs::write(&b, "one\r\ntwo\r\n").unwrap();
        let mut ed = Editor::new(14.0, true, true);
        ed.open(&a, "a.tex".into()).unwrap();
        let edits = vec![edit(a.clone(), "one\ntwo\n", "1\ntwo\n"), edit(b.clone(), "one\r\ntwo\r\n", "1\r\ntwo\r\n")];
        let out = apply(&mut ed, edits);
        assert!(out.failed.is_empty(), "{:?}", out.failed);
        assert_eq!(ed.docs[0].text, "1\ntwo\n");
        assert!(ed.docs[0].dirty);
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "one\r\ntwo\r\n", "saved with the tab, not before");
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "1\r\ntwo\r\n", "line ends kept");

        // Undone after b was opened too.
        ed.open(&b, "b.tex".into()).unwrap();
        let out = undo(&mut ed, &out.done);
        assert_eq!(out.done.len(), 2, "{:?}", out.failed);
        assert_eq!((ed.docs[0].text.as_str(), ed.docs[1].text.as_str()), ("one\ntwo\n", "one\ntwo\n"));
    }

    #[test]
    fn a_file_changed_in_between_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b, gone) = (dir.path().join("a.tex"), dir.path().join("b.tex"), dir.path().join("gone.tex"));
        std::fs::write(&a, "newer").unwrap();
        std::fs::write(&b, "old").unwrap();
        let mut ed = Editor::new(14.0, true, true);
        let out = apply(&mut ed, vec![edit(a.clone(), "old", "x"), edit(b.clone(), "old", "x"), edit(gone, "old", "x")]);
        assert_eq!((out.done.len(), out.failed.len()), (1, 2));
        assert!(out.failed[0].contains("a.tex has changed"), "{:?}", out.failed);
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "newer");
        std::fs::write(&b, "x, then more").unwrap();
        let back = undo(&mut ed, &out.done);
        assert!(back.done.is_empty() && back.failed.len() == 1);
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "x, then more");
    }
}
