//! The viewer's frame: the pages, scrolling and zoom, the annotation tools and
//! the annotations drawn over the pages.

use super::*;

impl PdfViewer {
    /// Show the viewer. Pass the paper to enable annotation display and tools.
    pub fn show(&mut self, ui: &mut egui::Ui, mut paper: Option<&mut Paper>) -> PdfResponse {
        let mut resp = PdfResponse::default();
        if let Some(p) = ui.input(|i| i.pointer.any_pressed().then(|| i.pointer.press_origin()).flatten()) {
            self.active = ui.max_rect().contains(p);
        }
        self.poll(ui.ctx(), &mut resp);
        let annotating = paper.is_some();
        if annotating == (self.tool == Tool::Todo) {
            self.tool = Tool::Browse;
        }
        self.toolbar(ui, annotating, ui.available_width());
        resp.annotations_changed |= self.mouse_tool_keys(ui.ctx(), paper.as_deref_mut());
        if matches!(self.tool, Tool::Highlight | Tool::Select) {
            // These select text, so they need to know where it is.
            self.find.poll(ui.ctx(), self.path.as_deref(), self.generation);
        }
        if self.find.open
            && let Some(target) = self.find.bar(ui, self.path.as_deref(), self.generation, self.current_page)
        {
            self.pending_scroll = Some(target);
        }
        ui.separator();

        if let Some(err) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, err);
            return resp;
        }
        if self.path.is_none() {
            ui.centered_and_justified(|ui| ui.weak("No PDF"));
            return resp;
        }
        if self.sizes.is_empty() {
            ui.centered_and_justified(|ui| ui.spinner());
            return resp;
        }

        let avail = ui.available_size();
        let max_w = self.sizes.iter().map(|s| s.x).fold(1.0, f32::max);
        if self.fit_width {
            self.zoom = ((avail.x - 2.0 * PAGE_GAP - 14.0) / max_w).clamp(0.2, 6.0);
        }

        // Ctrl/Cmd + scroll or pinch zoom while hovering.
        let hover = ui.rect_contains_pointer(Rect::from_min_size(ui.cursor().min, avail));
        let zoom_delta = if hover { ui.input(|i| i.zoom_delta()) } else { 1.0 };
        let old_zoom = self.zoom;
        if (zoom_delta - 1.0).abs() > 1e-3 {
            self.zoom = (self.zoom * zoom_delta).clamp(0.2, 6.0);
            self.fit_width = false;
        }

        let zoom = self.zoom;
        let (tops, total_h) = page_tops(&self.sizes, zoom);
        let content_w = max_w * zoom + 2.0 * PAGE_GAP;

        let mut area = egui::ScrollArea::both().id_salt(self.id).auto_shrink([false, false]);
        // The hand tool drags the document, with a mouse too (egui's default is
        // touch screens only). The other tools draw with the drag instead.
        let browsing = matches!(self.tool, Tool::Browse | Tool::Todo);
        let drag = if browsing { egui::scroll_area::DragScroll::Always } else { egui::scroll_area::DragScroll::Never };
        area = area.scroll_source(egui::scroll_area::ScrollSource { drag, ..Default::default() }).on_drag_cursor(egui::CursorIcon::Grabbing);
        if let Some((page, y)) = self.pending_scroll.take() {
            if let Some(top) = tops.get(page) {
                area = area.vertical_scroll_offset((top + y * zoom - avail.y / 2.5).max(0.0));
                let left = (content_w.max(avail.x) - self.sizes[page].x * zoom) / 2.0;
                if let Some(x) = self.scroll_x_to_link(left, avail.x) {
                    area = area.horizontal_scroll_offset(x);
                }
            }
        } else if (zoom - old_zoom).abs() > 1e-4 && old_zoom > 0.0 {
            // Keep the same part of the document in view while zooming.
            area = area.scroll_offset(self.last_offset * (zoom / old_zoom));
        }

        let ppp = ui.ctx().pixels_per_point();
        let pdf_id = self.id;
        let mut link_click = None;
        let out = area.show_viewport(ui, |ui, viewport| {
            // When browsing, drags are left to the scroll area behind the pages.
            let sense = if browsing { Sense::click() } else { Sense::click_and_drag() };
            let (rect, response) = ui.allocate_exact_size(vec2(content_w.max(viewport.width()), total_h), sense);
            let origin = rect.min;
            let painter = ui.painter_at(rect);
            let x_center = rect.width() / 2.0;
            let page_rect = |i: usize| -> Rect {
                let s = self.sizes[i] * zoom;
                Rect::from_min_size(origin + vec2(x_center - s.x / 2.0, tops[i]), s)
            };

            let Some((first, last)) = visible_pages(&tops, &self.sizes, zoom, viewport.min.y, viewport.max.y) else { return };
            // Current page = page at the viewport's upper third.
            let probe = viewport.min.y + viewport.height() / 3.0;
            self.current_page = tops.iter().rposition(|t| *t <= probe).unwrap_or(first);

            if self.last_retain != Some((first, last)) {
                let _ = self.tx.send(Cmd::Retain { generation: self.generation, first, last });
                self.last_retain = Some((first, last));
            }
            let lo = first.saturating_sub(KEEP_MARGIN);
            let hi = last + KEEP_MARGIN;
            self.textures.retain(|p, _| *p >= lo && *p <= hi);

            let render_lo = first.saturating_sub(1);
            let render_hi = (last + 1).min(self.sizes.len() - 1);
            for i in (render_lo..=render_hi).rev() {
                let scale = quantize_scale(zoom * ppp, self.sizes[i]);
                let fresh = self.textures.get(&i).is_some_and(|t| t.generation == self.generation && (t.scale - scale).abs() < 1e-3);
                let key = (self.generation, i, scale.to_bits());
                if !fresh && !self.requested.contains(&key) {
                    self.requested.insert(key);
                    let _ = self.tx.send(Cmd::Render { generation: self.generation, page: i, scale });
                }
            }

            for i in first..=last {
                let r = page_rect(i);
                painter.rect_filled(r.expand(1.0), 0.0, Color32::from_gray(120));
                match self.textures.get(&i) {
                    Some(t) => {
                        painter.image(t.texture.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    }
                    None => {
                        painter.rect_filled(r, 0.0, Color32::WHITE);
                        painter.text(r.center(), egui::Align2::CENTER_CENTER, format!("{}", i + 1), egui::FontId::proportional(24.0), Color32::LIGHT_GRAY);
                    }
                }
                if let Some(p) = paper.as_deref() {
                    self.paint_comments(&painter, i, r, zoom);
                    draw_annotations(&painter, p, i, r, zoom, self.editing);
                }
                self.selected.paint(&painter, self.find.page_text(i), i, r, zoom);
                self.find.paint(&painter, i, r, zoom);
                self.paint_mark(&painter, i, r, zoom);
            }

            // Forward-search flash marker.
            if let Some((page, y, t0)) = self.flash {
                let age = t0.elapsed().as_secs_f32();
                if age > 1.5 || page >= self.sizes.len() {
                    self.flash = None;
                } else {
                    paint_flash(&painter, page_rect(page), y * zoom, age);
                    ui.ctx().request_repaint();
                }
            }

            // ----- interaction -----
            let page_under = |pos: Pos2| -> Option<(usize, f32, f32)> {
                (first..=last).find_map(|i| {
                    let r = page_rect(i);
                    r.contains(pos).then_some((i, (pos.x - r.min.x) / zoom, (pos.y - r.min.y) / zoom))
                })
            };
            let modifiers = ui.input(|i| i.modifiers);
            let pointer = response.interact_pointer_pos().or_else(|| response.hover_pos());
            let tol = 4.0 / zoom;

            // The hand and the mouse follow links (⌘-click goes to the source instead).
            let link = pointer.filter(|_| matches!(self.tool, Tool::Browse | Tool::Select) && !self.selected.dragging() && !modifiers.command && !modifiers.ctrl).and_then(page_under).and_then(|at| self.link_at(at, paper.as_deref()));
            let again = response.double_clicked() || response.triple_clicked();
            let on_link = link.is_some() || (again && self.followed_link);
            if response.clicked()
                && !on_link
                && let Some(pos) = pointer {
                    self.reading = None;
                    if let Some((page, x, y)) = page_under(pos) {
                        if modifiers.command || modifiers.ctrl {
                            resp.sync_click = Some((page, x, y));
                        } else if self.tool == Tool::Todo {
                            resp.todo_click = Some((page, x, y));
                        } else if let Some(p) = paper.as_deref_mut() {
                            match self.tool {
                                Tool::Sticky => {
                                    let id = p.add_annotation(
                                        page,
                                        self.color,
                                        AnnotationKind::Sticky { pos: [x - STICKY_SIZE / 2.0, y - STICKY_SIZE / 2.0] },
                                        String::new(),
                                    );
                                    self.editing = Some(id);
                                    self.focus_editor = true;
                                    resp.annotations_changed = true;
                                }
                                Tool::Eraser => {
                                    if let Some(id) = p.annotation_at(page, x, y, tol) {
                                        p.remove_annotation(id);
                                        resp.annotations_changed = true;
                                    }
                                }
                                _ => {
                                    let hit = p.annotation_at(page, x, y, tol);
                                    self.editing = hit;
                                    // Below Spine's own annotations, the comments of the PDF.
                                    self.reading = if hit.is_none() { self.comment_at((page, x, y)) } else { None };
                                    // With the mouse tool, Delete is for the annotation.
                                    self.focus_editor = hit.is_some() && self.tool != Tool::Select;
                                }
                            }
                        }
                    } else {
                        self.editing = None;
                    }
                }
            // In the thesis preview (no paper to annotate), a double-click
            // jumps to the source, like Overleaf.
            if !annotating && self.tool != Tool::Todo
                && response.double_clicked()
                && !self.followed_link
                && let Some(hit) = pointer.and_then(page_under)
            {
                resp.sync_click = Some(hit);
            }

            if self.tool == Tool::Select {
                let pages: Vec<_> = (first..=last).map(|i| (i, page_rect(i))).collect();
                self.selected.interact(ui, &response, &self.find, &pages, zoom, on_link);
                if self.active {
                    self.selected.copy_key(ui.ctx(), &self.find);
                }
                if again {
                    (self.editing, self.reading) = (None, None); // the word was meant, not the highlight on it
                }
            }

            // The highlighter starts where the button went down: by the time it
            // counts as a drag, the pointer is a few characters further.
            let started_at = if self.tool == Tool::Highlight { ui.input(|i| i.pointer.press_origin()).or(pointer) } else { pointer };
            if response.drag_started()
                && let Some((page, x, y)) = started_at.and_then(page_under) {
                    let text = self.find.page_text(page).filter(|t| select::over_text(t, Pos2::new(x, y), TEXT_TOLERANCE));
                    self.drag = match self.tool {
                        Tool::Highlight if annotating && let Some(at) = text.and_then(|t| select::caret_at(t, Pos2::new(x, y))) => {
                            Some(Drag::Text { page, anchor: at, current: at })
                        }
                        Tool::Highlight if annotating => Some(Drag::Highlight { page, start: Pos2::new(x, y), current: Pos2::new(x, y) }),
                        Tool::Pen if annotating => Some(Drag::Ink { page, points: vec![[x, y]] }),
                        _ => None,
                    };
                }
            if response.dragged() {
                if let Some(pos) = pointer {
                    match &mut self.drag {
                        Some(Drag::Highlight { page, current, .. }) => {
                            let r = page_rect(*page);
                            *current = Pos2::new(((pos.x - r.min.x) / zoom).clamp(0.0, r.width() / zoom), ((pos.y - r.min.y) / zoom).clamp(0.0, r.height() / zoom));
                        }
                        Some(Drag::Text { page, current, .. }) => {
                            let at = ((pos - page_rect(*page).min) / zoom).to_pos2();
                            if let Some(caret) = self.find.page_text(*page).and_then(|t| select::caret_at(t, at)) {
                                *current = caret;
                            }
                        }
                        Some(Drag::Ink { page, points }) => {
                            let r = page_rect(*page);
                            points.push([((pos.x - r.min.x) / zoom).clamp(0.0, r.width() / zoom), ((pos.y - r.min.y) / zoom).clamp(0.0, r.height() / zoom)]);
                        }
                        _ => {}
                    }
                }
                if self.tool == Tool::Eraser
                    && let (Some(p), Some((page, x, y))) = (paper.as_deref_mut(), pointer.and_then(page_under))
                        && let Some(id) = p.annotation_at(page, x, y, tol) {
                            p.remove_annotation(id);
                            resp.annotations_changed = true;
                        }
            }
            // Live preview of the stroke / box being drawn.
            match &self.drag {
                Some(Drag::Highlight { page, start, current }) => {
                    let r = page_rect(*page);
                    let a = r.min + start.to_vec2() * zoom;
                    let b = r.min + current.to_vec2() * zoom;
                    painter.rect_filled(Rect::from_two_pos(a, b), 0.0, highlight_fill(self.color));
                }
                Some(Drag::Text { page, anchor, current }) => {
                    if let Some(t) = self.find.page_text(*page) {
                        for b in select::selection(t, *anchor, *current) {
                            painter.rect_filled(on_screen(&b, page_rect(*page), zoom), 1.0, highlight_fill(self.color));
                        }
                    }
                }
                Some(Drag::Ink { page, points }) => {
                    let r = page_rect(*page);
                    let pts: Vec<Pos2> = points.iter().map(|p| r.min + vec2(p[0], p[1]) * zoom).collect();
                    painter.add(egui::Shape::line(pts, Stroke::new(1.5 * zoom, rgb(self.color))));
                }
                _ => {}
            }
            if response.drag_stopped() {
                if let (Some(drag), Some(p)) = (self.drag.take(), paper.as_deref_mut()) {
                    match drag {
                        Drag::Highlight { page, start, current } => {
                            let rect = library::normalize_rect([start.x, start.y, current.x, current.y]);
                            if rect[2] - rect[0] > 2.0 && rect[3] - rect[1] > 2.0 {
                                p.add_annotation(page, self.color, AnnotationKind::Highlight { rect, lines: Vec::new() }, String::new());
                                resp.annotations_changed = true;
                            }
                        }
                        Drag::Text { page, anchor, current } => {
                            let lines = self.find.page_text(page).map(|t| select::selection(t, anchor, current)).unwrap_or_default();
                            if !lines.is_empty() {
                                p.add_annotation(page, self.color, AnnotationKind::Highlight { rect: select::around(&lines), lines }, String::new());
                                resp.annotations_changed = true;
                            }
                        }
                        Drag::Ink { page, points } => {
                            let points = simplify_stroke(&points, 0.75);
                            if points.len() >= 2 {
                                p.add_annotation(page, self.color, AnnotationKind::Ink { points, width: 1.5 }, String::new());
                                resp.annotations_changed = true;
                            }
                        }
                    }
                }
                self.drag = None;
            }

            if response.clicked() {
                link_click = Some((link.clone(), again));
            }

            // Hover tooltips for notes / commented highlights.
            let mut tooltip: Option<String> = None;
            if let (Some(p), Some(pos)) = (paper.as_deref(), response.hover_pos())
                && self.drag.is_none() && self.editing.is_none()
                    && let Some((page, x, y)) = page_under(pos)
                        && let Some(a) = p.annotation_at(page, x, y, tol).and_then(|id| p.annotations.iter().find(|a| a.id == id))
                            && !a.text.is_empty() {
                                tooltip = Some(a.text.clone());
                            }
            let comment = response.hover_pos().filter(|_| annotating && self.drag.is_none() && self.editing.is_none()).and_then(page_under).and_then(|at| self.comment_tooltip(at));
            let on_comment = comment.is_some();
            tooltip = tooltip.or(comment);
            if let Some(links::Target::Web(url)) = &link {
                tooltip.get_or_insert_with(|| url.clone());
            }
            let selects_text = match &self.drag {
                Some(d) => matches!(d, Drag::Text { .. }),
                None => {
                    self.selected.dragging() || matches!(self.tool, Tool::Highlight | Tool::Select)
                        && response.hover_pos().and_then(page_under).is_some_and(|(page, x, y)| {
                            self.find.page_text(page).is_some_and(|t| select::over_text(t, Pos2::new(x, y), TEXT_TOLERANCE))
                        })
                }
            };
            let cursor = match self.tool {
                _ if link.is_some() => egui::CursorIcon::PointingHand,
                Tool::Browse if on_comment => egui::CursorIcon::PointingHand,
                // Nothing to drag when the whole document fits.
                Tool::Browse if rect.width() > viewport.width() + 0.5 || rect.height() > viewport.height() + 0.5 => egui::CursorIcon::Grab,
                Tool::Highlight | Tool::Select if selects_text => egui::CursorIcon::Text,
                Tool::Highlight | Tool::Pen => egui::CursorIcon::Crosshair,
                Tool::Sticky | Tool::Todo => egui::CursorIcon::Cell,
                Tool::Eraser => egui::CursorIcon::NotAllowed,
                _ => egui::CursorIcon::Default,
            };
            if response.hovered() {
                ui.ctx().set_cursor_icon(cursor);
            }
            if let Some(text) = tooltip {
                response.clone().on_hover_text_at_pointer(text);
            }

            if annotating && self.comment_card(ui, page_rect) {
                self.reading = None;
            }

            if let Some(page) = self.todo.as_ref().map(|d| d.at.0).filter(|p| *p < self.sizes.len()) {
                resp.todo = todo::popup(ui, &mut self.todo, page_rect(page), zoom);
            }

            // Popup editor for the selected annotation, anchored to it.
            if let (Some(id), Some(p)) = (self.editing, paper) {
                if let Some(a) = p.annotations.iter().find(|a| a.id == id) {
                    let page = a.page;
                    if page < self.sizes.len() {
                        let anchor = comments::beside(a.bounds(), page_rect(page), zoom, ui.clip_rect());
                        let (close, changed) = annotation_editor(ui.ctx(), pdf_id.with(("ed", id)), anchor, p, id, &mut self.focus_editor, &mut resp.quote);
                        resp.annotations_changed |= changed;
                        if close {
                            self.editing = None;
                        }
                    }
                } else {
                    self.editing = None;
                }
            }
        });
        self.last_offset = out.state.clamped_offset();
        if let Some((link, again)) = link_click {
            self.click_link(ui.ctx(), link, again);
        }
        resp
    }
}

