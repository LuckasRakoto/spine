//! The window to add, change or delete an event of a linked calendar.

use crate::app::WsState;
use crate::calendar::{self, CalendarSettings, Details, Event, Place};
use crate::job::Job;
use crate::theme;
use egui::RichText;
use jiff::civil::{Date, Time};

pub struct EventForm {
    /// The event being changed; None: a new one.
    old: Option<Event>,
    place: Option<Place>,
    pub title: String,
    location: String,
    notes: String,
    all_day: bool,
    /// As typed: "2026-05-14" and "09:30".
    pub from: (String, String),
    pub to: (String, String),
    /// Why it can't be changed here, if it can't.
    read_only: Option<&'static str>,
    confirm_delete: bool,
    job: Option<Job<()>>,
    error: Option<String>,
}

impl EventForm {
    pub fn new(day: Date) -> Self {
        // The next full hour, for an hour.
        let hour = jiff::ZonedDateTime::now().hour().min(21) + 1;
        let at = |h: i8| (day.to_string(), format!("{h:02}:00"));
        Self {
            old: None,
            place: None,
            title: String::new(),
            location: String::new(),
            notes: String::new(),
            all_day: false,
            from: at(hour),
            to: at(hour + 1),
            read_only: None,
            confirm_delete: false,
            job: None,
            error: None,
        }
    }

    pub fn open(e: Event, settings: &CalendarSettings) -> Self {
        let d = e.details.clone();
        let last = if d.all_day { d.end.date().yesterday().unwrap_or(d.end.date()) } else { d.end.date() };
        let read_only = if !settings.find(&e.place).is_some_and(|(_, c)| c.writable) {
            Some("This calendar can only be read.")
        } else if e.repeats {
            Some("This event repeats. Change it in its own calendar app, where you can choose between this date and all of them.")
        } else {
            None
        };
        let clock = super::month::clock;
        // For an all-day event, times to start from if it stops being one.
        let (from, to) = if d.all_day { ("09:00".into(), "10:00".into()) } else { (clock(d.start), clock(d.end)) };
        Self {
            place: Some(e.place.clone()),
            title: d.title,
            location: d.location,
            notes: d.notes,
            all_day: d.all_day,
            from: (d.start.date().to_string(), from),
            to: (last.to_string(), to),
            read_only,
            old: Some(e),
            ..Self::new(d.start.date())
        }
    }

    pub fn details(&self) -> Result<Details, String> {
        if self.title.trim().is_empty() {
            return Err("Give the event a title.".into());
        }
        let date = |s: &str| s.trim().parse::<Date>().map_err(|_| format!("“{}” isn't a date. Write it like 2026-05-14.", s.trim()));
        let time = |s: &str| Time::strptime("%H:%M", s.trim()).map_err(|_| format!("“{}” isn't a time. Write it like 09:30.", s.trim()));
        let (first, last) = (date(&self.from.0)?, date(&self.to.0)?);
        let (start, end) = if self.all_day {
            let after = last.tomorrow().map_err(|_| "That date can't be used.")?;
            (first.at(0, 0, 0, 0), after.at(0, 0, 0, 0))
        } else {
            (first.to_datetime(time(&self.from.1)?), last.to_datetime(time(&self.to.1)?))
        };
        if end < start || (self.all_day && end <= start) {
            return Err("It ends before it starts.".into());
        }
        Ok(Details { title: self.title.trim().into(), location: self.location.trim().into(), notes: self.notes.trim().into(), start, end, all_day: self.all_day })
    }

