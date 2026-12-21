//! The rows and section headers of the source control panel.

use crate::git::{self, FileChange};
use crate::icons::{self, Icon};
use crate::theme::{self, Palette};
use egui::{Rect, Sense, pos2, vec2};

pub(super) fn letter_color(p: &Palette, c: char) -> egui::Color32 {
    match c {
        'M' | 'T' => p.warning,
        'A' | 'U' | 'C' => p.success,
        'D' | '!' => p.error,
        'R' => p.accent,
        _ => p.muted,
    }
}

pub(super) fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Collapsible section header with optional buttons on the right.
pub(super) fn section(ui: &mut egui::Ui, title: &str, count: Option<usize>, open: &mut bool, buttons: impl FnOnce(&mut egui::Ui)) {
    let p = theme::current(ui);
    ui.add_space(6.0);
    // Buttons first, from the right; the title takes what is left. (A fixed
    // share for the buttons made the row wider than the panel when they
    // needed more, and the panel grew every frame until it filled the window.)
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 22.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        buttons(ui);
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
        let tri = Rect::from_center_size(pos2(rect.left() + 6.0, rect.center().y), vec2(8.0, 8.0));
        let pts = if *open {
            vec![tri.left_top(), tri.right_top(), pos2(tri.center().x, tri.bottom())]
        } else {
            vec![tri.left_top(), pos2(tri.right(), tri.center().y), tri.left_bottom()]
        };
        ui.painter().add(egui::Shape::convex_polygon(pts, p.muted, egui::Stroke::NONE));
        let text = match count {
            Some(n) => format!("{}  {n}", title.to_uppercase()),
            None => title.to_uppercase(),
        };
        ui.painter().text(
            pos2(rect.left() + 16.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            text,
            egui::FontId::proportional(11.5),
            if r.hovered() { p.text } else { p.muted },
        );
        if r.clicked() {
            *open = !*open;
        }
        let _ = r.accessible_name(title);
    });
}

pub(super) enum RowAction {
    Select,
    Open,
    Stage,
    Unstage,
    Discard,
}

