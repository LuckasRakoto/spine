//! Mouse input on a board: drawing, selecting, moving and resizing items,
//! and editing the text of a note.

use super::*;

/// Keep shapes square and arrows at multiples of 15° (Shift).
pub(super) fn constrain(start: Point, end: Point, tool: BoardTool) -> Point {
    let (dx, dy) = (end[0] - start[0], end[1] - start[1]);
    match tool {
        BoardTool::Rect | BoardTool::Ellipse => {
            let s = dx.abs().max(dy.abs());
            [start[0] + s * dx.signum(), start[1] + s * dy.signum()]
        }
        _ => snap_angle(start, end),
    }
}

pub(super) fn snap_angle(start: Point, end: Point) -> Point {
    let (dx, dy) = (end[0] - start[0], end[1] - start[1]);
    let len = (dx * dx + dy * dy).sqrt();
    let step = std::f32::consts::PI / 12.0;
    let a = (dy.atan2(dx) / step).round() * step;
    [start[0] + len * a.cos(), start[1] + len * a.sin()]
}

pub(super) fn handle_cursor(h: Handle) -> egui::CursorIcon {
    use egui::CursorIcon as C;
    match h {
        Handle::NW | Handle::SE => C::ResizeNwSe,
        Handle::NE | Handle::SW => C::ResizeNeSw,
        Handle::N | Handle::S => C::ResizeVertical,
        Handle::E | Handle::W => C::ResizeHorizontal,
    }
}