pub(super) fn draw_annotations(painter: &egui::Painter, paper: &Paper, page: usize, r: Rect, zoom: f32, editing: Option<u64>) {
    for a in paper.annotations.iter().filter(|a| a.page == page) {
        let selected = editing == Some(a.id);
        match &a.kind {
            AnnotationKind::Highlight { rect, lines } => {
                let boxes = if lines.is_empty() { std::slice::from_ref(rect) } else { lines };
                for b in boxes {
                    let rr = on_screen(b, r, zoom);
                    painter.rect_filled(rr, 1.0, highlight_fill(a.color));
                    if selected {
                        painter.rect_stroke(rr, 1.0, Stroke::new(1.5, rgb(a.color)), egui::StrokeKind::Outside);
                    }
                }
                if !a.text.is_empty() {
                    // little speech-bubble marker for commented highlights
                    painter.circle_filled(on_screen(&boxes[0], r, zoom).right_top(), 4.0, rgb(a.color));
                }
            }
            AnnotationKind::Ink { points, width } => {
                let pts: Vec<Pos2> = points.iter().map(|p| r.min + vec2(p[0], p[1]) * zoom).collect();
                let w = if selected { width * zoom + 2.0 } else { width * zoom };
                painter.add(egui::Shape::line(pts, Stroke::new(w, rgb(a.color))));
            }
            AnnotationKind::Sticky { pos } => {
                let rr = Rect::from_min_size(r.min + vec2(pos[0], pos[1]) * zoom, vec2(STICKY_SIZE, STICKY_SIZE) * zoom);
                comments::paint_sticky(painter, rr.min, zoom, a.color);
                if selected {
                    painter.rect_stroke(rr, 2.0, Stroke::new(2.0, Color32::BLACK), egui::StrokeKind::Outside);
                }
            }
        }
    }
}

