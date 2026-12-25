//! Vector line icons drawn with the painter, so they stay crisp at any zoom
//! and follow the theme colours. Coordinates are in a unit square.

use crate::theme;
use egui::epaint::PathShape;
use egui::{Color32, Pos2, Rect, Response, Sense, Shape, Stroke, Vec2, pos2, vec2};
use std::f32::consts::{PI, TAU};

mod drawing;

pub(crate) use drawing::paint;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    /// Three lines: the app menu.
    Menu,
    /// Notebook with a pen: the writing / editor view.
    Write,
    /// Open book: the paper library.
    Library,
    Settings,
    Sun,
    Moon,
    /// Folder: switch thesis.
    Folder,
    Play,
    Stop,
    /// Branching roots: source control.
    Git,
    File,
    Plus,
    Minus,
    Refresh,
    /// Curved arrow back: discard / roll back.
    Undo,
    Check,
    /// Arrow up into a tray: push.
    Upload,
    /// Arrow down into a tray: pull.
    Download,
    /// Question mark in a circle: help and the guided tour.
    Help,
    Close,
    /// Box with an arrow: open outside the app.
    External,
    /// Easel with a sketch: whiteboards.
    Whiteboard,
    /// Mirror image of Undo.
    Redo,
    /// Two quotation marks: cite.
    Quote,
    /// Crosshair: show the cursor's place in the PDF.
    Target,
    /// Magnifying glass: find and replace.
    Search,
    /// Curly braces: snippets.
    Braces,
    /// Lines with the middle ones further in: format the document.
    Format,
    /// Lines with a return arrow: wrap long lines.
    Wrap,
    /// Warning triangle: problems.
    Warning,
    /// Window with a pane on the right: the PDF preview.
    Preview,
    /// Speech bubble: the chatbot.
    Chat,
    /// Axes with a curve: the function grapher.
    Grapher,
    /// A month's page: the calendar.
    Calendar,
    /// Mouse pointer: select text in a paper.
    Pointer,
}

/// An icon-only sidebar button with a tooltip (title + description).
/// `selected` draws the accent pill and side indicator.
pub fn sidebar_button(ui: &mut egui::Ui, icon: Icon, selected: bool, title: &str, description: &str) -> Response {
    sidebar_icon(ui, icon, selected, title, description, Sense::click())
}

/// A sidebar button that can also be dragged (faint while it is).
pub fn sidebar_tool(ui: &mut egui::Ui, icon: Icon, selected: bool, title: &str, description: &str) -> Response {
    sidebar_icon(ui, icon, selected, title, description, Sense::click_and_drag())
}

fn sidebar_icon(ui: &mut egui::Ui, icon: Icon, selected: bool, title: &str, description: &str, sense: Sense) -> Response {
    let size = Vec2::splat(40.0);
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let p = theme::current(ui);
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let hovered = response.hovered();
        if response.dragged() {
            paint(painter, Rect::from_center_size(rect.center(), Vec2::splat(22.0)), icon, p.muted.gamma_multiply(0.4));
            return response.accessible_name(title);
        }
        if selected {
            painter.rect_filled(rect, 8.0, p.accent_soft);
            let bar = Rect::from_min_size(pos2(ui.max_rect().left(), rect.top() + 9.0), vec2(3.0, rect.height() - 18.0));
            painter.rect_filled(bar, 2.0, p.accent);
        } else if hovered {
            painter.rect_filled(rect, 8.0, ui.visuals().widgets.hovered.weak_bg_fill);
        }
        let color = if selected { p.accent } else if hovered { p.text } else { p.muted };
        paint(painter, Rect::from_center_size(rect.center(), Vec2::splat(22.0)), icon, color);
    }
    let response = response.accessible_name(title);
    let (title, description) = (title.to_string(), description.to_string());
    response.on_hover_ui(move |ui| {
        ui.strong(title);
        if !description.is_empty() {
            ui.weak(description);
        }
    })
}