/// One changed file: name, folder, status letter; buttons on hover.
pub(super) fn change_row(ui: &mut egui::Ui, c: &FileChange, staged: bool, selected: bool) -> Option<RowAction> {
    let p = theme::current(ui);
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    let hovered = ui.rect_contains_pointer(rect);
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 5.0, p.accent_soft);
    } else if hovered {
        painter.rect_filled(rect, 5.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    icons::paint(painter, Rect::from_center_size(pos2(rect.left() + 13.0, rect.center().y), vec2(14.0, 14.0)), Icon::File, p.muted);
    let (dir, name) = match c.path.rsplit_once('/') {
        Some((d, n)) => (d, n),
        None => ("", c.path.as_str()),
    };
    let letter = c.letter(staged);
    let deleted = letter == 'D';
    let name_color = if selected { p.accent } else if deleted { p.muted } else { p.text };
    let x = rect.left() + 26.0;
    let max_w = rect.width() - 26.0 - 90.0;
    let body = egui::TextStyle::Body.resolve(ui.style());
    let name_g = painter.layout(name.to_string(), body, name_color, f32::INFINITY);
    let name_w = name_g.size().x.min(max_w);
    let y = rect.center().y - name_g.size().y / 2.0;
    painter.with_clip_rect(Rect::from_min_max(pos2(x, rect.top()), pos2(x + max_w, rect.bottom()))).galley(pos2(x, y), name_g, name_color);
    if deleted {
        painter.line_segment([pos2(x, rect.center().y), pos2(x + name_w, rect.center().y)], egui::Stroke::new(1.0, p.muted));
    }
    if !dir.is_empty() && name_w + 8.0 < max_w {
        let dir_g = painter.layout_no_wrap(dir.to_string(), egui::FontId::proportional(11.5), p.muted);
        let dx = x + name_w + 8.0;
        let clip = Rect::from_min_max(pos2(dx, rect.top()), pos2(x + max_w, rect.bottom()));
        painter.with_clip_rect(clip).galley(pos2(dx, rect.center().y - dir_g.size().y / 2.0), dir_g, p.muted);
    }
    painter.text(
        pos2(rect.right() - 10.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        letter.to_string(),
        egui::FontId::monospace(12.0),
        letter_color(&p, letter),
    );
    let tooltip = match &c.from {
        Some(from) => format!("{} · {} (from {from})", c.path, git::letter_meaning(letter)),
        None => format!("{} · {}", c.path, git::letter_meaning(letter)),
    };
    let mut action = None;
    if hovered {
        let btns = Rect::from_min_max(pos2(rect.right() - 104.0, rect.top()), pos2(rect.right() - 22.0, rect.bottom()));
        ui.scope_builder(egui::UiBuilder::new().max_rect(btns).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if staged {
                if icons::icon_button(ui, Icon::Minus, "Unstage").clicked() {
                    action = Some(RowAction::Unstage);
                }
            } else {
                if icons::icon_button(ui, Icon::Plus, "Stage").clicked() {
                    action = Some(RowAction::Stage);
                }
                if icons::icon_button(ui, Icon::Undo, "Discard changes").clicked() {
                    action = Some(RowAction::Discard);
                }
            }
            if !deleted && icons::icon_button(ui, Icon::External, "Open file").clicked() {
                action = Some(RowAction::Open);
            }
        });
    }
    let r = r.on_hover_text(tooltip).accessible_name(c.path.clone());
    if action.is_none() && r.clicked() {
        action = Some(RowAction::Select);
    }
    if action.is_none() && r.double_clicked() {
        action = Some(RowAction::Open);
    }
    action
}

pub(super) enum CommitAction {
    Show,
    Revert,
    Rollback,
}

pub(super) fn commit_row(ui: &mut egui::Ui, c: &git::Commit, selected: bool, is_head: bool, now: u64) -> Option<CommitAction> {
    let p = theme::current(ui);
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 5.0, p.accent_soft);
    } else if r.hovered() {
        painter.rect_filled(rect, 5.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    // the history line with a dot per commit
    let cx = rect.left() + 12.0;
    painter.line_segment([pos2(cx, rect.top()), pos2(cx, rect.bottom())], egui::Stroke::new(1.5, p.border));
    painter.circle(pos2(cx, rect.top() + 13.0), 4.0, if is_head { p.accent } else { p.panel }, egui::Stroke::new(1.5, if is_head { p.accent } else { p.muted }));
    let x = rect.left() + 26.0;
    let w = rect.width() - 30.0;
    let clip = painter.with_clip_rect(Rect::from_min_max(pos2(x, rect.top()), pos2(x + w, rect.bottom())));
    let mut job = egui::text::LayoutJob::default();
    for r in &c.refs {
        job.append(&format!(" {r} "), 0.0, egui::TextFormat { font_id: egui::FontId::proportional(11.0), color: p.accent, background: p.accent_soft, ..Default::default() });
        job.append(" ", 0.0, egui::TextFormat::simple(egui::FontId::proportional(11.0), p.text));
    }
    job.append(&c.subject, 0.0, egui::TextFormat::simple(egui::TextStyle::Body.resolve(ui.style()), if selected { p.accent } else { p.text }));
    job.wrap.max_rows = 1;
    job.wrap.max_width = w;
    job.wrap.break_anywhere = true;
    let g = ui.fonts_mut(|f| f.layout_job(job));
    clip.galley(pos2(x, rect.top() + 4.0), g, p.text);
    clip.text(
        pos2(x, rect.top() + 24.0),
        egui::Align2::LEFT_TOP,
        format!("{} · {} · {}", c.short, c.author, git::relative_time(now, c.time)),
        egui::FontId::proportional(11.5),
        p.muted,
    );
    let r = r.accessible_name(c.subject.clone()).on_hover_text(format!("{}\n{}\n{}", c.subject, c.hash, crate::library::format_date(c.time)));
    let mut action = None;
    if r.clicked() {
        action = Some(CommitAction::Show);
    }
    r.context_menu(|ui| {
        if ui.button("Revert this commit").on_hover_text("Undo just this commit's changes with a new commit").clicked() {
            action = Some(CommitAction::Revert);
            ui.close();
        }
        if !is_head && ui.button("Roll back to this commit…").on_hover_text("Restore every file to how it was here").clicked() {
            action = Some(CommitAction::Rollback);
            ui.close();
        }
        if ui.button("Copy commit id").clicked() {
            ui.ctx().copy_text(c.hash.clone());
            ui.close();
        }
    });
    action
}
