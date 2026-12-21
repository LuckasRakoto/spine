//! Around the board: the list of boards, the toolbar, the right-click menu,
//! keyboard shortcuts and the rename / delete dialogs.

use super::*;

impl WsState {
    pub(super) fn boards_list(&mut self, ui: &mut egui::Ui) {
        let p = theme::current(ui);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Whiteboards").strong().size(15.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::icon_button(ui, Icon::Plus, "New whiteboard").clicked() && self.board_ui.locked.is_none() {
                    let id = self.boards.create("Untitled board");
                    self.board_ui.rename = Some((id, self.boards.active().map(|b| b.name.clone()).unwrap_or_default()));
                    self.boards_changed();
                }
            });
        });
        ui.add_space(6.0);
        let mut select = None;
        let mut commit_rename = false;
        let mut cancel_rename = false;
        let boards: Vec<(u64, String, usize)> = self.boards.boards.iter().map(|b| (b.id, b.name.clone(), b.items.len())).collect();
        for (id, name, n) in boards {
            if let Some((rid, text)) = &mut self.board_ui.rename
                && *rid == id
            {
                let r = ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY));
                if !r.has_focus() && !r.lost_focus() {
                    r.request_focus();
                }
                if r.lost_focus() {
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        cancel_rename = true;
                    } else {
                        commit_rename = true;
                    }
                }
                continue;
            }
            let selected = self.boards.active == Some(id);
            let text = RichText::new(&name).color(if selected { p.accent } else { p.text });
            let r = icons::list_row(ui, Icon::File, text, selected).on_hover_text(format!("{n} item(s) · double-click to rename"));
            if r.clicked() {
                select = Some(id);
            }
            if r.double_clicked() {
                self.board_ui.rename = Some((id, name.clone()));
            }
            r.context_menu(|ui| {
                if ui.button("Rename").clicked() {
                    self.board_ui.rename = Some((id, name.clone()));
                    ui.close();
                }
                if ui.button("Delete…").clicked() {
                    self.board_ui.confirm_delete = Some(id);
                    ui.close();
                }
            });
        }
        if let Some(id) = select {
            self.boards.active = Some(id);
            self.board_ui.selected.clear();
            self.board_ui.editing = None;
            self.boards_changed();
        }
        if commit_rename && let Some((id, text)) = self.board_ui.rename.take() {
            let name = text.trim();
            if !name.is_empty()
                && let Some(b) = self.boards.boards.iter_mut().find(|b| b.id == id)
            {
                b.name = name.to_string();
                self.boards_changed();
            }
        }
        if cancel_rename {
            self.board_ui.rename = None;
        }
        if self.boards.boards.is_empty() {
            ui.label(RichText::new("No boards yet.").color(p.muted));
        }
    }

    pub(super) fn boards_empty_state(&mut self, ui: &mut egui::Ui) {
        let p = theme::current(ui);
        ui.add_space(ui.available_height() * 0.2);
        ui.vertical_centered(|ui| {
            ui.set_max_width(460.0);
            ui.label(RichText::new("Think on a whiteboard").size(20.0).strong());
            ui.label(RichText::new("Sketch the structure of your project, map arguments with sticky notes and arrows, and pin papers from your library next to your ideas.").color(p.muted));
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.add_space((ui.available_width() - 330.0).max(0.0) / 2.0);
                if icons::accent_button(ui, Icon::Plus, "Blank board").clicked() && self.board_ui.locked.is_none() {
                    self.boards.create("Untitled board");
                    self.boards_changed();
                }
                let has_outline = !self.scan.outline.is_empty();
                let r = ui.add_enabled_ui(has_outline && self.board_ui.locked.is_none(), |ui| icons::secondary_button(ui, Icon::Write, "From project outline"));
                if r.inner.on_hover_text("One sticky note per chapter, with its sections").on_disabled_hover_text("Add \\chapter or \\section commands first").clicked() {
                    self.board_from_outline();
                }
            });
        });
    }

    pub(super) fn board_toolbar(&mut self, ui: &mut egui::Ui) {
        let p = theme::current(ui);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            for tool in BoardTool::ALL {
                let selected = self.board_ui.tool == tool;
                let (rect, r) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
                if selected {
                    ui.painter().rect_filled(rect, 6.0, p.accent_soft);
                } else if r.hovered() {
                    ui.painter().rect_filled(rect, 6.0, ui.visuals().widgets.hovered.weak_bg_fill);
                }
                let color = if selected { p.accent } else if r.hovered() { p.text } else { p.muted };
                paint_tool(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(18.0)), tool, color);
                let key = format!("{:?}", tool.key());
                let r = r.accessible_name(tool.label()).on_hover_text(format!("{}  ({key})\n{}", tool.label(), tool.hint()));
                if r.clicked() {
                    self.set_board_tool(tool);
                }
            }
            ui.separator();
            for (c, name) in COLORS {
                let (rect, r) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
                let fill = ink(&p, c);
                ui.painter().circle_filled(rect.center(), 7.0, fill);
                if self.board_ui.color == c {
                    ui.painter().circle_stroke(rect.center(), 10.0, Stroke::new(2.0, p.accent));
                }
                if r.accessible_name(name).on_hover_text(name).clicked() {
                    self.board_ui.color = c;
                    self.recolor_selection(c);
                }
            }
            ui.separator();
            for (w, name) in WIDTHS {
                let (rect, r) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                if self.board_ui.width == w {
                    ui.painter().rect_filled(rect, 5.0, p.accent_soft);
                }
                ui.painter().line_segment([rect.left_center() + vec2(5.0, 0.0), rect.right_center() - vec2(5.0, 0.0)], Stroke::new(w.min(6.0), p.text));
                if r.accessible_name(format!("{name} lines")).on_hover_text(format!("{name} lines")).clicked() {
                    self.board_ui.width = w;
                }
            }
            ui.separator();
            if icons::secondary_button(ui, Icon::Library, "Paper").on_hover_text("Pin a paper from the library to the board").clicked() {
                self.board_ui.paper_picker = Some(String::new());
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let Some(board) = self.boards.active() else { return };
                let zoom = board.zoom;
                let (can_undo, can_redo) = (board.can_undo(), board.can_redo());
                let has_sel = !self.board_ui.selected.is_empty();
                if ui.add(egui::Button::new("Fit").frame_when_inactive(false)).on_hover_text("Fit everything in view").clicked() {
                    self.fit_board();
                }
                if icons::icon_button(ui, Icon::Plus, "Zoom in").clicked() {
                    self.zoom_board(1.25, None);
                }
                ui.label(RichText::new(format!("{:.0}%", zoom * 100.0)).color(p.muted));
                if icons::icon_button(ui, Icon::Minus, "Zoom out").clicked() {
                    self.zoom_board(0.8, None);
                }
                ui.separator();
                if ui.add_enabled_ui(has_sel, |ui| icons::icon_button(ui, Icon::Close, "Delete selection (Delete key)")).inner.clicked() {
                    self.delete_selection();
                }
                if ui.add_enabled_ui(can_redo, |ui| icons::icon_button(ui, Icon::Redo, &crate::keymap::hint(ui.ctx(), "Redo", crate::keymap::Command::Redo))).inner.clicked() {
                    self.board_redo();
                }
                if ui.add_enabled_ui(can_undo, |ui| icons::icon_button(ui, Icon::Undo, &crate::keymap::hint(ui.ctx(), "Undo", crate::keymap::Command::Undo))).inner.clicked() {
                    self.board_undo();
                }
            });
        });
    }

    pub(super) fn board_context_menu(&mut self, ui: &mut egui::Ui) {
        let sel = self.board_ui.selected.clone();
        let mut changed = false;
        if ui.button("Duplicate").clicked() {
            if let Some(b) = self.boards.active_mut() {
                b.checkpoint();
                self.board_ui.selected = b.duplicate(&sel);
            }
            changed = true;
            ui.close();
        }
        if ui.button("Bring to front").clicked() {
            if let Some(b) = self.boards.active_mut() {
                b.checkpoint();
                // Keep the selection's own stacking order.
                let order: Vec<u64> = b.items.iter().filter(|i| sel.contains(&i.id)).map(|i| i.id).collect();
                for id in order {
                    b.bring_to_front(id);
                }
            }
            changed = true;
            ui.close();
        }
        if ui.button("Send to back").clicked() {
            if let Some(b) = self.boards.active_mut() {
                b.checkpoint();
                b.send_to_back(&sel);
            }
            changed = true;
            ui.close();
        }
        ui.separator();
        if ui.button("Delete").clicked() {
            self.delete_selection();
            ui.close();
        }
        if changed {
            self.boards_changed();
        }
    }

    pub(super) fn board_keys(&mut self, ui: &mut egui::Ui) {
        // Only when no text field has the keyboard.
        if ui.memory(|m| m.focused().is_some()) || self.board_ui.editing.is_some() || self.form.is_some() || self.board_ui.paper_picker.is_some() {
            return;
        }
        use crate::keymap::{Command as C, pressed};
        use egui::{Key, KeyboardShortcut, Modifiers};
        let cmd = Modifiers::COMMAND;
        let ctx = ui.ctx().clone();
        let (redo, undo, dup) = (pressed(&ctx, C::Redo), pressed(&ctx, C::Undo), pressed(&ctx, C::Duplicate));
        let (all, del, esc) = ui.input_mut(|i| {
            (
                i.consume_shortcut(&KeyboardShortcut::new(cmd, Key::A)),
                i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
                i.key_pressed(Key::Escape),
            )
        });
        if redo {
            self.board_redo();
        } else if undo {
            self.board_undo();
        }
        if dup && !self.board_ui.selected.is_empty() {
            let sel = self.board_ui.selected.clone();
            if let Some(b) = self.boards.active_mut() {
                b.checkpoint();
                self.board_ui.selected = b.duplicate(&sel);
            }
            self.boards_changed();
        }
        if all && let Some(b) = self.boards.active() {
            self.board_ui.selected = b.items.iter().map(|i| i.id).collect();
        }
        if del {
            self.delete_selection();
        }
        // Arrow keys nudge the selection (Shift: further); Enter edits a
        // selected note or text.
        let (nudge, enter) = ui.input(|i| {
            let step = if i.modifiers.shift { 10.0 } else { 1.0 };
            let mut d = [0.0, 0.0];
            for (key, dx, dy) in [(Key::ArrowLeft, -1.0, 0.0), (Key::ArrowRight, 1.0, 0.0), (Key::ArrowUp, 0.0, -1.0), (Key::ArrowDown, 0.0, 1.0)] {
                if i.key_pressed(key) {
                    d[0] += dx * step;
                    d[1] += dy * step;
                }
            }
            (d, i.key_pressed(Key::Enter))
        });
        if nudge != [0.0, 0.0] && !self.board_ui.selected.is_empty() {
            let sel = self.board_ui.selected.clone();
            if let Some(b) = self.boards.active_mut() {
                b.checkpoint();
                for it in b.items.iter_mut().filter(|i| sel.contains(&i.id)) {
                    it.translate(nudge);
                }
            }
            self.boards_changed();
        }
        if enter
            && let [id] = self.board_ui.selected[..]
            && self.boards.active().and_then(|b| b.get(id)).is_some_and(|i| i.text().is_some())
        {
            self.edit_text(id);
        }
        if esc {
            self.board_ui.selected.clear();
            self.board_ui.drag = None;
            self.board_ui.tool = BoardTool::Select;
        }
        let no_mods = ui.input(|i| i.modifiers.is_none());
        if no_mods {
            for tool in BoardTool::ALL {
                if ui.input(|i| i.key_pressed(tool.key())) {
                    self.set_board_tool(tool);
                }
            }
        }
    }

    pub(super) fn board_dialogs(&mut self, ctx: &egui::Context) {
        if let Some(id) = self.board_ui.confirm_delete {
            let name = self.boards.boards.iter().find(|b| b.id == id).map(|b| b.name.clone()).unwrap_or_default();
            let mut close = false;
            egui::Modal::new(egui::Id::unique("delete-board")).show(ctx, |ui| {
                ui.set_max_width(380.0);
                ui.label(RichText::new(format!("Delete “{name}”?")).strong().size(16.0));
                ui.label(RichText::new("The board and everything on it are removed. Papers in the library are not affected.").color(theme::current(ui).muted));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        close = true;
                    }
                    let p = theme::current(ui);
                    if ui.add(egui::Button::new(RichText::new("Delete board").color(Color32::WHITE)).fill(p.error)).clicked() {
                        self.boards.delete(id);
                        self.board_ui.selected.clear();
                        self.board_ui.editing = None;
                        self.boards_changed();
                        close = true;
                    }
                });
            });
            if close {
                self.board_ui.confirm_delete = None;
            }
        }
        if let Some(query) = &mut self.board_ui.paper_picker {
            let mut pick = None;
            let mut close = false;
            egui::Modal::new(egui::Id::unique("board-paper-picker")).show(ctx, |ui| {
                ui.set_width(520.0);
                ui.label(RichText::new("Pin a paper").strong().size(16.0));
                let r = ui.add(egui::TextEdit::singleline(query).hint_text("Search title, author, key, tag…").desired_width(f32::INFINITY));
                r.request_focus();
                let matches: Vec<&crate::library::Paper> = self.library.papers.iter().filter(|p| p.matches(query)).take(40).collect();
                egui::ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
                    if self.library.papers.is_empty() {
                        ui.weak("The library is empty. Add papers in the Library view first.");
                    }
                    for paper in &matches {
                        let label = format!("{}  ·  {}", paper.entry.display_title(), paper.entry.display_authors());
                        if ui.selectable_label(false, label).clicked() {
                            pick = Some(paper.id);
                        }
                    }
                });
                if ui.input(|i| i.key_pressed(egui::Key::Enter))
                    && let Some(first) = matches.first()
                {
                    pick = Some(first.id);
                }
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        close = true;
                    }
                });
            });
            if let Some(id) = pick {
                self.board_ui.paper_picker = None;
                self.add_paper_card(id);
            } else if close {
                self.board_ui.paper_picker = None;
            }
        }
    }
}
