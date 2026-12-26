//! The editor's frame: keys (undo, vim, completion, Tab, Enter in a list), the
//! text box, what is drawn over it and the changes it made.

use super::*;

impl Editor {
    pub fn show(&mut self, ui: &mut egui::Ui, dark: bool, completions: &Completions) -> EditorResponse {
        let mut resp = EditorResponse::default();
        if self.docs.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.weak("Open a file from the project panel on the left.");
            });
            return resp;
        }
        self.tabs(ui);
        if self.find.open {
            self.find_bar(ui);
        }
        self.review_bar(ui);
        ui.separator();
        let Some(idx) = self.active else { return resp };
        let font_size = self.font_size;
        let wrap = self.wrap;
        let line_numbers = self.line_numbers;
        let hard_wrap = self.hard_wrap;
        let indent_spaces = self.indent_spaces;
        let indent_guides = self.indent_guides;
        let env_items = &self.env_items;
        let doc = &mut self.docs[idx];
        let id = doc.id();
        let latex = doc.is_latex();
        let now = Instant::now();
        // Changes made outside the editor (citation picker, replace all)
        // become their own undo step.
        track(doc, now);
        // Back from another view (Library, Settings…): if the keyboard was in
        // the editor when it was last shown, it goes back there, with the
        // caret and selection as they were, so typing goes on without a click
        // (which would move the caret).
        // The focus comes back before the text box runs (one drawn without it
        // collapses its selection), and again after it, in case the click
        // that brought the view back took it away.
        let frame = ui.ctx().cumulative_frame_nr();
        let was_hidden = self.last_shown_frame.is_some_and(|f| frame > f + 1);
        self.last_shown_frame = Some(frame);
        let refocus = was_hidden && self.focused_when_shown;
        if refocus {
            restore_caret(ui.ctx(), id, doc);
            ui.memory_mut(|m| m.request_focus(id));
        }
        let has_focus = ui.memory(|m| m.has_focus(id));
        // Whether the editor had the keyboard as this frame began: a click on
        // the sidebar takes it away during the frame that leaves the view.
        self.focused_when_shown = has_focus;

        // Undo / redo with our own history (egui's undo can't see changes
        // the app makes, so its shortcuts are taken first).
        if has_focus {
            let redo = crate::keymap::pressed(ui.ctx(), crate::keymap::Command::Redo);
            let undo = crate::keymap::pressed(ui.ctx(), crate::keymap::Command::Undo);
            // In vim mode u / Ctrl+R replace these; the keys are swallowed.
            if self.vim.is_none() {
                if undo {
                    undo_redo(doc, true, &mut resp);
                }
                if redo {
                    undo_redo(doc, false, &mut resp);
                }
            }
        }

        if has_focus && latex {
            resp.pasted_images = figure::take_pasted_images(ui);
        }

        // Vim: normal / visual mode keys never reach the text box. egui
        // drops focus on Escape before we run, so remember last frame's.
        let escape = ui.input(|i| i.key_pressed(Key::Escape));
        let vim_focus = has_focus || (escape && self.focused_last_frame);
        if let Some(vim) = self.vim.as_mut()
            && vim_focus
        {
            if !has_focus {
                ui.memory_mut(|m| m.request_focus(id));
            }
            vim_keys(ui, vim, doc, idx, now, &mut resp, &mut self.confirm_close_pending);
        }
        let vim_mode = self.vim.as_ref().map(|v| (v.mode, v.selection(&doc.text, doc.cursor).is_some()));
        let insert_like = vim_mode.is_none_or(|(m, _)| m == crate::vim::Mode::Insert);

        // A snippet session ends when the cursor leaves its stops or vim
        // leaves insert mode; otherwise Tab / Shift+Tab move between stops.
        if let Some(sn) = &doc.snippet
            && (!insert_like || !sn.stops.iter().any(|r| r.start <= doc.cursor && doc.cursor <= r.end))
        {
            doc.snippet = None;
        }

        // Comment toggling (⌘/) and formatting (⌘B, ⌘I, …) work on the selection.
        let sel_edit = if has_focus { SelectionEdit::pressed(ui.ctx(), latex) } else { None };

        // Suggestions for the cursor, computed from last frame's cursor.
        let sugg = Suggestions::find(doc, latex, &self.snippets, completions, env_items);
        // Tab-stop navigation (when no popup wants Tab).
        if has_focus && sugg.list.is_empty() && doc.snippet.is_some() {
            snippet_tab_keys(ui, doc, self.vim.is_none());
        }
        let popup_active = !sugg.list.is_empty() && has_focus && insert_like;
        let mut accept = if popup_active { sugg.popup_keys(ui, doc) } else { None };
        if !popup_active {
            doc.completion_index = 0;
        }

        // Enter in a list item starts the next `\item` (unless completion took
        // the Enter above). Shift+Enter still gives a plain new line.
        // (consume_key ignores Shift, hence the explicit check.)
        if latex && has_focus && insert_like && ui.input(|i| i.key_pressed(Key::Enter) && i.modifiers.is_none()) {
            let caret = egui::text_edit::TextEditState::load(ui.ctx(), id)
                .and_then(|s| s.cursor.char_range())
                .filter(|r| r.primary.index == r.secondary.index)
                .map(|r| char_to_byte(&doc.text, r.primary.index.into()));
            if let Some(caret) = caret
                && let Some((text, cursor)) = continue_item(&doc.text, caret)
                && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
            {
                track(doc, now);
                doc.text = text;
                doc.cursor = cursor;
                doc.pending_select = Some(cursor..cursor);
                doc.dirty = true;
                doc.last_edit = Some(now);
                resp.changed = true;
                track(doc, now);
            }
        }

        // Tab / Shift+Tab (when no suggestion or snippet took it above):
        // indent with a tab or spaces as set in Settings > Editor, and the
        // selected lines all at once.
        if has_focus && insert_like && ui.input(|i| i.key_pressed(Key::Tab) && !i.modifiers.command && !i.modifiers.alt) {
            let outdent = ui.input(|i| i.modifiers.shift);
            let sel = egui::text_edit::TextEditState::load(ui.ctx(), id).and_then(|s| s.cursor.char_range()).map(|r| {
                let (p, s): (usize, usize) = (r.primary.index.into(), r.secondary.index.into());
                char_to_byte(&doc.text, p.min(s))..char_to_byte(&doc.text, p.max(s))
            });
            if let Some(sel) = sel
                && ui.input_mut(|i| i.consume_key(if outdent { Modifiers::SHIFT } else { Modifiers::NONE }, Key::Tab))
            {
                let (text, new_sel) = indent(&doc.text, sel, outdent, indent_spaces);
                if text != doc.text {
                    track(doc, now);
                    doc.text = text;
                    doc.dirty = true;
                    doc.last_edit = Some(now);
                    resp.changed = true;
                    track(doc, now);
                }
                doc.cursor = new_sel.end;
                doc.pending_select = Some(new_sel);
            }
        }

        let checked = self.spelling.checked_in(doc);
        doc.spelling.update(ui.ctx(), &doc.text, checked, now);
        let highlighter = &mut doc.highlighter;
        let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| {
            let mut job = highlighter.job(buf.as_str(), font_size, dark, latex);
            job.wrap.max_width = if wrap { wrap_width } else { f32::INFINITY };
            ui.fonts_mut(|f| f.layout_job(job))
        };

        let digits = doc.text.bytes().filter(|&b| b == b'\n').count().max(1).to_string().len().max(3) as f32;
        let gutter = if line_numbers { digits * font_size * 0.62 + 14.0 } else { 4.0 };

        // Apply a programmatic selection (find, go-to, completion, vim, undo)
        // before the text box runs, so it shows this frame.
        let pending = doc.pending_select.take();
        if let Some(sel) = &pending {
            let a = byte_to_char(&doc.text, sel.start.min(doc.text.len()));
            let b = byte_to_char(&doc.text, sel.end.min(doc.text.len()));
            let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
            // A selection backwards from the vim cursor keeps the caret at its start.
            let backwards = vim_mode.is_some_and(|(_, visual)| visual) && doc.cursor <= sel.start && sel.end > sel.start;
            let (from, to) = if backwards { (b, a) } else { (a, b) };
            state.cursor.set_char_range(Some(CCursorRange { primary: CCursor::new(to), secondary: CCursor::new(from), h_pos: None }));
            state.store(ui.ctx(), id);
            // The text box's caret is now `to`; vim's own cursor may differ
            // (in visual mode it sits on the last selected character).
            self.vim_caret = Some(to);
            ui.memory_mut(|m| m.request_focus(id));
        }
        // A right-click keeps the selection (the text box would move the caret
        // to it), so the editor's menu can add the selection to the chatbot.
        let right_button = ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Secondary) || i.pointer.button_down(egui::PointerButton::Secondary));
        let kept = right_button
            .then(|| egui::text_edit::TextEditState::load(ui.ctx(), id))
            .flatten()
            .filter(|s| s.cursor.char_range().is_some_and(|r| r.primary != r.secondary));
        let mut scroll_to: Option<usize> = None;
        let mut output = None;
        let mut add_to_assistant = false;
        let mut add_file_to_assistant = false;
        let mut quick_action = None;
        let mut spelling_pick = None;
        let mut rename = false;
        // The width a line may fill, for the automatic line break: a little
        // less than the text box wraps at, so the break comes first.
        let line_width = ui.available_width() - gutter - 6.0 - 14.0;
        egui::ScrollArea::both().id_salt(("editor-scroll", idx, &doc.path)).auto_shrink([false, false]).show(ui, |ui| {
            // Vim normal / visual mode shows a block cursor (drawn below)
            // instead of the text box's thin, blinking caret.
            let caret_color = ui.visuals().text_cursor.stroke.color;
            if vim_mode.is_some_and(|(mode, _)| mode != crate::vim::Mode::Insert) {
                ui.visuals_mut().text_cursor.stroke = egui::Stroke::NONE;
            }
            let te = egui::TextEdit::multiline(&mut doc.text)
                .id(id)
                .code_editor()
                .lock_focus(true)
                .desired_width(if wrap { ui.available_width() } else { f32::INFINITY })
                .desired_rows(40)
                // The margin goes in the frame: egui ignores .margin() when a
                // frame is given, and the line numbers are drawn in it.
                .frame(egui::Frame::NONE.inner_margin(egui::Margin { left: gutter.min(127.0) as i8, right: 6, top: 4, bottom: 120 }))
                .layouter(&mut layouter);
            let mut out = te.show(ui);
            // Also after a selection set by a click (a snippet, Format): the text
            // box gives the keyboard up on any click outside it.
            if refocus || pending.is_some() {
                ui.memory_mut(|m| m.request_focus(id));
            }
            if let Some(state) = kept
                && out.response.response.hovered()
            {
                out.cursor_range = state.cursor.char_range();
                state.store(ui.ctx(), id);
            }
            let _ = out.response.response.clone().accessible_name(format!("Editor: {}", doc.rel));
            // Right-click: corrections for the word there, and the project's dictionary.
            if out.response.response.secondary_clicked() {
                doc.spelling.open_menu(ui, &out, &doc.text);
            }
            // Send the selection to the chat, like VS Code.
            let selected = !doc.selection.is_empty();
            out.response.response.context_menu(|ui| {
                if let Some(pick) = doc.spelling.menu(ui) {
                    spelling_pick = Some(pick);
                    ui.close();
                }
                if latex {
                    let shortcut = crate::keymap::label(ui.ctx(), crate::keymap::Command::Rename);
                    let bib = doc.path.extension().is_some_and(|e| e == "bib");
                    let on_name = crate::texscan::names::name_at(&doc.text, bib, doc.cursor).is_some();
                    let item = egui::Button::new("Rename label or citation key…").shortcut_text(shortcut);
                    let hint = "Right-click a label, a \\ref or a \\cite to rename it everywhere";
                    if ui.add_enabled(on_name, item).on_disabled_hover_text(hint).clicked() {
                        rename = true;
                        ui.close();
                    }
                    ui.separator();
                }
                let shortcut = crate::keymap::label(ui.ctx(), crate::keymap::Command::AddToAssistant);
                let item = egui::Button::new("Add to Chatbot").shortcut_text(shortcut);
                if ui.add_enabled(selected, item).on_disabled_hover_text("Select some text first").clicked() {
                    add_to_assistant = true;
                    ui.close();
                }
                if ui.button("Add whole file to Chatbot").clicked() {
                    add_file_to_assistant = true;
                    ui.close();
                }
                ui.add_enabled_ui(selected, |ui| {
                    ui.menu_button("Ask the Chatbot to…", |ui| {
                        for a in crate::assistant::QuickAction::REWRITES {
                            if ui.button(a.label()).clicked() {
                                quick_action = Some(a);
                                ui.close();
                            }
                        }
                        ui.menu_button("Translate into", |ui| {
                            for lang in crate::assistant::QuickAction::LANGUAGES {
                                if ui.button(lang).clicked() {
                                    quick_action = Some(crate::assistant::QuickAction::Translate(lang));
                                    ui.close();
                                }
                            }
                        });
                    })
                    .response
                    .on_disabled_hover_text("Select some text first");
                });
            });

            if indent_guides {
                paint::indent_guides(ui, &out, &doc.text, indent_spaces.unwrap_or(TAB_COLUMNS), font_size);
            }
            if line_numbers {
                paint::line_numbers(ui, &out, font_size);
            }
            doc.spelling.underline(ui, &out, &doc.text, has_focus.then_some(doc.cursor));
            paint::jump_flash(ui, &out, &doc.text, &mut doc.flash);
            paint::review_marks(ui, &out, &doc.text, doc.review.as_ref());
            if let Some(sel) = &pending {
                // Vim's visual modes move either end of the selection: follow
                // the cursor, which is at its start when selecting upwards.
                let visual = vim_mode.is_some_and(|(_, visual)| visual);
                let end = if visual { doc.cursor } else { sel.end };
                let b = byte_to_char(&doc.text, end.min(doc.text.len()));
                scroll_to = Some(b);
                let r = out.galley.pos_from_cursor(CCursor::new(b)).translate(out.galley_pos.to_vec2());
                ui.scroll_to_rect(r.expand(40.0), None);
            }
            paint::snippet_stops(ui, &out, &doc.text, doc.snippet.as_ref());
            // Vim normal / visual mode: a block cursor on the character.
            if vim_mode.is_some_and(|(mode, _)| mode != crate::vim::Mode::Insert) && has_focus {
                paint::block_cursor(ui, &out, &doc.text, doc.cursor, font_size, caret_color);
            }
            output = Some(out);
        });
        resp.add_to_assistant = add_to_assistant;
        resp.quick_action = quick_action;
        resp.rename = rename;
        resp.add_file_to_assistant = add_file_to_assistant.then(|| doc.rel.clone());
        let Some(out) = output else { return resp };
        if out.response.changed() {
            doc.dirty = true;
            doc.last_edit = Some(Instant::now());
            doc.completion_dismissed_at = None;
            // Typing keeps the chatbot's change: its places would shift.
            doc.review = None;
            resp.changed = true;
        }
        if let Some(range) = out.cursor_range {
            let primary: usize = range.primary.index.into();
            let secondary: usize = range.secondary.index.into();
            doc.selection = char_to_byte(&doc.text, primary.min(secondary))..char_to_byte(&doc.text, primary.max(secondary));
            // Keep vim's cursor unless the user moved the caret (mouse, arrows).
            let vim_owns = self.vim.is_some() && self.vim_caret == Some(primary);
            if !vim_owns {
                doc.cursor = char_to_byte(&doc.text, primary);
                self.vim_caret = None;
                if let Some(v) = self.vim.as_mut() {
                    v.cursor_moved_by_user(&doc.text, doc.cursor);
                }
            }
            if let Some(edit) = sel_edit {
                let (pi, si): (usize, usize) = (range.primary.index.into(), range.secondary.index.into());
                let (a, b) = (pi.min(si), pi.max(si));
                let (ba, bb) = (char_to_byte(&doc.text, a), char_to_byte(&doc.text, b));
                let (t, new_range) = edit.apply(&doc.text, ba..bb);
                doc.text = t;
                doc.dirty = true;
                doc.last_edit = Some(Instant::now());
                doc.pending_select = Some(new_range);
                resp.changed = true;
            }
        } else if let Some(b) = scroll_to {
            doc.cursor = char_to_byte(&doc.text, b);
        }
        // Double-click still selects the word; in a LaTeX file it also shows
        // that place in the PDF (like Overleaf). The cursor is on the clicked line by now.
        if latex && out.response.response.double_clicked() {
            resp.sync_to_pdf = true;
        }

        // Typing past the edge starts a new line (its own undo step). Accents
        // typed with a dead key arrive as input method (IME) text.
        let typed = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Text(t) | egui::Event::Ime(egui::ImeEvent::Commit(t)) if !t.is_empty())));
        let tex = doc.path.extension().is_some_and(|e| e == "tex" || e == "ltx");
        if hard_wrap && tex && typed && out.response.changed() {
            break_at_edge(ui, doc, line_width, font_size);
        }

        match spelling_pick {
            Some(spelling::Pick::Correct(range, word)) => {
                track(doc, Instant::now());
                spelling::correct(doc, range, &word);
                resp.changed = true;
            }
            Some(spelling::Pick::Dictionary(edit)) => resp.dictionary = Some(edit),
            None => {}
        }

        // Draw the completion popup under the cursor; a click accepts too.
        if accept.is_none() && popup_active {
            accept = sugg.popup(ui, id, doc, &out);
        }
        if let Some(key) = accept {
            sugg.accept(doc, &key, &self.snippets, completions, &mut resp);
        }
        track(doc, Instant::now());
        self.focused_last_frame = ui.memory(|m| m.has_focus(id));
        if let Some(i) = self.confirm_close_pending.take() {
            self.request_close(i);
        }
        resp
    }
}

