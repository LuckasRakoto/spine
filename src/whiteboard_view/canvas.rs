//! Drawing a board: its items, the selection and its handles, and what a
//! drag in progress would make.

use super::*;

/// Small painted icon for a tool.
pub(super) fn paint_tool(painter: &egui::Painter, rect: Rect, tool: BoardTool, color: Color32) {
    let s = rect.width();
    let p = |x: f32, y: f32| rect.min + vec2(x * s, y * s);
    let st = Stroke::new((s / 12.0).max(1.3), color);
    match tool {
        BoardTool::Select => {
            let pts = vec![p(0.25, 0.12), p(0.25, 0.80), p(0.42, 0.64), p(0.56, 0.90), p(0.66, 0.85), p(0.53, 0.60), p(0.76, 0.58)];
            painter.add(PathShape::closed_line(pts, st));
        }
        BoardTool::Hand => {
            // Four-way move arrows.
            painter.line_segment([p(0.5, 0.12), p(0.5, 0.88)], st);
            painter.line_segment([p(0.12, 0.5), p(0.88, 0.5)], st);
            for (tip, a, b) in [
                (p(0.5, 0.12), p(0.38, 0.26), p(0.62, 0.26)),
                (p(0.5, 0.88), p(0.38, 0.74), p(0.62, 0.74)),
                (p(0.12, 0.5), p(0.26, 0.38), p(0.26, 0.62)),
                (p(0.88, 0.5), p(0.74, 0.38), p(0.74, 0.62)),
            ] {
                painter.add(PathShape::line(vec![a, tip, b], st));
            }
        }
        BoardTool::Pen => {
            let pts: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let t = i as f32 / 16.0;
                    p(0.12 + 0.76 * t, 0.55 + 0.22 * (t * std::f32::consts::TAU).sin())
                })
                .collect();
            painter.add(PathShape::line(pts, st));
        }
        BoardTool::Note => {
            painter.add(PathShape::closed_line(vec![p(0.18, 0.18), p(0.82, 0.18), p(0.82, 0.62), p(0.62, 0.82), p(0.18, 0.82)], st));
            painter.add(PathShape::line(vec![p(0.82, 0.62), p(0.62, 0.62), p(0.62, 0.82)], st));
        }
        BoardTool::Text => {
            painter.line_segment([p(0.2, 0.2), p(0.8, 0.2)], st);
            painter.line_segment([p(0.5, 0.2), p(0.5, 0.82)], st);
            painter.line_segment([p(0.38, 0.82), p(0.62, 0.82)], st);
        }
        BoardTool::Rect => {
            painter.rect_stroke(Rect::from_min_max(p(0.16, 0.24), p(0.84, 0.76)), 2.0, st, egui::StrokeKind::Middle);
        }
        BoardTool::Ellipse => {
            painter.add(egui::Shape::ellipse_stroke(p(0.5, 0.5), vec2(0.34 * s, 0.26 * s), st));
        }
        BoardTool::Arrow => {
            painter.line_segment([p(0.18, 0.82), p(0.80, 0.20)], st);
            painter.add(PathShape::line(vec![p(0.46, 0.20), p(0.80, 0.20), p(0.80, 0.54)], st));
        }
        BoardTool::Eraser => {
            painter.add(PathShape::closed_line(vec![p(0.15, 0.60), p(0.50, 0.25), p(0.85, 0.55), p(0.55, 0.85), p(0.40, 0.85)], st));
            painter.line_segment([p(0.33, 0.42), p(0.68, 0.72)], st);
            painter.line_segment([p(0.40, 0.85), p(0.88, 0.85)], st);
        }
    }
}

pub(super) fn arrow_head(from: Pos2, to: Pos2, size: f32) -> [Pos2; 3] {
    let dir = (to - from).normalized();
    let normal = vec2(-dir.y, dir.x);
    [to - dir * size + normal * size * 0.55, to, to - dir * size - normal * size * 0.55]
}

