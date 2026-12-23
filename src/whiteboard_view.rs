//! The whiteboard view: a list of boards on the left and an infinite canvas
//! with pen, sticky notes, text, shapes, arrows and cards for library papers.

use crate::app::WsState;
use crate::icons::{self, Icon};
use crate::theme::{self, Palette};
use crate::whiteboard::{self, BRect, Handle, Item, ItemKind, Point, Whiteboards};
use egui::epaint::PathShape;
use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2, pos2, vec2};
use std::time::{Duration, Instant};

mod canvas;
mod input;
mod panels;
pub mod places;

use canvas::paint_tool;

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
    pub dirty: Option<Instant>,
    /// The view moved or another board was opened: see [`places`].
    moved: Option<Instant>,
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
            moved: None,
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

impl WsState {
    pub fn whiteboards_path(&self) -> std::path::PathBuf {
        self.ws.meta_dir().join("whiteboards.json")
    }

    /// Load the boards for a workspace (called when it opens), as they were
    /// last looked at according to the file `places`.
    pub fn load_boards(ws: &crate::workspace::Workspace, places: &std::path::Path) -> (Whiteboards, Option<String>) {
        match Whiteboards::load(&ws.meta_dir().join("whiteboards.json")) {
            Ok(mut b) => {
                places::restore(places, &ws.root, &mut b);
                (b, None)
            }
            Err(e) => (Whiteboards::default(), Some(e)),
        }
    }

    pub fn boards_changed(&mut self) {
        self.board_ui.dirty = Some(Instant::now());
        // A new or deleted board changes which one is open.
        self.board_moved();
    }

    /// Only the view of the boards changed, not what is on them.
    pub(crate) fn board_moved(&mut self) {
        self.board_ui.moved = Some(Instant::now());
    }

    pub fn save_boards_now(&mut self) {
        if self.board_ui.locked.is_none()
            && self.board_ui.moved.take().is_some()
            && let Err(e) = places::save(&self.board_places, &self.ws.root, &self.boards)
        {
            log::warn!("could not remember the whiteboard view: {e}");
        }
        if self.board_ui.locked.is_some() || self.board_ui.dirty.take().is_none() {
            return;
        }
        if let Err(e) = self.boards.save(&self.whiteboards_path()) {
            self.toasts.error(format!("Saving whiteboards failed: {e}"));
        }
        self.keep_tracked();
    }

    /// Debounced autosave; called every frame.
    pub fn tick_boards(&mut self, ctx: &egui::Context) {
        if self.form.is_none() && crate::keymap::pressed(ctx, crate::keymap::Command::ViewWhiteboard) {
            self.view = crate::app::View::Whiteboard;
        }
        if let Some(t) = self.board_ui.dirty.max(self.board_ui.moved) {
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
        self.board_moved();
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
        self.board_moved();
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
}

/// Board helpers used by tests.
#[cfg(test)]
pub fn board_of(ws: &WsState) -> &crate::whiteboard::Board {
    ws.boards.active().expect("active board")
}
