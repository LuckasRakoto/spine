//! The right side: the streak, the wheel, and the chosen day's events.

use super::face;
use super::month::clock;
use crate::app::WsState;
use crate::calendar::worklog::effort_text;
use crate::calendar::{CalendarSettings, Details, Kind};
use crate::icons::{self, Icon};
use crate::theme;
use egui::{Align2, FontId, RichText, Sense, vec2};
use jiff::ToSpan;
use std::time::Instant;

fn days(n: u32) -> String {
    if n == 1 { "1 day".into() } else { format!("{n} days") }
}

impl WsState {
    pub(super) fn day_panel(&mut self, ui: &mut egui::Ui, settings: &CalendarSettings) {
        self.streak_card(ui);
        ui.add_space(14.0);
        self.effort_section(ui);
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(6.0);
        self.day_events(ui, settings);
    }

    fn streak_card(&mut self, ui: &mut egui::Ui) {
        let p = theme::current(ui);
        let today = self.cal_ui.today;
        let streak = self.worklog.streak(today);
        let worked = self.worklog.worked(today);
        egui::Frame::new().fill(p.surface).corner_radius(10.0).inner_margin(12).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(format!("{} in a row", days(streak))).strong().size(20.0).color(if streak > 0 { p.accent } else { p.text }));
            let line = match (streak, worked) {
                (0, _) => "Work on the project today to start a streak.",
                (_, true) => "Today counts. See you tomorrow!",
                (_, false) => "Work on the project today to keep it going.",
            };
            ui.label(RichText::new(line).color(p.muted));
            ui.add_space(6.0);
            // The last seven days, today on the right.
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
            for i in 0..7i64 {
                let Ok(d) = today.checked_sub((6 - i).days()) else { continue };
                let x = row.left() + row.width() * (i as f32 + 0.5) / 7.0;
                let at = egui::pos2(x, row.top() + 10.0);
                if self.worklog.worked(d) {
                    face::paint_face(ui.painter(), at, 10.0, self.worklog.effort(d).map(face::level));
                } else {
                    ui.painter().circle_stroke(at, 9.5, egui::Stroke::new(1.5, p.border));
                }
                let letter = d.strftime("%a").to_string().chars().next().unwrap_or(' ');
                ui.painter().text(egui::pos2(x, row.bottom()), Align2::CENTER_BOTTOM, letter, FontId::proportional(10.0), p.muted);
            }
            ui.add_space(4.0);
            ui.label(RichText::new(format!("Best: {} · This month: {}", days(self.worklog.best_streak()), days(self.worklog.days_in_month(today) as u32))).small().color(p.muted));
        });
    }

    fn effort_section(&mut self, ui: &mut egui::Ui) {
        let p = theme::current(ui);
        let (day, today) = (self.cal_ui.selected, self.cal_ui.today);
        if day > today {
            ui.label(RichText::new("You can log this day once it's here.").color(p.muted));
            return;
        }
        let title = if day == today {
            "How much did you work today?".to_string()
        } else {
            format!("How much did you work on {}?", day.strftime("%-d %B"))
        };
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(title).strong());
            ui.add_space(4.0);
            let mut effort = self.worklog.effort(day);
            let locked = self.cal_ui.locked.is_some();
            // Its own id for each day: the face doesn't glide between days.
            let changed = ui.push_id(day.to_string(), |ui| ui.add_enabled_ui(!locked, |ui| face::effort_wheel(ui, &mut effort).changed()).inner).inner;
            if changed {
                self.worklog.days.entry(day).or_default().effort = effort;
                self.cal_ui.dirty = Some(Instant::now());
            }
            match effort {
                Some(m) => ui.label(RichText::new(effort_text(m)).size(16.0).strong()),
                None => ui.label(RichText::new("Turn the wheel").color(p.muted)),
            };
            if self.worklog.worked(day) {
                let (label, hint) = if effort.is_some() { ("Clear", "Forget how much; the day still counts as worked") } else { ("Didn't work that day", "Take this day out of the streak") };
                // Today comes back by itself with the next edit.
                if (effort.is_some() || day != today) && ui.add_enabled(!locked, egui::Button::new(label).small()).on_hover_text(hint).clicked() {
                    match self.worklog.days.get_mut(&day) {
                        Some(d) if d.effort.is_some() => d.effort = None,
                        _ => {
                            self.worklog.days.remove(&day);
                        }
                    }
                    self.cal_ui.dirty = Some(Instant::now());
                }
            }
        });
    }

    fn day_events(&mut self, ui: &mut egui::Ui, settings: &CalendarSettings) {
        let p = theme::current(ui);
        let day = self.cal_ui.selected;
        ui.horizontal(|ui| {
            ui.label(RichText::new(day.strftime("%A %-d %B").to_string()).strong());
            if !settings.writable().is_empty() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icons::icon_button(ui, Icon::Plus, "Add an event").clicked() {
                        self.cal_ui.form = Some(super::EventForm::new(day));
                    }
                });
            }
        });
        if settings.accounts.is_empty() {
            ui.label(RichText::new("Link your own calendar to see and add events here.").color(p.muted));
            ui.add_space(4.0);
            for (label, kind) in [("Link Google Calendar", Kind::Google), ("Link Apple Calendar", Kind::Apple)] {
                if icons::secondary_button(ui, Icon::Calendar, label).clicked() {
                    self.cal_ui.link = Some(super::LinkDialog::new(kind));
                }
            }
            return;
        }
        let events = self.events_on(settings, day);
        if events.is_empty() {
            let reading = self.cal_ui.reading.is_some() && self.cal_ui.fetched_for.is_none();
            ui.label(RichText::new(if reading { "Reading your calendars…" } else { "Nothing planned." }).color(p.muted));
        }
        for (i, (e, color)) in events.into_iter().enumerate() {
            let d = &e.details;
            let title = if d.title.trim().is_empty() { "(no title)" } else { d.title.trim() };
            let r = egui::Frame::new().fill(p.surface).corner_radius(6.0).inner_margin(egui::Margin { left: 12, right: 8, top: 6, bottom: 6 }).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.add(egui::Label::new(title).wrap().selectable(false));
                ui.add(egui::Label::new(RichText::new(when(d)).small().color(p.muted)).selectable(false));
                if !d.location.trim().is_empty() {
                    ui.add(egui::Label::new(RichText::new(d.location.trim()).small().color(p.muted)).truncate().selectable(false));
                }
            });
            let rect = r.response.rect;
            ui.painter().rect_filled(egui::Rect::from_min_size(rect.min + vec2(4.0, 6.0), vec2(3.0, rect.height() - 12.0)), 1.5, color);
            let click = ui.interact(rect, ui.scope_id().with(("event", i)), Sense::click()).accessible_name(format!("Event: {title}")).on_hover_cursor(egui::CursorIcon::PointingHand);
            if click.clicked() {
                self.cal_ui.form = Some(super::EventForm::open(e, settings));
            }
        }
    }
}

/// "09:00 to 10:30", "All day", with dates when it's over several days.
fn when(d: &Details) -> String {
    let date = |at: jiff::civil::Date| at.strftime("%-d %b").to_string();
    let (first, last) = (d.start.date(), if d.all_day { d.end.date().yesterday().unwrap_or(d.end.date()) } else { d.end.date() });
    match (d.all_day, first == last) {
        (true, true) => "All day".into(),
        (true, false) => format!("{} to {}", date(first), date(last)),
        (false, true) if d.start == d.end => clock(d.start),
        (false, true) => format!("{} to {}", clock(d.start), clock(d.end)),
        (false, false) => format!("{} {} to {} {}", date(first), clock(d.start), date(last), clock(d.end)),
    }
}