impl WsState {
    pub(super) fn board_canvas(&mut self, ui: &mut egui::Ui) {
        let p = theme::current(ui);
        let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let resp = resp.accessible_name("Whiteboard canvas");
        self.board_ui.canvas_size = rect.size();
        let Some(board) = self.boards.active() else { return };
        let view = View { origin: rect.min, pan: vec2(board.pan[0], board.pan[1]), zoom: board.zoom };
        let painter = ui.painter_at(rect);
        let tol = 8.0 / view.zoom;

        // Background dots.
        let step = 24.0 * view.zoom;
        if step >= 8.0 {
            let dot = p.border;
            let ox = (view.pan.x).rem_euclid(step);
            let oy = (view.pan.y).rem_euclid(step);
            let mut y = rect.top() + oy;
            while y < rect.bottom() {
                let mut x = rect.left() + ox;
                while x < rect.right() {
                    painter.circle_filled(pos2(x, y), 1.0, dot);
                    x += step;
                }
                y += step;
            }
        }

        // Items.
        let visible = BRect { min: view.to_board(rect.min), max: view.to_board(rect.max) };
        let mut measured: Vec<(u64, [f32; 2])> = Vec::new();
        for it in &board.items {
            if !visible.intersects(&it.bounds().expand(20.0)) {
                continue;
            }
            let editing = self.board_ui.editing == Some(it.id);
            let color = ink(&p, it.color);
            match &it.kind {
                ItemKind::Stroke { points, width } => {
                    let pts: Vec<Pos2> = points.iter().map(|q| view.to_screen(*q)).collect();
                    let w = (width * view.zoom).max(1.0);
                    if pts.len() == 1 {
                        painter.circle_filled(pts[0], w / 2.0, color);
                    } else {
                        painter.add(PathShape::line(pts, Stroke::new(w, color)));
                    }
                }
                ItemKind::Note { rect: r, text } => {
                    let sr = view.rect(r);
                    let radius = 4.0 * view.zoom;
                    painter.rect_filled(sr.translate(vec2(0.0, 3.0 * view.zoom)), radius, Color32::from_black_alpha(30));
                    painter.rect_filled(sr, radius, note_fill(it.color));
                    if !editing {
                        let pad = 10.0 * view.zoom;
                        let g = painter.layout(text.clone(), egui::FontId::proportional(NOTE_FONT * view.zoom), NOTE_TEXT, (sr.width() - 2.0 * pad).max(1.0));
                        painter.with_clip_rect(sr.shrink(pad / 2.0).intersect(rect)).galley(sr.min + vec2(pad, pad), g, NOTE_TEXT);
                    }
                }
                ItemKind::Text { pos, text, size } => {
                    if !editing {
                        let g = painter.layout_no_wrap(text.clone(), egui::FontId::proportional(size * view.zoom), color);
                        let m = [g.size().x / view.zoom, g.size().y / view.zoom];
                        if it.measured.is_none_or(|old| (old[0] - m[0]).abs() > 0.5 || (old[1] - m[1]).abs() > 0.5) {
                            measured.push((it.id, m));
                        }
                        painter.galley(view.to_screen(*pos), g, color);
                    }
                }
                ItemKind::Rect { rect: r, width } => {
                    painter.rect_stroke(view.rect(r), 3.0 * view.zoom, Stroke::new((width * view.zoom).max(1.0), color), egui::StrokeKind::Middle);
                }
                ItemKind::Ellipse { rect: r, width } => {
                    let sr = view.rect(r);
                    painter.add(egui::Shape::ellipse_stroke(sr.center(), sr.size() / 2.0, Stroke::new((width * view.zoom).max(1.0), color)));
                }
                ItemKind::Arrow { from, to, width } => {
                    let (a, b) = (view.to_screen(*from), view.to_screen(*to));
                    let w = (width * view.zoom).max(1.0);
                    painter.line_segment([a, b], Stroke::new(w, color));
                    if (b - a).length() > 2.0 {
                        let head = arrow_head(a, b, (8.0 + width * 2.0) * view.zoom);
                        painter.add(egui::Shape::convex_polygon(head.to_vec(), color, Stroke::NONE));
                    }
                }
                ItemKind::Paper { rect: r, paper_id } => {
                    let sr = view.rect(r);
                    let z = view.zoom;
                    painter.rect_filled(sr.translate(vec2(0.0, 2.0 * z)), 6.0 * z, Color32::from_black_alpha(24));
                    painter.rect_filled(sr, 6.0 * z, p.surface);
                    painter.rect_stroke(sr, 6.0 * z, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
                    let bar = Rect::from_min_size(sr.min, vec2(4.0 * z, sr.height()));
                    painter.rect_filled(bar, egui::CornerRadius { nw: (6.0 * z) as u8, sw: (6.0 * z) as u8, ne: 0, se: 0 }, if it.color == INK { p.accent } else { rgb(it.color) });
                    let pad = 12.0 * z;
                    let clip = painter.with_clip_rect(sr.shrink(4.0 * z).intersect(rect));
                    match self.library.get(*paper_id) {
                        Some(paper) => {
                            let title = paper.entry.display_title();
                            let g = painter.layout(title, egui::FontId::proportional(14.0 * z), p.text, sr.width() - 2.0 * pad);
                            let title_h = g.size().y.min(sr.height() * 0.55);
                            clip.galley(sr.min + vec2(pad, pad * 0.8), g, p.text);
                            let year = paper.entry.get("year");
                            let meta = if year.is_empty() { paper.entry.display_authors() } else { format!("{} · {year}", paper.entry.display_authors()) };
                            let y = sr.top() + pad * 0.8 + title_h + 4.0 * z;
                            clip.text(pos2(sr.left() + pad, y), egui::Align2::LEFT_TOP, meta, egui::FontId::proportional(11.5 * z), p.muted);
                            clip.text(sr.left_bottom() + vec2(pad, -pad * 0.7), egui::Align2::LEFT_BOTTOM, &paper.entry.key, egui::FontId::monospace(11.0 * z), p.accent);
                        }
                        None => {
                            clip.text(sr.center(), egui::Align2::CENTER_CENTER, "Paper removed from the library", egui::FontId::proportional(12.0 * z), p.muted);
                        }
                    }
                }
            }
        }

        // Outline of the item under the pointer, so it's clear what a click
        // would pick.
        let idle = self.board_ui.drag.is_none() && self.board_ui.tool == BoardTool::Select;
        if idle
            && let Some(q) = ui.input(|i| i.pointer.hover_pos()).filter(|q| rect.contains(*q))
            && let Some(id) = board.pick(view.to_board(q), tol)
            && !self.board_ui.selected.contains(&id)
            && let Some(it) = board.get(id)
        {
            painter.rect_stroke(view.rect(&it.frame()).expand(SELECT_PAD / 2.0), 3.0, Stroke::new(1.0, p.accent.gamma_multiply(0.6)), egui::StrokeKind::Outside);
        }

        // Selection box with resize handles (or the two ends of an arrow).
        let mut sel_ui = SelectionUi::default();
        let selected: Vec<&Item> = self.board_ui.selected.iter().filter_map(|id| board.get(*id)).collect();
        let handle_at = |c: Pos2, round: bool| {
            let h = Rect::from_center_size(c, Vec2::splat(HANDLE_SIZE));
            if round {
                painter.circle_filled(c, HANDLE_SIZE / 2.0, p.surface);
                painter.circle_stroke(c, HANDLE_SIZE / 2.0, Stroke::new(1.5, p.accent));
            } else {
                painter.rect_filled(h, 2.0, p.surface);
                painter.rect_stroke(h, 2.0, Stroke::new(1.5, p.accent), egui::StrokeKind::Inside);
            }
            h.expand(4.0)
        };
        let resizing = matches!(self.board_ui.drag, Some(Drag::Resize { .. }) | Some(Drag::ArrowEnd { .. }));
        let moving = matches!(self.board_ui.drag, Some(Drag::Move { .. }));
        match selected.as_slice() {
            [] => {}
            [it] if matches!(it.kind, ItemKind::Arrow { .. }) => {
                if let ItemKind::Arrow { from, to, .. } = it.kind {
                    let (a, b) = (view.to_screen(from), view.to_screen(to));
                    painter.line_segment([a, b], Stroke::new(1.0, p.accent.gamma_multiply(0.5)));
                    sel_ui.grips.push((Grip::ArrowEnd { id: it.id, end: false }, handle_at(a, true)));
                    sel_ui.grips.push((Grip::ArrowEnd { id: it.id, end: true }, handle_at(b, true)));
                    sel_ui.frame = Some(Rect::from_two_pos(a, b).expand(SELECT_PAD));
                }
            }
            items => {
                if items.len() > 1 {
                    for it in items {
                        painter.rect_stroke(view.rect(&it.frame()), 2.0, Stroke::new(1.0, p.accent.gamma_multiply(0.5)), egui::StrokeKind::Outside);
                    }
                }
                let frame = items.iter().map(|i| i.frame()).reduce(|a, b| a.union(&b)).expect("not empty");
                let sr = view.rect(&frame).expand(SELECT_PAD);
                painter.rect_stroke(sr, 2.0, Stroke::new(1.5, p.accent), egui::StrokeKind::Middle);
                sel_ui.frame = Some(sr);
                if !moving || resizing {
                    // Text scales as a whole, from its corners; small boxes
                    // keep only their corners too, so the handles don't crowd.
                    let only_text = items.iter().all(|i| matches!(i.kind, ItemKind::Text { .. }));
                    let handles: &[Handle] = if only_text || sr.width().min(sr.height()) < 40.0 { &Handle::CORNERS } else { &Handle::ALL };
                    let screen_box = BRect { min: [sr.min.x, sr.min.y], max: [sr.max.x, sr.max.y] };
                    for h in handles {
                        let [x, y] = h.pos(&screen_box);
                        sel_ui.grips.push((Grip::Box(*h), handle_at(pos2(x, y), false)));
                    }
                }
            }
        }

        // Preview of what is being drawn.
        let ui_color = ink(&p, self.board_ui.color);
        let w = (self.board_ui.width * view.zoom).max(1.0);
        match &self.board_ui.drag {
            Some(Drag::Draw { points }) if points.len() > 1 => {
                painter.add(PathShape::line(points.iter().map(|q| view.to_screen(*q)).collect(), Stroke::new(w, ui_color)));
            }
            Some(Drag::Shape { start, end }) => {
                let (a, b) = (view.to_screen(*start), view.to_screen(*end));
                match self.board_ui.tool {
                    BoardTool::Rect => {
                        painter.rect_stroke(Rect::from_two_pos(a, b), 3.0 * view.zoom, Stroke::new(w, ui_color), egui::StrokeKind::Middle);
                    }
                    BoardTool::Ellipse => {
                        let r = Rect::from_two_pos(a, b);
                        painter.add(egui::Shape::ellipse_stroke(r.center(), r.size() / 2.0, Stroke::new(w, ui_color)));
                    }
                    _ => {
                        painter.line_segment([a, b], Stroke::new(w, ui_color));
                        if (b - a).length() > 2.0 {
                            let head = arrow_head(a, b, (8.0 + self.board_ui.width * 2.0) * view.zoom);
                            painter.add(egui::Shape::convex_polygon(head.to_vec(), ui_color, Stroke::NONE));
                        }
                    }
                }
            }
            Some(Drag::Marquee { start, end, .. }) => {
                let r = Rect::from_two_pos(view.to_screen(*start), view.to_screen(*end));
                painter.rect_filled(r, 2.0, p.accent_soft);
                painter.rect_stroke(r, 2.0, Stroke::new(1.0, p.accent), egui::StrokeKind::Inside);
            }
            _ => {}
        }

        // Inline text editor for notes and text.
        let mut stop_editing = false;
        if let Some(edit_id) = self.board_ui.editing {
            let zoom = view.zoom;
            let focus = std::mem::take(&mut self.board_ui.focus_editor);
            let board = self.boards.active_mut().expect("active board");
            if let Some(it) = board.get_mut(edit_id) {
                let color = ink(&p, it.color);
                let (area, font, text_color) = match &it.kind {
                    ItemKind::Note { rect: r, .. } => (view.rect(r).shrink(10.0 * zoom), NOTE_FONT * zoom, NOTE_TEXT),
                    ItemKind::Text { pos, size, .. } => {
                        let b = it.bounds();
                        let min = view.to_screen(*pos);
                        (Rect::from_min_size(min, vec2((b.width() * zoom).max(220.0), (b.height() * zoom).max(size * zoom * 1.4))), size * zoom, color)
                    }
                    _ => (Rect::NOTHING, 14.0, color),
                };
                if let Some(text) = it.text_mut() {
                    let edit = egui::TextEdit::multiline(text)
                        .frame(egui::Frame::NONE)
                        .font(egui::FontId::proportional(font))
                        .text_color(text_color)
                        .background_color(Color32::TRANSPARENT)
                        .desired_width(area.width())
                        .hint_text("Type…");
                    let r = ui.put(area, edit);
                    if focus {
                        r.request_focus();
                    }
                    if r.changed() {
                        self.board_ui.dirty = Some(Instant::now());
                    }
                    if r.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        stop_editing = true;
                    }
                }
            } else {
                stop_editing = true;
            }
        }
        if stop_editing {
            self.finish_text_edit();
        }
        if !measured.is_empty()
            && let Some(b) = self.boards.active_mut()
        {
            for (id, m) in measured {
                if let Some(it) = b.get_mut(id) {
                    it.measured = Some(m);
                }
            }
        }

        self.board_input(ui, &resp, rect, &view, tol, &sel_ui);
    }
}