impl WsState {
    pub(super) fn board_input(&mut self, ui: &mut egui::Ui, resp: &egui::Response, rect: Rect, view: &View, tol: f32, sel_ui: &SelectionUi) {
        let hovered = ui.rect_contains_pointer(rect);
        // Zoom (pinch, ⌘/Ctrl + scroll) and pan (scroll, two-finger swipe).
        if hovered {
            let (zoom, scroll, pointer) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta, i.pointer.hover_pos()));
            if zoom != 1.0 {
                let anchor = pointer.map(|q| [q.x - rect.left(), q.y - rect.top()]);
                self.zoom_board(zoom, anchor);
            } else if scroll != Vec2::ZERO {
                if let Some(b) = self.boards.active_mut() {
                    b.pan = [b.pan[0] + scroll.x, b.pan[1] + scroll.y];
                }
                self.boards_changed();
            }
        }
        let tool = self.board_ui.tool;
        let pointer = resp.interact_pointer_pos().or_else(|| ui.input(|i| i.pointer.hover_pos()));
        let board_pt = pointer.map(|q| view.to_board(q));
        let (shift, alt) = ui.input(|i| (i.modifiers.shift, i.modifiers.alt));
        let space = ui.input(|i| i.key_down(egui::Key::Space)) && self.board_ui.editing.is_none();
        let middle = ui.input(|i| i.pointer.middle_down());
        let grip_at = |q: Pos2| sel_ui.grips.iter().find(|(_, r)| r.contains(q)).map(|(g, _)| *g);
        let in_frame = |q: Pos2| sel_ui.frame.is_some_and(|f| f.contains(q));

        if hovered {
            let cursor = match tool {
                _ if space || matches!(self.board_ui.drag, Some(Drag::Pan)) => egui::CursorIcon::Grabbing,
                BoardTool::Hand => egui::CursorIcon::Grab,
                BoardTool::Select => match (&self.board_ui.drag, pointer, board_pt) {
                    (Some(Drag::Resize { handle, .. }), _, _) => handle_cursor(*handle),
                    (Some(Drag::ArrowEnd { .. }), _, _) => egui::CursorIcon::Crosshair,
                    (Some(Drag::Move { .. }), _, _) => egui::CursorIcon::Move,
                    (_, Some(q), Some(bp)) => match grip_at(q) {
                        Some(Grip::Box(h)) => handle_cursor(h),
                        Some(Grip::ArrowEnd { .. }) => egui::CursorIcon::Crosshair,
                        None if in_frame(q) || self.boards.active().is_some_and(|b| b.pick(bp, tol).is_some()) => egui::CursorIcon::Move,
                        None => egui::CursorIcon::Default,
                    },
                    _ => egui::CursorIcon::Default,
                },
                BoardTool::Text => egui::CursorIcon::Text,
                BoardTool::Note => egui::CursorIcon::Cell,
                _ => egui::CursorIcon::Crosshair,
            };
            ui.ctx().set_cursor_icon(cursor);
        }

        if resp.drag_started() {
            self.finish_text_edit();
            // Where the button went down: the pointer has already moved a
            // little by the time a drag is recognised.
            let start_pointer = ui.input(|i| i.pointer.press_origin()).or(pointer).unwrap_or_default();
            let bp = view.to_board(start_pointer);
            let drag = if space || middle || resp.dragged_by(egui::PointerButton::Middle) || tool == BoardTool::Hand {
                Drag::Pan
            } else {
                match tool {
                    BoardTool::Select => self.select_drag_start(bp, shift, tol, grip_at(start_pointer), in_frame(start_pointer)),
                    BoardTool::Pen => Drag::Draw { points: vec![bp] },
                    BoardTool::Rect | BoardTool::Ellipse | BoardTool::Arrow => Drag::Shape { start: bp, end: bp },
                    BoardTool::Eraser => {
                        self.boards.active_mut().expect("active").checkpoint();
                        Drag::Erase
                    }
                    BoardTool::Note | BoardTool::Text | BoardTool::Hand => Drag::Pan,
                }
            };
            self.board_ui.drag = Some(drag);
        }

        if resp.dragged()
            && let Some(bp) = board_pt
        {
            let delta = resp.drag_delta();
            let sel = self.board_ui.selected.clone();
            match &mut self.board_ui.drag {
                Some(Drag::Pan) => {
                    if let Some(b) = self.boards.active_mut() {
                        b.pan = [b.pan[0] + delta.x, b.pan[1] + delta.y];
                    }
                    self.board_ui.dirty = Some(Instant::now());
                }
                Some(Drag::Move { last }) => {
                    let d = [bp[0] - last[0], bp[1] - last[1]];
                    *last = bp;
                    if let Some(b) = self.boards.active_mut() {
                        for it in b.items.iter_mut().filter(|i| sel.contains(&i.id)) {
                            it.translate(d);
                        }
                    }
                    self.board_ui.dirty = Some(Instant::now());
                }
                Some(Drag::Resize { handle, start, grab, originals }) => {
                    let target = [bp[0] + grab[0], bp[1] + grab[1]];
                    let only_text = originals.iter().all(|i| matches!(i.kind, ItemKind::Text { .. }));
                    let new = whiteboard::resize_box(start, *handle, target, shift || only_text, alt, whiteboard::MIN_SIZE);
                    if let Some(b) = self.boards.active_mut() {
                        for orig in originals.iter() {
                            if let Some(it) = b.get_mut(orig.id) {
                                *it = orig.clone();
                                it.scale(start, &new);
                            }
                        }
                    }
                    self.board_ui.dirty = Some(Instant::now());
                }
                Some(Drag::ArrowEnd { id, end }) => {
                    let (id, end) = (*id, *end);
                    if let Some(it) = self.boards.active_mut().and_then(|b| b.get_mut(id)) {
                        let mut p = bp;
                        if shift && let ItemKind::Arrow { from, to, .. } = it.kind {
                            p = snap_angle(if end { from } else { to }, bp);
                        }
                        it.set_arrow_end(end, p);
                    }
                    self.board_ui.dirty = Some(Instant::now());
                }
                Some(Drag::Draw { points }) => {
                    let last = *points.last().unwrap_or(&bp);
                    if ((bp[0] - last[0]).powi(2) + (bp[1] - last[1]).powi(2)).sqrt() * view.zoom >= 1.5 {
                        points.push(bp);
                    }
                }
                Some(Drag::Shape { start, end }) => *end = if shift { constrain(*start, bp, tool) } else { bp },
                Some(Drag::Marquee { start, end, base }) => {
                    *end = bp;
                    // Select live, like the area being drawn.
                    let mut now = base.clone();
                    for id in self.boards.active().map(|b| b.in_rect(&BRect::from_points(*start, *end))).unwrap_or_default() {
                        if !now.contains(&id) {
                            now.push(id);
                        }
                    }
                    self.board_ui.selected = now;
                }
                Some(Drag::Erase) => {
                    if let Some(b) = self.boards.active_mut()
                        && let Some(id) = b.hit(bp, tol * 1.5)
                    {
                        b.remove(id);
                        self.board_ui.selected.retain(|s| *s != id);
                        self.board_ui.dirty = Some(Instant::now());
                    }
                }
                None => {}
            }
        }

        if resp.drag_stopped() {
            let color = self.board_ui.color;
            let width = self.board_ui.width;
            match self.board_ui.drag.take() {
                Some(Drag::Draw { points }) => {
                    let points = crate::pdfview::simplify_stroke(&points, 0.8 / view.zoom);
                    if let Some(b) = self.boards.active_mut() {
                        b.checkpoint();
                        b.add(color, ItemKind::Stroke { points, width });
                    }
                    self.boards_changed();
                }
                Some(Drag::Shape { start, end }) => {
                    let big_enough = ((end[0] - start[0]).abs().max((end[1] - start[1]).abs())) * view.zoom >= 6.0;
                    if big_enough && let Some(b) = self.boards.active_mut() {
                        b.checkpoint();
                        let kind = match tool {
                            BoardTool::Rect => ItemKind::Rect { rect: BRect::from_points(start, end), width },
                            BoardTool::Ellipse => ItemKind::Ellipse { rect: BRect::from_points(start, end), width },
                            _ => ItemKind::Arrow { from: start, to: end, width },
                        };
                        let id = b.add(color, kind);
                        self.board_ui.selected = vec![id];
                        // Back to selecting, so the new shape can be moved
                        // or resized straight away.
                        self.board_ui.tool = BoardTool::Select;
                    }
                    self.boards_changed();
                }
                Some(Drag::Move { .. }) | Some(Drag::Resize { .. }) | Some(Drag::ArrowEnd { .. }) | Some(Drag::Erase) => self.boards_changed(),
                _ => {}
            }
        }

        if resp.clicked()
            && let Some(bp) = board_pt
        {
            let hit = self.boards.active().and_then(|b| if tool == BoardTool::Select { b.pick(bp, tol) } else { b.hit(bp, tol) });
            match tool {
                BoardTool::Select => {
                    self.finish_text_edit();
                    let on_grip = pointer.is_some_and(|q| grip_at(q).is_some());
                    match hit {
                        _ if on_grip => {}
                        Some(id) if shift => {
                            if let Some(i) = self.board_ui.selected.iter().position(|s| *s == id) {
                                self.board_ui.selected.remove(i);
                            } else {
                                self.board_ui.selected.push(id);
                            }
                        }
                        Some(id) => self.board_ui.selected = vec![id],
                        // A click in the empty part of the selection box keeps it.
                        None if pointer.is_some_and(in_frame) => {}
                        None => self.board_ui.selected.clear(),
                    }
                }
                BoardTool::Note => {
                    self.place_note(bp);
                    self.board_ui.tool = BoardTool::Select;
                }
                BoardTool::Text => {
                    self.finish_text_edit();
                    let color = self.board_ui.color;
                    if let Some(b) = self.boards.active_mut() {
                        b.checkpoint();
                        let id = b.add(color, ItemKind::Text { pos: [bp[0], bp[1] - TEXT_FONT * 0.6], text: String::new(), size: TEXT_FONT });
                        self.board_ui.selected = vec![id];
                        self.board_ui.editing = Some(id);
                        self.board_ui.focus_editor = true;
                    }
                    self.board_ui.tool = BoardTool::Select;
                    self.boards_changed();
                }
                BoardTool::Eraser => {
                    if let Some(id) = hit
                        && let Some(b) = self.boards.active_mut()
                    {
                        b.checkpoint();
                        b.remove(id);
                        self.board_ui.selected.retain(|s| *s != id);
                        self.boards_changed();
                    }
                }
                _ => {}
            }
        }

        // Right-click selects what is under the pointer and opens a menu.
        if resp.secondary_clicked()
            && let Some(bp) = board_pt
        {
            self.finish_text_edit();
            match self.boards.active().and_then(|b| b.pick(bp, tol)) {
                Some(id) if !self.board_ui.selected.contains(&id) => self.board_ui.selected = vec![id],
                Some(_) => {}
                None if pointer.is_some_and(in_frame) => {}
                None => self.board_ui.selected.clear(),
            }
        }
        if !self.board_ui.selected.is_empty() {
            resp.context_menu(|ui| self.board_context_menu(ui));
        }

        // A quick third click still counts (egui reports it as a triple-click).
        if (resp.double_clicked() || resp.triple_clicked())
            && tool == BoardTool::Select
            && let Some(bp) = board_pt
        {
            let hit = self.boards.active().and_then(|b| b.hit(bp, tol)).and_then(|id| self.boards.active().and_then(|b| b.get(id)).cloned());
            match hit.map(|it| (it.id, it.kind)) {
                Some((id, ItemKind::Note { .. } | ItemKind::Text { .. })) => self.edit_text(id),
                Some((_, ItemKind::Paper { paper_id, .. })) => {
                    if self.library.get(paper_id).is_some() {
                        self.lib_ui.selected = Some(paper_id);
                        self.view = crate::app::View::Library;
                    }
                }
                Some(_) => {}
                // Inside an empty frame too, so notes can be put in it.
                None => self.place_note(bp),
            }
        }

        self.board_keys(ui);
    }

    /// What a drag with the select tool does, by where it starts: a handle
    /// resizes, an item or the selection box moves, empty space selects an
    /// area.
    pub(super) fn select_drag_start(&mut self, bp: Point, shift: bool, tol: f32, grip: Option<Grip>, in_frame: bool) -> Drag {
        let sel = self.board_ui.selected.clone();
        let b = self.boards.active_mut().expect("active");
        match grip {
            Some(Grip::Box(handle)) => {
                if let Some(start) = b.frame_of(&sel) {
                    b.checkpoint();
                    let originals = b.items.iter().filter(|i| sel.contains(&i.id)).cloned().collect();
                    let hp = handle.pos(&start);
                    return Drag::Resize { handle, start, grab: [hp[0] - bp[0], hp[1] - bp[1]], originals };
                }
            }
            Some(Grip::ArrowEnd { id, end }) => {
                b.checkpoint();
                return Drag::ArrowEnd { id, end };
            }
            None => {}
        }
        if let Some(id) = b.pick(bp, tol) {
            if !self.board_ui.selected.contains(&id) {
                if shift {
                    self.board_ui.selected.push(id);
                } else {
                    self.board_ui.selected = vec![id];
                }
            }
            b.checkpoint();
            Drag::Move { last: bp }
        } else if in_frame && !shift {
            b.checkpoint();
            Drag::Move { last: bp }
        } else {
            let base = if shift { sel } else { Vec::new() };
            self.board_ui.selected = base.clone();
            Drag::Marquee { start: bp, end: bp, base }
        }
    }

    pub(super) fn edit_text(&mut self, id: u64) {
        if let Some(b) = self.boards.active_mut() {
            b.checkpoint();
        }
        self.board_ui.editing = Some(id);
        self.board_ui.focus_editor = true;
        self.board_ui.selected = vec![id];
    }
}