/// Floating editor for one annotation. Returns (close requested, changed).
pub(super) fn annotation_editor(ctx: &egui::Context, id: egui::Id, pos: Pos2, paper: &mut Paper, ann_id: u64, focus: &mut bool, quote: &mut Option<u64>) -> (bool, bool) {
    let mut close = false;
    let mut changed = false;
    let mut delete = false;
    egui::Area::new(id).fixed_pos(pos).order(egui::Order::Foreground).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_width(280.0);
            let Some(a) = paper.annotation_mut(ann_id) else { return };
            ui.horizontal(|ui| {
                ui.strong(a.kind_label());
                ui.weak(format!("p. {}", a.page + 1));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("✖").on_hover_text("Close (Esc)").clicked() {
                        close = true;
                    }
                });
            });
            let hint = if matches!(a.kind, AnnotationKind::Sticky { .. }) { "Write your note…" } else { "Add a comment…" };
            let te = ui.add(egui::TextEdit::multiline(&mut a.text).hint_text(hint).desired_rows(4).desired_width(f32::INFINITY));
            if *focus {
                te.request_focus();
                *focus = false;
            }
            crate::library_view::text_field(&te, crate::library_view::Field::Comment(ann_id));
            changed |= te.changed();
            ui.horizontal(|ui| {
                for (name, c) in ANNOTATION_COLORS {
                    let (rect, r) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::click());
                    ui.painter().circle_filled(rect.center(), 6.0, rgb(c));
                    if a.color == c {
                        ui.painter().circle_stroke(rect.center(), 7.5, Stroke::new(1.5, ui.visuals().strong_text_color()));
                    }
                    if r.on_hover_text(name).clicked() {
                        a.color = c;
                        changed = true;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("🗑 Delete").clicked() {
                        delete = true;
                    }
                });
            });
            quote::send_button(ui, a, quote);
        });
    });
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        close = true;
    }
    if delete {
        paper.remove_annotation(ann_id);
        changed = true;
        close = true;
    } else if changed {
        paper.touch();
    }
    (close, changed)
}
