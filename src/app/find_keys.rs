//! ⌘F, ⌘G and ⌘⇧G go to the pane in use: the PDF when it was clicked
//! last, the editor otherwise. In the library they search the paper.

use super::{View, WsState};

impl WsState {
    pub(super) fn find_keys(&mut self, find: bool, next: bool, prev: bool, vim_editor: bool) {
        if !(find || next || prev) {
            return;
        }
        let pdf = match self.view {
            View::Write if self.show_preview && self.preview.active => Some(&mut self.preview),
            View::Library if self.lib_ui.tab == crate::library_view::PaperTab::Reader && self.reader.path().is_some() => Some(&mut self.reader),
            _ => None,
        };
        if let Some(pdf) = pdf {
            if find {
                pdf.open_find();
            }
            if next || prev {
                pdf.find_next(prev);
            }
        } else if self.view == View::Write && !vim_editor {
            // In vim mode / ? n N search the source instead.
            if find {
                self.editor.open_find();
            }
            if next || prev {
                self.editor.find_next(prev);
            }
        }
    }
}
