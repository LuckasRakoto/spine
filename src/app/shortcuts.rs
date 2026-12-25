//! Keyboard shortcuts, in a project and on the welcome screen.

use super::*;

/// Menu shortcut text for a command, e.g. "⌘N" or "Ctrl+N".
pub(super) fn shortcut_text(ctx: &egui::Context, c: crate::keymap::Command) -> String {
    crate::keymap::label(ctx, c)
}

impl WsState {
    pub(super) fn shortcuts(&mut self, ctx: &egui::Context) {
        use crate::keymap::{Command as C, consume};
        if crate::keymap::capturing(ctx) {
            return;
        }
        let km = crate::keymap::active(ctx);
        let mac = ctx.os().is_mac();
        // In source control the commit box owns Commit's keys (⌘Enter).
        let commit_keys: Vec<_> = if self.view == View::Git { km.get(C::Commit).to_vec() } else { Vec::new() };
        let (save, compile, find, search, find_next, find_prev, close_tab, cite, rename, format, sync, lib, write, new_paper, git, assistant, add_to_assistant) = ctx.input_mut(|i| {
            let compile = km.get(C::Compile).iter().filter(|b| !commit_keys.contains(b)).any(|&b| {
                let one = crate::keymap::Keymap::single(b);
                consume(i, &one, C::Compile, mac)
            });
            (
                consume(i, &km, C::Save, mac),
                compile,
                consume(i, &km, C::Find, mac),
                consume(i, &km, C::SearchProject, mac),
                consume(i, &km, C::FindNext, mac),
                consume(i, &km, C::FindPrevious, mac),
                consume(i, &km, C::CloseTab, mac),
                consume(i, &km, C::InsertCitation, mac),
                consume(i, &km, C::Rename, mac),
                consume(i, &km, C::FormatDocument, mac),
                consume(i, &km, C::ShowInPdf, mac),
                consume(i, &km, C::ViewLibrary, mac),
                consume(i, &km, C::ViewWrite, mac),
                consume(i, &km, C::AddPaper, mac),
                consume(i, &km, C::ViewGit, mac),
                consume(i, &km, C::ToggleAssistant, mac),
                consume(i, &km, C::AddToAssistant, mac),
            )
        });
        if add_to_assistant && self.view == View::Write {
            self.add_selection_to_assistant();
        }
        if git {
            self.view = View::Git;
        }
        if assistant {
            let show = !(self.show_assistant && self.view == View::Write);
            self.view = View::Write;
            self.set_assistant_shown(show);
        }
        if write {
            self.view = View::Write;
        }
        if lib {
            self.view = View::Library;
        }
        if new_paper && self.form.is_none() {
            self.form = Some(BibForm::new_paper());
        }
        if self.form.is_some() {
            return; // the modal form owns the keyboard
        }
        // In vim mode the editor's own shortcuts give way to vim's
        // (:w, / ? n N, :q); the keys are swallowed so nothing else fires.
        let vim_editor = self.editor.vim.is_some() && self.view == View::Write;
        let (save, close_tab) = if vim_editor { (false, false) } else { (save, close_tab) };
        self.find_keys(find, find_next, find_prev, vim_editor);
        if search {
            self.open_search(ctx);
        }
        if save {
            self.save_and_compile(ctx);
        }
        if compile {
            self.compile(ctx);
        }
        if self.view == View::Write {
            if close_tab
                && let Some(i) = self.editor.active {
                    self.editor.request_close(i);
                }
            if cite {
                self.cite_picker = Some(String::new());
            }
            if rename {
                self.open_rename();
            }
            if format {
                self.format_document();
            }
            if sync {
                self.sync_to_pdf();
            }
        }
    }
}

impl ThesisApp {
    /// ⌘N, ⌘O and ⌘Q work everywhere, unless a dialog is open.
    pub(super) fn global_shortcuts(&mut self, ctx: &egui::Context) -> Option<AppAction> {
        let busy = self.new_dialog.is_some() || self.close_dialog || self.ws.as_ref().is_some_and(|w| w.form.is_some() || w.tour.is_some());
        if busy {
            return None;
        }
        use crate::keymap::{Command, pressed};
        if pressed(ctx, Command::NewThesis) {
            Some(AppAction::NewThesis)
        } else if pressed(ctx, Command::OpenThesis) {
            Some(AppAction::OpenThesis)
        } else if pressed(ctx, Command::Quit) {
            Some(AppAction::Quit)
        } else {
            None
        }
    }
}
