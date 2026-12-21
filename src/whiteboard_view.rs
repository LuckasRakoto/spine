//! The whiteboard view: a list of boards on the left and an infinite canvas
//! with pen, sticky notes, text, shapes, arrows and cards for library papers.

use crate::app::WsState;
use crate::icons::{self, Icon};
use crate::theme::{self, Palette};
use crate::whiteboard::{self, BRect, Handle, Item, ItemKind, Point, Whiteboards};
use egui::epaint::PathShape;
use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2, pos2, vec2};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardTool {
    Select,
    Hand,
    Pen,
    Note,
    Text,
    Rect,
    Ellipse,
    Arrow,
    Eraser,
}

impl BoardTool {
    pub const ALL: [BoardTool; 9] = [
        BoardTool::Select,
        BoardTool::Hand,
        BoardTool::Pen,
        BoardTool::Note,
        BoardTool::Text,
        BoardTool::Rect,
        BoardTool::Ellipse,
        BoardTool::Arrow,
        BoardTool::Eraser,
    ];

    pub fn label(self) -> &'static str {
        match self {
            BoardTool::Select => "Select and move",
            BoardTool::Hand => "Hand (move the view)",
            BoardTool::Pen => "Pen",
            BoardTool::Note => "Sticky note",
            BoardTool::Text => "Text",
            BoardTool::Rect => "Rectangle",
            BoardTool::Ellipse => "Ellipse",
            BoardTool::Arrow => "Arrow",
            BoardTool::Eraser => "Eraser",
        }
    }

    pub fn key(self) -> egui::Key {
        use egui::Key;
        match self {
            BoardTool::Select => Key::V,
            BoardTool::Hand => Key::H,
            BoardTool::Pen => Key::P,
            BoardTool::Note => Key::N,
            BoardTool::Text => Key::T,
            BoardTool::Rect => Key::R,
            BoardTool::Ellipse => Key::O,
            BoardTool::Arrow => Key::A,
            BoardTool::Eraser => Key::E,
        }
    }

    fn hint(self) -> &'static str {
        match self {
            BoardTool::Select => {
                "Click to select (Shift adds), drag to move, drag empty space to select an area. Drag the handles to resize: Shift keeps the proportions, Alt resizes from the centre. Arrow keys nudge. Scroll, Space-drag or middle-drag to move the view. Double-click empty space for a note."
            }
            BoardTool::Hand => "Drag to move the view.",
            BoardTool::Pen => "Drag to draw.",
            BoardTool::Note => "Click to place a sticky note.",
            BoardTool::Text => "Click to place text.",
            BoardTool::Rect | BoardTool::Ellipse => "Drag to draw the shape. Shift for a square or circle.",
            BoardTool::Arrow => "Drag from start to end. Shift snaps the angle.",
            BoardTool::Eraser => "Click or drag over things to erase them.",
        }
    }
}

/// "Ink" adapts to the theme: dark on light boards, light on dark ones.
pub const INK: [u8; 3] = [32, 34, 40];
pub const COLORS: [([u8; 3], &str); 7] = [
    (INK, "Ink"),
    ([230, 70, 70], "Red"),
    ([240, 150, 40], "Orange"),
    ([245, 205, 50], "Yellow"),
    ([60, 180, 100], "Green"),
    ([70, 120, 235], "Blue"),
    ([160, 90, 220], "Purple"),
];
const WIDTHS: [(f32, &str); 3] = [(2.0, "Thin"), (4.0, "Medium"), (8.0, "Thick")];
const NOTE_SIZE: [f32; 2] = [180.0, 130.0];
const PAPER_SIZE: [f32; 2] = [240.0, 116.0];
const NOTE_FONT: f32 = 14.0;
const TEXT_FONT: f32 = 20.0;

#[derive(Debug, Clone)]
enum Drag {
    Move { last: Point },
    /// Scale the selection from its `start` box; `grab` is the offset from
    /// the pointer to the handle, so the box doesn't jump when grabbed.
    Resize { handle: Handle, start: BRect, grab: Point, originals: Vec<Item> },
    /// Move the head (`end`) or tail of an arrow.
    ArrowEnd { id: u64, end: bool },
    Pan,
    Draw { points: Vec<Point> },
    Shape { start: Point, end: Point },
    /// Area selection; `base` was selected before it started (Shift).
    Marquee { start: Point, end: Point, base: Vec<u64> },
    Erase,
}

/// A grip on the selection that the pointer can drag.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Grip {
    Box(Handle),
    ArrowEnd { id: u64, end: bool },
}

/// What the canvas drew for the selection, for the input handling.
#[derive(Default)]
struct SelectionUi {
    /// The selection box on screen (with its padding).
    frame: Option<Rect>,
    grips: Vec<(Grip, Rect)>,
}

