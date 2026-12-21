//! Keyboard and clipboard input for the editor's vim mode.

use std::time::Instant;

use egui::Key;

use super::{Document, EditorResponse, track, undo_redo};

/// Text on the system clipboard, for vim's p / P. egui only hands the
/// clipboard over on Ctrl+V, so it is read directly.
pub(super) fn read_clipboard() -> Option<String> {
    arboard::Clipboard::new().and_then(|mut c| c.get_text()).ok()
}

/// Take the keyboard input the vim layer handles out of this frame's
/// events. In insert mode only Escape is taken.
pub(super) fn take_vim_keys(ui: &egui::Ui, vim: &crate::vim::Vim) -> Vec<crate::vim::Key> {
    use crate::vim::{Key as V, Mode};
    let typing = vim.mode == Mode::Insert && vim.command.is_none();
    let mut keys = Vec::new();
    ui.input_mut(|i| {
        i.events.retain(|ev| match ev {
            egui::Event::Text(t) if !typing => {
                keys.extend(t.chars().map(V::Char));
                false
            }
            egui::Event::Paste(_) if !typing => false,
            egui::Event::Key { key, pressed, modifiers, .. } => {
                let ctrl_only = modifiers.ctrl && !modifiers.mac_cmd && !modifiers.alt;
                let plain = !modifiers.command && !modifiers.ctrl && !modifiers.alt;
                let esc = (*key == Key::Escape && plain) || (*key == Key::OpenBracket && ctrl_only);
                if typing {
                    if esc && *pressed {
                        keys.push(V::Esc);
                        return false;
                    }
                    return true;
                }
                if !*pressed {
                    return !matches!(key, Key::Enter | Key::Backspace | Key::Tab | Key::Delete | Key::Escape);
                }
                if esc {
                    keys.push(V::Esc);
                    return false;
                }
                if ctrl_only && matches!(key, Key::R | Key::D | Key::U) {
                    let c = match key {
                        Key::R => 'r',
                        Key::D => 'd',
                        _ => 'u',
                    };
                    keys.push(V::Ctrl(c));
                    return false;
                }
                match key {
                    Key::Enter if plain => {
                        keys.push(V::Enter);
                        false
                    }
                    Key::Backspace if plain => {
                        keys.push(V::Backspace);
                        false
                    }
                    // no typing in normal mode
                    Key::Tab | Key::Delete | Key::Enter | Key::Backspace => false,
                    _ => true,
                }
            }
            _ => true,
        });
    });
    keys
}

/// Run this frame's keys through vim: they edit the document, move its
/// cursor and may ask to undo, save, close (tab `idx`) or copy text.
pub(super) fn vim_keys(
    ui: &egui::Ui,
    vim: &mut crate::vim::Vim,
    doc: &mut Document,
    idx: usize,
    now: Instant,
    resp: &mut EditorResponse,
    close_pending: &mut Option<usize>,
) {
    let keys = take_vim_keys(ui, vim);
    if !keys.is_empty() {
        let mut changed = false;
        // Set once vim yanks this frame: the system clipboard only
        // gets that text at the end of the frame.
        let mut yanked = false;
        for k in keys {
            if !yanked
                && vim.wants_put(k)
                && let Some(t) = read_clipboard()
            {
                vim.set_clipboard(&t);
            }
            let old = doc.text.clone();
            let mut buf = crate::vim::Buffer { text: &mut doc.text, cursor: doc.cursor };
            let effects = vim.key(&mut buf, k);
            doc.cursor = buf.cursor;
            if doc.text != old {
                changed = true;
                track(doc, now);
            }
            for e in effects {
                match e {
                    crate::vim::Effect::Undo => undo_redo(doc, true, resp),
                    crate::vim::Effect::Redo => undo_redo(doc, false, resp),
                    crate::vim::Effect::Save => resp.save_requested = true,
                    crate::vim::Effect::Close => *close_pending = Some(idx),
                    crate::vim::Effect::SaveAndClose => {
                        resp.save_requested = true;
                        *close_pending = Some(idx);
                    }
                    crate::vim::Effect::Yanked(t) => {
                        yanked = true;
                        ui.ctx().copy_text(t)
                    }
                    crate::vim::Effect::Message(m) => resp.message = Some(m),
                    crate::vim::Effect::BreakUndo => doc.history.break_group(),
                }
            }
        }
        if changed {
            doc.dirty = true;
            doc.last_edit = Some(now);
            resp.changed = true;
        }
        doc.pending_select = Some(vim.selection(&doc.text, doc.cursor).unwrap_or(doc.cursor..doc.cursor));
    }
}