    fn fields(&mut self, ui: &mut egui::Ui, settings: &CalendarSettings) {
        let line = |s| egui::TextEdit::singleline(s).desired_width(280.0);
        ui.label("Title");
        let title = ui.add(line(&mut self.title)).labelled_by(ui.label("").id);
        title.accessible_name("Event title");
        ui.end_row();
        ui.label("Calendar");
        let name = self.place.as_ref().and_then(|p| settings.find(p)).map_or("", |(_, c)| &c.name);
        if self.old.is_some() {
            ui.label(name);
        } else {
            egui::ComboBox::from_id_salt("event-calendar").width(200.0).selected_text(name).show_ui(ui, |ui| {
                for (place, c) in settings.writable() {
                    ui.selectable_value(&mut self.place, Some(place), &c.name);
                }
            });
        }
        ui.end_row();
        ui.label("");
        ui.checkbox(&mut self.all_day, "All day");
        ui.end_row();
        for (label, (date, time)) in [("From", &mut self.from), ("To", &mut self.to)] {
            ui.label(label);
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(date).desired_width(100.0).hint_text("2026-05-14"));
                if !self.all_day {
                    ui.add(egui::TextEdit::singleline(time).desired_width(60.0).hint_text("09:30"));
                }
            });
            ui.end_row();
        }
        ui.label("Place");
        ui.add(line(&mut self.location));
        ui.end_row();
        ui.label("Notes");
        ui.add(egui::TextEdit::multiline(&mut self.notes).desired_width(280.0).desired_rows(3));
        ui.end_row();
    }
}

impl WsState {
    pub(super) fn event_dialog(&mut self, ctx: &egui::Context, settings: &mut CalendarSettings) {
        let Some(mut f) = self.cal_ui.form.take() else { return };
        if f.place.is_none() {
            f.place = settings.writable().first().map(|(p, _)| p.clone());
        }
        if let Some(result) = f.job.as_ref().and_then(Job::poll) {
            f.job = None;
            match result {
                Ok(()) => {
                    if f.old.is_none() {
                        settings.last_used = f.place.clone();
                    }
                    self.cal_ui.refresh();
                    return;
                }
                Err(e) => f.error = Some(e),
            }
        }
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("calendar-event")).show(ctx, |ui| {
            let p = theme::current(ui);
            ui.set_width(390.0);
            ui.label(RichText::new(if f.old.is_some() { "Event" } else { "New event" }).strong().size(16.0));
            ui.add_space(6.0);
            let busy = f.job.is_some();
            ui.add_enabled_ui(!busy && f.read_only.is_none(), |ui| {
                egui::Grid::new("event-fields").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| f.fields(ui, settings));
            });
            if let Some(why) = f.read_only {
                ui.label(RichText::new(why).color(p.muted));
            }
            if let Some(e) = &f.error {
                ui.add(egui::Label::new(RichText::new(e).color(p.error)).wrap());
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if busy {
                    ui.spinner();
                }
                if f.read_only.is_none() {
                    let save = egui::Button::new(RichText::new("Save event").color(p.on_accent)).fill(p.accent);
                    if ui.add_enabled(!busy && f.place.is_some(), save).clicked() {
                        match f.details() {
                            Ok(d) => {
                                f.error = None;
                                let (settings, place, old) = (settings.clone(), f.place.clone().unwrap_or_default(), f.old.clone());
                                f.job = Some(Job::spawn(ctx, move || calendar::save(&settings, &place, old.as_ref(), &d)));
                            }
                            Err(e) => f.error = Some(e),
                        }
                    }
                }
                if ui.button(if f.read_only.is_some() { "Close" } else { "Cancel" }).clicked() {
                    close = true;
                }
                if let (Some(old), None) = (&f.old, f.read_only) {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = if f.confirm_delete { "Really delete?" } else { "Delete" };
                        if ui.add_enabled(!busy, egui::Button::new(RichText::new(label).color(p.error))).clicked() {
                            if f.confirm_delete {
                                let (settings, old) = (settings.clone(), old.clone());
                                f.job = Some(Job::spawn(ctx, move || calendar::delete(&settings, &old)));
                            }
                            f.confirm_delete = !f.confirm_delete;
                        }
                    });
                }
            });
        });
        // Not by a click beside it, which would lose what was typed.
        close |= f.job.is_none() && modal.is_top_modal && ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if !close {
            self.cal_ui.form = Some(f);
        }
    }
}