/// Break the line being typed if it goes past `width`, before the word that
/// crosses it. A snippet being filled in goes on, its stops moved along.
fn break_at_edge(ui: &egui::Ui, doc: &mut Document, width: f32, font_size: f32) {
    let font = egui::FontId::monospace(font_size);
    let cols = ui.fonts_mut(|f| chars_that_fit(&doc.text, doc.cursor, width, |c| f.glyph_width(&font, c))).max(20);
    let Some(brk) = break_long_line(&doc.text, doc.cursor, cols) else { return };
    track(doc, Instant::now());
    let mut snippet = doc.snippet.take();
    for stop in snippet.iter_mut().flat_map(|s| &mut s.stops) {
        *stop = brk.moved(stop.start)..brk.moved(stop.end);
    }
    doc.text = brk.apply(&doc.text);
    doc.cursor = brk.moved(doc.cursor);
    doc.pending_select = Some(doc.cursor..doc.cursor);
    track(doc, Instant::now());
    doc.snippet = snippet;
}

/// Make sure the text box has the document's caret and selection, should it
/// have forgotten them while hidden (the caret at `doc.cursor`).
pub(super) fn restore_caret(ctx: &egui::Context, id: egui::Id, doc: &Document) {
    let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    if state.cursor.char_range().is_some() {
        return;
    }
    let len = doc.text.len();
    let (start, end) = (doc.selection.start.min(len), doc.selection.end.min(len));
    let caret = doc.cursor.min(len);
    let anchor = if caret == start { end } else { start };
    let (to, from) = (byte_to_char(&doc.text, caret), byte_to_char(&doc.text, anchor));
    state.cursor.set_char_range(Some(CCursorRange { primary: CCursor::new(to), secondary: CCursor::new(from), h_pos: None }));
    state.store(ctx, id);
}
