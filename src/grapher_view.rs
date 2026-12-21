//! The function grapher's page: the functions and their colours on the
//! left, the plot (drag to pan, scroll to zoom) on the right, and the TikZ
//! export.

use crate::app::WsState;
use crate::grapher::{self, Graph, Kind, LineStyle, Rgb, Window};
use crate::icons::{self, Icon};
use crate::theme;
use egui::{Color32, Pos2, Rect, RichText, Stroke, pos2, vec2};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct GraphUi {
    /// When the graph last changed (saved after a short delay).
    pub dirty: Option<Instant>,
    /// The grapher file could not be read: don't overwrite it.
    pub locked: Option<String>,
}

impl GraphUi {
    pub fn with_lock(locked: Option<String>) -> Self {
        GraphUi { dirty: None, locked }
    }
}

fn rgb(c: Rgb) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// The default window, as tall as the picture's shape asks.
pub fn default_window(aspect: f32) -> Window {
    let half_h = 5.0 / aspect.max(0.05) as f64;
    Window { x_min: -5.0, x_max: 5.0, y_min: -half_h, y_max: half_h }
}

/// Plane ↔ screen mapping for one plot rectangle.
struct Map {
    rect: Rect,
    w: Window,
}

impl Map {
    fn to_screen(&self, p: [f64; 2]) -> Pos2 {
        let x = self.rect.left() as f64 + (p[0] - self.w.x_min) / self.w.width() * self.rect.width() as f64;
        let y = self.rect.bottom() as f64 - (p[1] - self.w.y_min) / self.w.height() * self.rect.height() as f64;
        pos2(x as f32, y as f32)
    }
    fn to_plane(&self, s: Pos2) -> [f64; 2] {
        let x = self.w.x_min + (s.x - self.rect.left()) as f64 / self.rect.width() as f64 * self.w.width();
        let y = self.w.y_min + (self.rect.bottom() - s.y) as f64 / self.rect.height() as f64 * self.w.height();
        [x, y]
    }
}

/// The largest rectangle of the given shape inside `outer`, centred.
fn fit(outer: Rect, aspect: f32) -> Rect {
    let mut size = outer.size();
    if size.x / size.y > aspect {
        size.x = size.y * aspect;
    } else {
        size.y = size.x / aspect;
    }
    Rect::from_center_size(outer.center(), size)
}

impl WsState {
    pub fn grapher_path(&self) -> std::path::PathBuf {
        self.ws.meta_dir().join("grapher.json")
    }

    pub fn load_graph(ws: &crate::workspace::Workspace) -> (Graph, Option<String>) {
        match Graph::load(&ws.meta_dir().join("grapher.json")) {
            Ok(g) => (g, None),
            Err(e) => (Graph::default(), Some(e)),
        }
    }

    pub fn save_graph_now(&mut self) {
        if self.graph_ui.locked.is_some() || self.graph_ui.dirty.take().is_none() {
            return;
        }
        if let Err(e) = self.graph.save(&self.grapher_path()) {
            self.toasts.error(format!("Saving the grapher failed: {e}"));
        }
    }

    /// Debounced autosave and the view shortcut; called every frame.
    pub fn tick_graph(&mut self, ctx: &egui::Context) {
        if self.form.is_none() && crate::keymap::pressed(ctx, crate::keymap::Command::ViewGrapher) {
            self.view = crate::app::View::Grapher;
        }
        if let Some(t) = self.graph_ui.dirty {
            if t.elapsed() > Duration::from_millis(800) {
                self.save_graph_now();
            } else {
                ctx.request_repaint_after(Duration::from_millis(850));
            }
        }
    }