const HANDLE_SIZE: f32 = 9.0;
/// Screen padding between items and their selection box.
const SELECT_PAD: f32 = 6.0;

/// Keep shapes square and arrows at multiples of 15° (Shift).
fn constrain(start: Point, end: Point, tool: BoardTool) -> Point {
    let (dx, dy) = (end[0] - start[0], end[1] - start[1]);
    match tool {
        BoardTool::Rect | BoardTool::Ellipse => {
            let s = dx.abs().max(dy.abs());
            [start[0] + s * dx.signum(), start[1] + s * dy.signum()]
        }
        _ => snap_angle(start, end),
    }
}

fn snap_angle(start: Point, end: Point) -> Point {
    let (dx, dy) = (end[0] - start[0], end[1] - start[1]);
    let len = (dx * dx + dy * dy).sqrt();
    let step = std::f32::consts::PI / 12.0;
    let a = (dy.atan2(dx) / step).round() * step;
    [start[0] + len * a.cos(), start[1] + len * a.sin()]
}

fn handle_cursor(h: Handle) -> egui::CursorIcon {
    use egui::CursorIcon as C;
    match h {
        Handle::NW | Handle::SE => C::ResizeNwSe,
        Handle::NE | Handle::SW => C::ResizeNeSw,
        Handle::N | Handle::S => C::ResizeVertical,
        Handle::E | Handle::W => C::ResizeHorizontal,
    }
}

pub struct BoardUi {
    pub tool: BoardTool,
    pub color: [u8; 3],
    pub width: f32,
    pub selected: Vec<u64>,
    drag: Option<Drag>,
    /// Item whose text is being edited.
    pub editing: Option<u64>,
    focus_editor: bool,
    pub rename: Option<(u64, String)>,
    pub confirm_delete: Option<u64>,
    pub paper_picker: Option<String>,
    dirty: Option<Instant>,
    /// The file could not be read: never overwrite it.
    pub locked: Option<String>,
    canvas_size: Vec2,
}

impl BoardUi {
    /// State for a workspace whose whiteboards file could not be read.
    pub fn with_lock(locked: Option<String>) -> Self {
        BoardUi { locked, ..Default::default() }
    }
}

