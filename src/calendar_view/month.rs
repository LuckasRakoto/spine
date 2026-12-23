//! The month: six weeks of days, each with its face and its events.

use super::face;
use crate::app::WsState;
use crate::calendar::CalendarSettings;
use crate::theme;
use egui::{Align2, FontId, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use jiff::ToSpan;
use jiff::civil::{Date, DateTime};

const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const LINE: f32 = 17.0;

/// The Monday the month's page starts with.
pub fn first_shown(month: Date) -> Date {
    let first = month.first_of_month();
    first.checked_sub((first.weekday().to_monday_zero_offset() as i64).days()).unwrap_or(first)
}

pub fn clock(at: DateTime) -> String {
    at.strftime("%H:%M").to_string()
}

impl WsState {
    pub(super) fn month_grid(&mut self, ui: &mut egui::Ui, settings: &CalendarSettings) {
        let p = theme::current(ui);
        let area = ui.available_rect_before_wrap();
        if area.width() < 100.0 || area.height() < 120.0 {
            return;
        }
        let head = 20.0;
        let cell = vec2(area.width() / 7.0, (area.height() - head) / 6.0);
        for (i, name) in WEEKDAYS.iter().enumerate() {
            let at = pos2(area.left() + (i as f32 + 0.5) * cell.x, area.top() + head / 2.0 - 2.0);
            ui.painter().text(at, Align2::CENTER_CENTER, name, FontId::proportional(12.0), p.muted);
        }
        let (month, today) = (self.cal_ui.selected, self.cal_ui.today);
        let first = first_shown(month);
        for i in 0..42 {
            let Ok(day) = first.checked_add((i as i64).days()) else { break };
            let min = pos2(area.left() + (i % 7) as f32 * cell.x, area.top() + head + (i / 7) as f32 * cell.y);
            let rect = Rect::from_min_size(min, cell).shrink(2.0);
            let events = self.events_on(settings, day);
            let worked = self.worklog.worked(day);
            let effort = self.worklog.effort(day);
            let mut about = day.strftime("%A %-d %B %Y").to_string();
            if worked {
                about += &format!(", worked: {}", effort.map_or("logged", crate::calendar::worklog::effort_text));
            }
            if !events.is_empty() {
                about += &format!(", {} event(s)", events.len());
            }
            let r = ui.interact(rect, ui.scope_id().with(("day", i)), Sense::click()).accessible_name(about);
            if r.clicked() || r.double_clicked() {
                self.cal_ui.selected = day;
            }
            if r.double_clicked() && !settings.writable().is_empty() {
                self.cal_ui.form = Some(super::EventForm::new(day));
            }

            let inside = day.month() == month.month();
            let painter = ui.painter_at(rect.expand(1.0));
            painter.rect_filled(rect, 6.0, if inside { p.surface } else { p.surface.gamma_multiply(0.45) });
            if worked {
                let tint = effort.map_or(face::PLAIN, |m| face::effort_color(face::level(m)));
                painter.rect_filled(rect, 6.0, tint.gamma_multiply(if inside { 0.20 } else { 0.10 }));
            }
            let edge = if day == month {
                Stroke::new(2.0, p.accent)
            } else if r.hovered() {
                Stroke::new(1.0, p.muted)
            } else {
                Stroke::new(1.0, p.border)
            };
            painter.rect_stroke(rect, 6.0, edge, StrokeKind::Inside);

            // The date, in a filled circle today.
            let at = rect.left_top() + vec2(15.0, 14.0);
            let color = if day == today {
                painter.circle_filled(at, 10.5, p.accent);
                p.on_accent
            } else if inside {
                p.text
            } else {
                p.muted
            };
            painter.text(at, Align2::CENTER_CENTER, day.day(), FontId::proportional(13.0), color);
            let corner = pos2(rect.right() - 17.0, rect.top() + 16.0);
            // Every day worked keeps its face, a plain one until the wheel
            // is turned.
            if worked {
                face::paint_face(&painter, corner, 12.0, effort.map(face::level));
            }

            // As many events as fit, then how many more there are.
            let room = ((rect.height() - 32.0) / LINE).floor().max(0.0) as usize;
            let fits = if events.len() > room { room.saturating_sub(1) } else { events.len() };
            for (n, (e, color)) in events.iter().take(fits).enumerate() {
                let line = Rect::from_min_size(rect.left_top() + vec2(6.0, 28.0 + n as f32 * LINE), vec2(rect.width() - 12.0, LINE - 2.0));
                painter.rect_filled(line, 3.0, color.gamma_multiply(0.22));
                painter.rect_filled(Rect::from_min_size(line.min, vec2(3.0, line.height())), 1.0, *color);
                let d = &e.details;
                let title = if d.title.trim().is_empty() { "(no title)" } else { d.title.trim() };
                let starts_here = !d.all_day && d.start.date() == day;
                let text = if starts_here { format!("{} {title}", clock(d.start)) } else { title.to_string() };
                let mut job = egui::text::LayoutJob::simple_singleline(text, FontId::proportional(11.0), if inside { p.text } else { p.muted });
                job.wrap = egui::text::TextWrapping::truncate_at_width(line.width() - 9.0);
                let galley = painter.layout_job(job);
                painter.galley(pos2(line.left() + 7.0, line.center().y - galley.size().y / 2.0), galley, p.text);
            }
            if events.len() > fits && rect.height() > 44.0 {
                let at = rect.left_top() + vec2(8.0, 27.0 + fits as f32 * LINE);
                painter.text(at, Align2::LEFT_TOP, format!("+{} more", events.len() - fits), FontId::proportional(11.0), p.muted);
            }
        }
        ui.allocate_rect(area, Sense::hover());
    }
}