/// Draw a small count badge at the top-right of a sidebar button.
pub fn badge(ui: &egui::Ui, rect: Rect, count: usize) {
    if count == 0 {
        return;
    }
    let p = theme::current(ui);
    let text = if count > 99 { "99+".to_string() } else { count.to_string() };
    let font = egui::FontId::proportional(10.0);
    let galley = ui.painter().layout_no_wrap(text, font, p.on_accent);
    let w = (galley.size().x + 8.0).max(16.0);
    let r = Rect::from_center_size(pos2(rect.right() - 7.0, rect.top() + 8.0), vec2(w, 16.0));
    ui.painter().rect_filled(r, 8.0, p.accent);
    ui.painter().galley(r.center() - galley.size() / 2.0, galley, p.on_accent);
}

/// The icon held by the pointer while its sidebar button is dragged.
pub fn dragged_icon(painter: &egui::Painter, p: &theme::Palette, icon: Icon, center: egui::Pos2) {
    let rect = Rect::from_center_size(center, Vec2::splat(40.0));
    painter.rect(rect, 8.0, p.surface, egui::Stroke::new(1.0, p.accent), egui::StrokeKind::Inside);
    paint(painter, Rect::from_center_size(center, Vec2::splat(22.0)), icon, p.accent);
}

/// A small frameless icon button with a tooltip.
pub fn icon_button(ui: &mut egui::Ui, icon: Icon, tooltip: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
    let p = theme::current(ui);
    if ui.is_rect_visible(rect) {
        let enabled = ui.is_enabled();
        if response.hovered() && enabled {
            ui.painter().rect_filled(rect, 5.0, ui.visuals().widgets.hovered.weak_bg_fill);
        }
        let color = if !enabled {
            p.muted.gamma_multiply(0.5)
        } else if response.hovered() {
            p.text
        } else {
            p.muted
        };
        paint(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(15.0)), icon, color);
    }
    response.accessible_name(tooltip).on_hover_text(tooltip)
}

/// Tooltip for a toolbar icon: the name, and what it does underneath.
fn name_and_hint(response: Response, name: &str, hint: &str) -> Response {
    let (name, hint) = (name.to_string(), hint.to_string());
    response.on_hover_ui(move |ui| {
        ui.strong(name);
        if !hint.is_empty() {
            ui.weak(hint);
        }
    })
}

/// An icon-only toolbar button. Hovering shows its name and `hint`.
pub fn toolbar_button(ui: &mut egui::Ui, icon: Icon, name: &str, hint: &str) -> Response {
    toolbar_icon(ui, icon, name, hint, None, 0, None)
}

/// An icon-only toolbar toggle: highlighted while `on`. `count` > 0 shows a
/// small badge (problems).
pub fn toolbar_toggle(ui: &mut egui::Ui, on: &mut bool, icon: Icon, name: &str, hint: &str, count: usize) -> Response {
    let mut r = toolbar_icon(ui, icon, name, hint, Some(*on), count, None);
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    r
}

/// An icon-only button filled with the accent colour (Compile).
pub fn toolbar_accent_button(ui: &mut egui::Ui, icon: Icon, name: &str, hint: &str) -> Response {
    let p = theme::current(ui);
    toolbar_icon(ui, icon, name, hint, None, 0, Some(p.accent))
}

