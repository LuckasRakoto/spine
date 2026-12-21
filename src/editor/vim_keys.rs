//! Keyboard and clipboard input for the editor's vim mode.

use egui::Key;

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