impl Default for BoardUi {
    fn default() -> Self {
        BoardUi {
            tool: BoardTool::Select,
            color: INK,
            width: 2.0,
            selected: Vec::new(),
            drag: None,
            editing: None,
            focus_editor: false,
            rename: None,
            confirm_delete: None,
            paper_picker: None,
            dirty: None,
            locked: None,
            canvas_size: vec2(800.0, 600.0),
        }
    }
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Colour an item's lines are drawn with on the current theme.
fn ink(p: &Palette, c: [u8; 3]) -> Color32 {
    if c == INK { p.text } else { rgb(c) }
}

/// Sticky-note paper: a light tint of the colour (yellow for ink).
fn note_fill(c: [u8; 3]) -> Color32 {
    let c = if c == INK { [245, 205, 50] } else { c };
    let mix = |v: u8| (v as f32 * 0.35 + 255.0 * 0.65) as u8;
    Color32::from_rgb(mix(c[0]), mix(c[1]), mix(c[2]))
}

const NOTE_TEXT: Color32 = Color32::from_rgb(35, 35, 40);

struct View {
    origin: Pos2,
    pan: Vec2,
    zoom: f32,
}

impl View {
    fn to_screen(&self, p: Point) -> Pos2 {
        self.origin + self.pan + vec2(p[0], p[1]) * self.zoom
    }
    fn to_board(&self, s: Pos2) -> Point {
        let v = (s - self.origin - self.pan) / self.zoom;
        [v.x, v.y]
    }
    fn rect(&self, r: &BRect) -> Rect {
        Rect::from_min_max(self.to_screen(r.min), self.to_screen(r.max))
    }
}

/// Small painted icon for a tool.
fn paint_tool(painter: &egui::Painter, rect: Rect, tool: BoardTool, color: Color32) {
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

fn arrow_head(from: Pos2, to: Pos2, size: f32) -> [Pos2; 3] {
    let dir = (to - from).normalized();
    let normal = vec2(-dir.y, dir.x);
    [to - dir * size + normal * size * 0.55, to, to - dir * size - normal * size * 0.55]
}

impl WsState {
    pub fn whiteboards_path(&self) -> std::path::PathBuf {
        self.ws.meta_dir().join("whiteboards.json")
    }

    /// Load the boards for a workspace (called when it opens).
    pub fn load_boards(ws: &crate::workspace::Workspace) -> (Whiteboards, Option<String>) {
        match Whiteboards::load(&ws.meta_dir().join("whiteboards.json")) {
            Ok(b) => (b, None),
            Err(e) => (Whiteboards::default(), Some(e)),
        }
    }

    pub fn boards_changed(&mut self) {
        self.board_ui.dirty = Some(Instant::now());
    }

    pub fn save_boards_now(&mut self) {
        if self.board_ui.locked.is_some() || self.board_ui.dirty.take().is_none() {
            return;
        }
        if let Err(e) = self.boards.save(&self.whiteboards_path()) {
            self.toasts.error(format!("Saving whiteboards failed: {e}"));
        }
    }

    /// Debounced autosave; called every frame.
    pub fn tick_boards(&mut self, ctx: &egui::Context) {
        if self.form.is_none() && crate::keymap::pressed(ctx, crate::keymap::Command::ViewWhiteboard) {
            self.view = crate::app::View::Whiteboard;
        }
        if let Some(t) = self.board_ui.dirty {
            if t.elapsed() > Duration::from_millis(800) {
                self.save_boards_now();
            } else {
                ctx.request_repaint_after(Duration::from_millis(850));
            }
        }
    }

    pub fn whiteboard_view(&mut self, ui: &mut egui::Ui) {
        let p = theme::current(ui);
        let share = theme::Share::left("boards-list", 0.14);
        let panel = share
            .panel()
            .min_size(150.0)
            .frame(egui::Frame::new().fill(p.panel).inner_margin(egui::Margin { left: 10, right: 8, top: 12, bottom: 8 }));
        share.show(panel, ui, |ui| self.boards_list(ui));
        if let Some(e) = self.board_ui.locked.clone() {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.colored_label(p.error, format!("The whiteboards file could not be read, so nothing will be changed until it is fixed:\n{e}"));
            });
            return;
        }
        if self.boards.active().is_none() {
            egui::CentralPanel::default().show(ui, |ui| self.boards_empty_state(ui));
        } else {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(p.sunken)).show(ui, |ui| {
                let bar = egui::Frame::new().fill(p.panel).inner_margin(egui::Margin::symmetric(10, 6));
                bar.show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.board_toolbar(ui);
                });
                self.board_canvas(ui);
            });
        }
        self.board_dialogs(ui.ctx());
    }

    fn boards_list(&mut self, ui: &mut egui::Ui) {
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

    fn boards_empty_state(&mut self, ui: &mut egui::Ui) {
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

    /// A board with a column of notes per chapter (sections listed inside).
    pub fn board_from_outline(&mut self) {
        let mut chapters: Vec<(String, Vec<String>)> = Vec::new();
        let top = self.scan.outline.iter().map(|o| o.level).min().unwrap_or(1);
        for item in &self.scan.outline {
            if item.level == top {
                chapters.push((item.title.clone(), Vec::new()));
            } else if item.level == top + 1 {
                match chapters.last_mut() {
                    Some(c) => c.1.push(item.title.clone()),
                    None => chapters.push((item.title.clone(), Vec::new())),
                }
            }
        }
        let id = self.boards.create("Project outline");
        let board = self.boards.active_mut().expect("just created");
        let colors = [[245, 205, 50], [120, 180, 240], [130, 210, 150], [240, 160, 190], [200, 170, 240], [245, 170, 90]];
        for (i, (title, sections)) in chapters.iter().enumerate() {
            let x = 40.0 + i as f32 * (NOTE_SIZE[0] + 40.0);
            let mut text = title.clone();
            for s in sections {
                text.push_str("\n• ");
                text.push_str(s);
            }
            let h = (NOTE_SIZE[1]).max(60.0 + sections.len() as f32 * 20.0);
            board.add(colors[i % colors.len()], ItemKind::Note { rect: BRect::from_min_size([x, 40.0], [NOTE_SIZE[0], h]), text });
            if i > 0 {
                let y = 60.0;
                board.add(INK, ItemKind::Arrow { from: [x - 36.0, y], to: [x - 4.0, y], width: 2.0 });
            }
        }
        let _ = id;
        self.boards_changed();
    }

    fn board_toolbar(&mut self, ui: &mut egui::Ui) {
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

    fn set_board_tool(&mut self, tool: BoardTool) {
        self.board_ui.tool = tool;
        self.board_ui.drag = None;
        if tool != BoardTool::Select {
            self.finish_text_edit();
        }
    }

    fn recolor_selection(&mut self, c: [u8; 3]) {
        if self.board_ui.selected.is_empty() {
            return;
        }
        let sel = self.board_ui.selected.clone();
        let Some(board) = self.boards.active_mut() else { return };
        board.checkpoint();
        for it in board.items.iter_mut().filter(|i| sel.contains(&i.id)) {
            it.color = c;
        }
        self.boards_changed();
    }

    fn delete_selection(&mut self) {
        let sel = std::mem::take(&mut self.board_ui.selected);
        if sel.is_empty() {
            return;
        }
        self.board_ui.editing = None;
        let Some(board) = self.boards.active_mut() else { return };
        board.checkpoint();
        board.items.retain(|i| !sel.contains(&i.id));
        self.boards_changed();
    }

    fn board_undo(&mut self) {
        self.board_ui.editing = None;
        if let Some(b) = self.boards.active_mut()
            && b.undo()
        {
            self.board_ui.selected.retain(|id| b.get(*id).is_some());
            self.boards_changed();
        }
    }

    fn board_redo(&mut self) {
        self.board_ui.editing = None;
        if let Some(b) = self.boards.active_mut()
            && b.redo()
        {
            self.board_ui.selected.retain(|id| b.get(*id).is_some());
            self.boards_changed();
        }
    }

    fn zoom_board(&mut self, factor: f32, anchor: Option<[f32; 2]>) {
        let size = self.board_ui.canvas_size;
        let Some(b) = self.boards.active_mut() else { return };
        let anchor = anchor.unwrap_or([size.x / 2.0, size.y / 2.0]);
        let (pan, zoom) = whiteboard::zoom_about(b.pan, b.zoom, factor, anchor);
        b.pan = pan;
        b.zoom = zoom;
        self.boards_changed();
    }

    fn fit_board(&mut self) {
        let size = self.board_ui.canvas_size;
        let Some(b) = self.boards.active_mut() else { return };
        match b.content_bounds() {
            Some(c) => {
                let (pan, zoom) = whiteboard::fit(&c, [size.x, size.y], 40.0);
                b.pan = pan;
                b.zoom = zoom.min(1.5);
            }
            None => {
                b.pan = [40.0, 40.0];
                b.zoom = 1.0;
            }
        }
        self.boards_changed();
    }

    fn finish_text_edit(&mut self) {
        if self.board_ui.editing.take().is_some()
            && let Some(b) = self.boards.active_mut()
        {
            b.prune_empty();
            self.board_ui.selected.retain(|id| b.get(*id).is_some());
        }
    }

    /// Board point at the centre of the visible canvas.
    fn view_center(&self) -> Point {
        let b = self.boards.active().expect("active board");
        let s = self.board_ui.canvas_size;
        [(s.x / 2.0 - b.pan[0]) / b.zoom, (s.y / 2.0 - b.pan[1]) / b.zoom]
    }

    pub fn add_paper_card(&mut self, paper_id: u64) {
        if self.boards.active().is_none() {
            return;
        }
        let c = self.view_center();
        let board = self.boards.active_mut().expect("active board");
        board.checkpoint();
        let min = [c[0] - PAPER_SIZE[0] / 2.0, c[1] - PAPER_SIZE[1] / 2.0];
        let id = board.add(INK, ItemKind::Paper { rect: BRect::from_min_size(min, PAPER_SIZE), paper_id });
        self.board_ui.selected = vec![id];
        self.board_ui.tool = BoardTool::Select;
        self.boards_changed();
    }

    fn board_canvas(&mut self, ui: &mut egui::Ui) {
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

    fn board_input(&mut self, ui: &mut egui::Ui, resp: &egui::Response, rect: Rect, view: &View, tol: f32, sel_ui: &SelectionUi) {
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
    fn select_drag_start(&mut self, bp: Point, shift: bool, tol: f32, grip: Option<Grip>, in_frame: bool) -> Drag {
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

    fn edit_text(&mut self, id: u64) {
        if let Some(b) = self.boards.active_mut() {
            b.checkpoint();
        }
        self.board_ui.editing = Some(id);
        self.board_ui.focus_editor = true;
        self.board_ui.selected = vec![id];
    }

    fn board_context_menu(&mut self, ui: &mut egui::Ui) {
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

    fn place_note(&mut self, center: Point) {
        self.finish_text_edit();
        let color = if self.board_ui.color == INK { [245, 205, 50] } else { self.board_ui.color };
        let Some(b) = self.boards.active_mut() else { return };
        b.checkpoint();
        let min = [center[0] - NOTE_SIZE[0] / 2.0, center[1] - NOTE_SIZE[1] / 2.0];
        let id = b.add(color, ItemKind::Note { rect: BRect::from_min_size(min, NOTE_SIZE), text: String::new() });
        self.board_ui.selected = vec![id];
        self.board_ui.editing = Some(id);
        self.board_ui.focus_editor = true;
        self.boards_changed();
    }

    fn board_keys(&mut self, ui: &mut egui::Ui) {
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

    fn board_dialogs(&mut self, ctx: &egui::Context) {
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

/// Board helpers used by tests.
#[cfg(test)]
pub fn board_of(ws: &WsState) -> &crate::whiteboard::Board {
    ws.boards.active().expect("active board")
}