fn toolbar_icon(ui: &mut egui::Ui, icon: Icon, name: &str, hint: &str, selected: Option<bool>, count: usize, fill: Option<Color32>) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    let enabled = ui.is_enabled();
    let label = if count > 0 { format!("{name} ({count})") } else { name.to_string() };
    response.widget_info(|| match selected {
        Some(on) => egui::WidgetInfo::selected(egui::Role::Button, enabled, on, &label),
        None => egui::WidgetInfo::labeled(egui::Role::Button, enabled, &label),
    });
    if ui.is_rect_visible(rect) {
        let p = theme::current(ui);
        let painter = ui.painter();
        let hovered = response.hovered() && enabled;
        let on = selected == Some(true);
        let color = if let Some(fill) = fill {
            painter.rect_filled(rect, 6.0, if hovered { fill.gamma_multiply(0.85) } else { fill });
            p.on_accent
        } else {
            if on {
                painter.rect_filled(rect, 6.0, p.accent_soft);
            } else if hovered {
                painter.rect_filled(rect, 6.0, ui.visuals().widgets.hovered.weak_bg_fill);
            }
            if on {
                p.accent
            } else if hovered {
                p.text
            } else {
                p.muted
            }
        };
        let color = if enabled { color } else { color.gamma_multiply(0.5) };
        paint(painter, Rect::from_center_size(rect.center(), Vec2::splat(16.0)), icon, color);
        if count > 0 {
            let text = if count > 99 { "99+".to_string() } else { count.to_string() };
            let galley = painter.layout_no_wrap(text, egui::FontId::proportional(9.0), p.on_accent);
            let w = (galley.size().x + 6.0).max(13.0);
            let r = Rect::from_center_size(pos2(rect.right() - 4.0, rect.top() + 4.0), vec2(w, 13.0));
            painter.rect_filled(r, 6.5, p.error);
            painter.galley(r.center() - galley.size() / 2.0, galley, p.on_accent);
        }
    }
    name_and_hint(response.accessible_name(label), name, hint)
}

/// A full-width selectable row with an icon, as in a file tree.
pub fn list_row(ui: &mut egui::Ui, icon: Icon, text: egui::RichText, selected: bool) -> Response {
    let p = theme::current(ui);
    let h = 24.0;
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    // Named for screen readers (the text is painted, not a label).
    let name = text.text().to_string();
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, ui.is_enabled(), selected, &name));
    if ui.is_rect_visible(rect) {
        if selected {
            ui.painter().rect_filled(rect, 5.0, p.accent_soft);
        } else if response.hovered() {
            ui.painter().rect_filled(rect, 5.0, ui.visuals().widgets.hovered.weak_bg_fill);
        }
        let icon_rect = Rect::from_center_size(pos2(rect.left() + 13.0, rect.center().y), Vec2::splat(14.0));
        paint(ui.painter(), icon_rect, icon, if selected { p.accent } else { p.muted });
        let color = if selected { p.accent } else { p.text };
        let galley = egui::WidgetText::from(text.color(color)).into_galley(ui, Some(egui::TextWrapMode::Truncate), rect.width() - 30.0, egui::TextStyle::Body);
        ui.painter().galley(pos2(rect.left() + 26.0, rect.center().y - galley.size().y / 2.0), galley, color);
    }
    response
}

/// A filled accent button with an icon and a label.
pub fn accent_button(ui: &mut egui::Ui, icon: Icon, label: &str) -> Response {
    let p = theme::current(ui);
    labeled_button(ui, icon, label, Some(p.accent), p.on_accent)
}

/// A regular (unfilled) button with an icon and a label.
pub fn secondary_button(ui: &mut egui::Ui, icon: Icon, label: &str) -> Response {
    let p = theme::current(ui);
    labeled_button(ui, icon, label, None, p.text)
}

fn labeled_button(ui: &mut egui::Ui, icon: Icon, label: &str, fill: Option<Color32>, fg: Color32) -> Response {
    let text = egui::RichText::new(format!("     {label}")).color(fg);
    let mut b = egui::Button::new(text).corner_radius(6.0);
    if let Some(fill) = fill {
        b = b.fill(fill);
    }
    let r = ui.add(b);
    let icon_rect = Rect::from_center_size(pos2(r.rect.left() + 16.0, r.rect.center().y), Vec2::splat(12.0));
    let fg = if ui.is_enabled() { fg } else { fg.gamma_multiply(0.5) };
    paint(ui.painter(), icon_rect, icon, fg);
    r.accessible_name(label)
}
#[cfg(test)]
mod tests;