    pub fn grapher_view(&mut self, ui: &mut egui::Ui) {
        let p = theme::current(ui);
        let before = self.graph.clone();
        egui::Panel::left("grapher-controls")
            .resizable(true)
            .default_size(300.0)
            .min_size(240.0)
            .frame(egui::Frame::new().fill(p.panel).inner_margin(egui::Margin { left: 12, right: 10, top: 12, bottom: 8 }))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.grapher_controls(ui));
            });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.sunken).inner_margin(16)).show(ui, |ui| {
            if let Some(e) = self.graph_ui.locked.clone() {
                ui.colored_label(p.error, format!("The grapher file could not be read, so it will not be changed until it is fixed:\n{e}"));
                ui.add_space(8.0);
            }
            self.graph_canvas(ui);
        });
        if self.graph != before {
            self.graph_ui.dirty = Some(Instant::now());
        }
    }

    fn grapher_controls(&mut self, ui: &mut egui::Ui) {
        let p = theme::current(ui);
        ui.label(RichText::new("Function grapher").strong().size(15.0));
        ui.label(RichText::new("Type y = …, x = … (a function of y) or just an expression.").small().color(p.muted)).on_hover_text(format!(
            "Operators: + - * / ^ and parentheses; 2x and x sin(x) multiply.\nConstants: pi, e.\nFunctions: {}.\nlog is base 10, ln is natural.",
            grapher::FUNCTIONS.join(", ")
        ));
        ui.add_space(8.0);
        let mut remove = None;
        let n = self.graph.curves.len();
        for (i, c) in self.graph.curves.iter_mut().enumerate() {
            let parsed = grapher::parse_definition(&c.expr);
            egui::Frame::new().fill(p.surface).corner_radius(6.0).inner_margin(8).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    egui::color_picker::color_edit_button_srgb(ui, &mut c.color).on_hover_text("Colour of this curve");
                    // The buttons on the right first, so the text box takes
                    // exactly what is left (and the panel doesn't grow).
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icons::icon_button(ui, Icon::Close, "Remove").clicked() {
                            remove = Some(i);
                        }
                        ui.checkbox(&mut c.visible, "").on_hover_text("Show this curve");
                        let edit = egui::TextEdit::singleline(&mut c.expr).hint_text("y = x^2").font(egui::TextStyle::Monospace).desired_width(ui.available_width());
                        ui.add(edit).on_hover_text("y = f(x), or x = g(y)");
                    });
                });
                match &parsed {
                    Err(e) if !c.expr.trim().is_empty() => {
                        ui.label(RichText::new(e).small().color(p.error));
                    }
                    _ => {}
                }
                ui.horizontal(|ui| {
                    let kind = match &parsed {
                        Ok((Kind::OfY, _)) => "x = g(y)",
                        _ => "y = f(x)",
                    };
                    ui.label(RichText::new(kind).small().color(p.muted));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        egui::ComboBox::from_id_salt(("curve-style", i)).width(74.0).selected_text(c.style.label()).show_ui(ui, |ui| {
                            for s in LineStyle::ALL {
                                ui.selectable_value(&mut c.style, s, s.label());
                            }
                        });
                        ui.add(egui::DragValue::new(&mut c.width).range(0.2..=6.0).speed(0.05).suffix(" pt")).on_hover_text("Line width");
                    });
                });
            });
            if i + 1 < n {
                ui.add_space(6.0);
            }
        }
        if let Some(i) = remove {
            self.graph.curves.remove(i);
        }
        ui.add_space(8.0);
        if icons::secondary_button(ui, Icon::Plus, "Add function").clicked() {
            self.graph.add_curve();
        }

        ui.add_space(16.0);
        ui.label(RichText::new("Look").strong());
        let g = &mut self.graph;
        egui::Grid::new("grapher-look").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            for (label, c) in [("Background", &mut g.background), ("Axes", &mut g.axis_color), ("Grid", &mut g.grid_color)] {
                ui.label(label);
                egui::color_picker::color_edit_button_srgb(ui, c);
                ui.end_row();
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut g.show_grid, "Grid");
            ui.checkbox(&mut g.show_axes, "Axes");
            ui.add_enabled(g.show_axes, egui::Checkbox::new(&mut g.show_ticks, "Numbers"));
        });

        ui.add_space(16.0);
        ui.label(RichText::new("View").strong());
        ui.label(RichText::new("Drag the plot to move it, scroll to zoom, double-click to reset.").small().color(p.muted));
        let mut w = g.window;
        egui::Grid::new("grapher-window").num_columns(4).spacing([6.0, 6.0]).show(ui, |ui| {
            let (sx, sy) = (w.width() / 200.0, w.height() / 200.0);
            ui.label("x from");
            ui.add(egui::DragValue::new(&mut w.x_min).speed(sx).max_decimals(4));
            ui.label("to");
            ui.add(egui::DragValue::new(&mut w.x_max).speed(sx).max_decimals(4));
            ui.end_row();
            ui.label("y from");
            ui.add(egui::DragValue::new(&mut w.y_min).speed(sy).max_decimals(4));
            ui.label("to");
            ui.add(egui::DragValue::new(&mut w.y_max).speed(sy).max_decimals(4));
            ui.end_row();
        });
        if w.is_valid() {
            g.window = w;
        }
        ui.horizontal(|ui| {
            if ui.button("Reset").clicked() {
                g.window = default_window(g.aspect());
            }
            if ui.button("Same scale on both axes").on_hover_text("Change the y range so a unit is as long on both axes (circles look round)").clicked() {
                let cy = (g.window.y_min + g.window.y_max) / 2.0;
                let half = g.window.width() / g.aspect() as f64 / 2.0;
                g.window.y_min = cy - half;
                g.window.y_max = cy + half;
            }
        });

        ui.add_space(16.0);
        ui.label(RichText::new("TikZ").strong());
        ui.horizontal(|ui| {
            ui.label("Size");
            ui.add(egui::DragValue::new(&mut g.width_cm).range(1.0..=40.0).speed(0.1).suffix(" cm"));
            ui.label("×");
            ui.add(egui::DragValue::new(&mut g.height_cm).range(1.0..=40.0).speed(0.1).suffix(" cm"));
        });
        ui.label(RichText::new("The picture draws exactly what the plot shows, in these colours. It needs \\usepackage{tikz}.").small().color(p.muted));
        ui.add_space(4.0);
        let code = grapher::to_tikz(&self.graph);
        ui.horizontal_wrapped(|ui| {
            if icons::accent_button(ui, Icon::Check, "Copy TikZ").clicked() {
                ui.ctx().copy_text(code.clone());
                self.toasts.info("TikZ copied. Paste it into your document; it needs \\usepackage{tikz}.");
            }
            let can_insert = self.editor.active_doc().is_some();
            let insert = ui.add_enabled(can_insert, egui::Button::new("Insert in editor")).on_hover_text("Insert at the cursor of the open file").on_disabled_hover_text("Open a .tex file first");
            if insert.clicked() && self.editor.replace_selection(&code) {
                self.view = crate::app::View::Write;
                self.after_tikz_insert();
            }
            if ui.button("Save as .tex…").clicked() {
                self.save_tikz_file(&code);
            }
        });
        egui::CollapsingHeader::new("Show the code").id_salt("grapher-code").show(ui, |ui| {
            egui::ScrollArea::both().max_height(220.0).id_salt("grapher-code-scroll").show(ui, |ui| {
                ui.add(egui::Label::new(RichText::new(&code).monospace().size(11.0)).wrap_mode(egui::TextWrapMode::Extend));
            });
        });
    }

    /// Remind about the tikz package when the main file doesn't load it.
    fn after_tikz_insert(&mut self) {
        let main = self.ws.main_path();
        let text = self.editor.text_of(&main).map(str::to_string).or_else(|| std::fs::read_to_string(&main).ok()).unwrap_or_default();
        if text.contains("tikz") {
            self.toasts.info("Graph inserted at the cursor");
        } else {
            self.toasts.info("Graph inserted at the cursor. Add \\usepackage{tikz} to the preamble of your main file.");
        }
    }

    fn save_tikz_file(&mut self, code: &str) {
        let Some(dest) = rfd::FileDialog::new().set_title("Save the graph as TikZ").set_directory(&self.ws.root).set_file_name("graph.tex").add_filter("LaTeX", &["tex"]).save_file() else {
            return;
        };
        match crate::fsutil::write_atomic(&dest, code.as_bytes()) {
            Ok(_) => {
                let shown = dest.strip_prefix(&self.ws.root).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_else(|_| crate::new_thesis::pretty_path(&dest));
                self.toasts.info(format!("Saved {shown}. Include it with \\input{{{shown}}}."));
            }
            Err(e) => self.toasts.error(format!("Could not save the graph: {e}")),
        }
    }

    fn graph_canvas(&mut self, ui: &mut egui::Ui) {
        let g = &mut self.graph;
        let outer = ui.available_rect_before_wrap();
        if outer.width() < 20.0 || outer.height() < 20.0 {
            return;
        }
        let rect = fit(outer, g.aspect());
        let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        let cursor = if response.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Crosshair };
        let response = response.on_hover_cursor(cursor).accessible_name("Function plot");
        let map = Map { rect, w: g.window };

        // Interaction: pan, zoom, reset.
        if response.dragged() {
            let d = response.drag_delta();
            g.window.pan(-(d.x as f64) / rect.width() as f64 * g.window.width(), d.y as f64 / rect.height() as f64 * g.window.height());
        }
        if response.double_clicked() {
            g.window = default_window(g.aspect());
        }
        if let Some(pos) = response.hover_pos() {
            let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta()));
            let mut factor = (-(scroll.y as f64) / 300.0).exp();
            if zoom != 1.0 {
                factor /= zoom as f64;
            }
            if (factor - 1.0).abs() > 1e-6 {
                let [cx, cy] = map.to_plane(pos);
                g.window.zoom_at(cx, cy, factor);
            }
        }
        let map = Map { rect, w: g.window };
        let w = g.window;

        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, rgb(g.background));
        let xstep = grapher::nice_step(w.width(), 10.0);
        let ystep = grapher::nice_step(w.height(), 10.0 / g.aspect() as f64);
        let xt = grapher::ticks(w.x_min, w.x_max, xstep);
        let yt = grapher::ticks(w.y_min, w.y_max, ystep);
        if g.show_grid {
            let s = Stroke::new(1.0, rgb(g.grid_color));
            for x in &xt {
                painter.line_segment([map.to_screen([*x, w.y_min]), map.to_screen([*x, w.y_max])], s);
            }
            for y in &yt {
                painter.line_segment([map.to_screen([w.x_min, *y]), map.to_screen([w.x_max, *y])], s);
            }
        }
        let axis = rgb(g.axis_color);
        if g.show_axes {
            let ax_y = 0f64.clamp(w.y_min, w.y_max);
            let ax_x = 0f64.clamp(w.x_min, w.x_max);
            let s = Stroke::new(1.3, axis);
            let (x0, x1) = (map.to_screen([w.x_min, ax_y]), map.to_screen([w.x_max, ax_y]));
            let (y0, y1) = (map.to_screen([ax_x, w.y_min]), map.to_screen([ax_x, w.y_max]));
            painter.line_segment([x0, x1], s);
            painter.line_segment([y0, y1], s);
            // arrow heads
            painter.line_segment([x1, x1 + vec2(-7.0, -4.0)], s);
            painter.line_segment([x1, x1 + vec2(-7.0, 4.0)], s);
            painter.line_segment([y1, y1 + vec2(-4.0, 7.0)], s);
            painter.line_segment([y1, y1 + vec2(4.0, 7.0)], s);
            let font = egui::FontId::proportional(12.0);
            painter.text(x1 + vec2(-6.0, 8.0), egui::Align2::RIGHT_TOP, "x", egui::FontId::new(13.0, egui::FontFamily::Proportional), axis);
            painter.text(y1 + vec2(-8.0, 6.0), egui::Align2::RIGHT_TOP, "y", egui::FontId::new(13.0, egui::FontFamily::Proportional), axis);
            if g.show_ticks {
                for x in xt.iter().filter(|x| **x != 0.0 && (w.x_max - **x) > xstep * 0.3 && (**x - w.x_min) > xstep * 0.3) {
                    let at = map.to_screen([*x, ax_y]);
                    painter.line_segment([at + vec2(0.0, -3.0), at + vec2(0.0, 3.0)], s);
                    painter.text(at + vec2(0.0, 5.0), egui::Align2::CENTER_TOP, grapher::fmt_num(*x), font.clone(), axis);
                }
                for y in yt.iter().filter(|y| **y != 0.0 && (w.y_max - **y) > ystep * 0.3 && (**y - w.y_min) > ystep * 0.3) {
                    let at = map.to_screen([ax_x, *y]);
                    painter.line_segment([at + vec2(-3.0, 0.0), at + vec2(3.0, 0.0)], s);
                    painter.text(at + vec2(-6.0, 0.0), egui::Align2::RIGHT_CENTER, grapher::fmt_num(*y), font.clone(), axis);
                }
            }
        }

        let samples = (rect.width().max(rect.height()) as usize * 2).clamp(200, 4000);
        let hover = response.hover_pos().filter(|_| !response.dragged());
        let mut readouts: Vec<(Color32, String)> = Vec::new();
        for c in g.curves.iter().filter(|c| c.visible) {
            let Ok((kind, expr)) = grapher::parse_definition(&c.expr) else { continue };
            let color = rgb(c.color);
            let stroke = Stroke::new(c.width * 1.33, color);
            for seg in grapher::sample(&expr, kind, &w, samples) {
                let pts: Vec<Pos2> = seg.iter().map(|q| map.to_screen(*q)).collect();
                match c.style {
                    LineStyle::Solid => {
                        painter.add(egui::epaint::PathShape::line(pts, stroke));
                    }
                    LineStyle::Dashed => {
                        painter.extend(egui::Shape::dashed_line(&pts, stroke, 8.0, 5.0));
                    }
                    LineStyle::Dotted => {
                        painter.extend(egui::Shape::dotted_line(&pts, color, 4.0, stroke.width * 0.6));
                    }
                }
            }
            // The curve's value under the cursor.
            if let Some(h) = hover {
                let [hx, hy] = map.to_plane(h);
                let (t, v) = match kind {
                    Kind::OfX => (hx, expr.eval(hx)),
                    Kind::OfY => (hy, expr.eval(hy)),
                };
                if v.is_finite() {
                    let q = if kind == Kind::OfX { [t, v] } else { [v, t] };
                    let s = map.to_screen(q);
                    if rect.contains(s) {
                        painter.circle_filled(s, 3.5, color);
                        let text = match kind {
                            Kind::OfX => format!("y = {}", grapher::fmt_num(v)),
                            Kind::OfY => format!("x = {}", grapher::fmt_num(v)),
                        };
                        readouts.push((color, text));
                    }
                }
            }
        }
        if let Some(h) = hover {
            let [hx, hy] = map.to_plane(h);
            let font = egui::FontId::monospace(12.0);
            let mut lines = vec![(axis, format!("({}, {})", grapher::fmt_num(hx), grapher::fmt_num(hy)))];
            lines.extend(readouts);
            let mut at = rect.left_top() + vec2(8.0, 8.0);
            let bg = rgb(g.background).gamma_multiply(0.9);
            for (color, text) in lines {
                let galley = painter.layout_no_wrap(text, font.clone(), color);
                let r = Rect::from_min_size(at, galley.size()).expand(3.0);
                painter.rect_filled(r, 3.0, bg);
                painter.galley(at, galley, color);
                at.y += 16.0;
            }
        }
        let p = theme::current(ui);
        ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.0, p.border), egui::StrokeKind::Outside);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plot_keeps_the_picture_shape() {
        let r = fit(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 300.0)), 4.0 / 3.0);
        assert!((r.width() / r.height() - 4.0 / 3.0).abs() < 1e-4);
        assert_eq!(r.height(), 300.0);
    }

    #[test]
    fn screen_and_plane_round_trip() {
        let m = Map { rect: Rect::from_min_size(pos2(10.0, 20.0), vec2(400.0, 300.0)), w: Window::default() };
        let s = m.to_screen([1.0, 2.0]);
        let q = m.to_plane(s);
        assert!((q[0] - 1.0).abs() < 1e-4 && (q[1] - 2.0).abs() < 1e-4);
        assert_eq!(m.to_screen([-5.0, -3.75]), pos2(10.0, 320.0));
    }
}
