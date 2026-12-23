//! The calendar's page: the month in the middle, and on the right the
//! streak, the wheel for how much was done, and the day's events.

use crate::app::WsState;
use crate::calendar::worklog::WorkLog;
use crate::calendar::{self, Account, CalendarSettings, Event, Fetched, Kind};
use crate::config::AppConfig;
use crate::icons::{self, Icon};
use crate::job::Job;
use crate::theme;
use egui::{Color32, RichText};
use jiff::ToSpan;
use jiff::civil::Date;
use std::time::{Duration, Instant};

mod day;
mod event_form;
mod face;
mod link;
mod month;

use event_form::EventForm;
use link::LinkDialog;

/// Linked calendars are read again after this long, while the page shows.
const REFRESH: Duration = Duration::from_secs(300);

/// What a read of the linked calendars was for.
#[derive(Clone, PartialEq)]
struct Wanted {
    accounts: Vec<Account>,
    from: Date,
    to: Date,
}

pub struct CalendarUi {
    /// The day chosen; the month shown is its month.
    pub selected: Date,
    /// The current day, to follow midnight.
    today: Date,
    /// When the work log last changed (saved after a short delay).
    pub dirty: Option<Instant>,
    /// The work log could not be read: don't overwrite it.
    pub locked: Option<String>,
    fetched: Fetched,
    fetched_for: Option<(Wanted, Instant)>,
    reading: Option<(Wanted, Job<Fetched>)>,
    pub form: Option<EventForm>,
    pub link: Option<LinkDialog>,
}

impl CalendarUi {
    pub fn with_lock(locked: Option<String>) -> Self {
        let today = calendar::today();
        Self { selected: today, today, dirty: None, locked, fetched: Fetched::default(), fetched_for: None, reading: None, form: None, link: None }
    }

    /// Read the linked calendars again now.
    pub fn refresh(&mut self) {
        self.fetched_for = None;
    }

    /// Read the linked calendars when they're out of date.
    fn keep_fresh(&mut self, ctx: &egui::Context, settings: &CalendarSettings) {
        if let Some((wanted, job)) = &self.reading
            && let Some(result) = job.poll()
        {
            self.fetched = result.unwrap_or_else(|e| Fetched { events: vec![], errors: vec![e] });
            self.fetched_for = Some((wanted.clone(), Instant::now()));
            self.reading = None;
        }
        if settings.accounts.is_empty() {
            self.fetched = Fetched::default();
            self.fetched_for = None;
            return;
        }
        let month = self.selected.first_of_month();
        let wanted = Wanted {
            accounts: settings.accounts.clone(),
            from: month.checked_sub(1.month()).unwrap_or(month),
            to: month.checked_add(2.months()).unwrap_or(month),
        };
        let fresh = self.fetched_for.as_ref().is_some_and(|(w, at)| *w == wanted && at.elapsed() < REFRESH);
        if !fresh && self.reading.is_none() {
            let settings = settings.clone();
            let (from, to) = (wanted.from, wanted.to);
            self.reading = Some((wanted, Job::spawn(ctx, move || Ok(calendar::fetch(&settings, from, to)))));
        }
    }
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

impl WsState {
    pub fn worklog_path(&self) -> std::path::PathBuf {
        self.ws.meta_dir().join("worklog.json")
    }

    pub fn load_worklog(ws: &crate::workspace::Workspace) -> (WorkLog, Option<String>) {
        match WorkLog::load(&ws.meta_dir().join("worklog.json")) {
            Ok(l) => (l, None),
            Err(e) => (WorkLog::default(), Some(e)),
        }
    }

    /// The project was worked on just now: today counts for the streak.
    pub fn log_work(&mut self) {
        let today = calendar::today();
        if self.worklog.mark(today) {
            log::info!("work log: {today} counts, a streak of {}", self.worklog.streak(today));
            self.cal_ui.dirty = Some(Instant::now());
        }
    }

    pub fn save_worklog_now(&mut self) {
        if self.cal_ui.locked.is_some() || self.cal_ui.dirty.take().is_none() {
            return;
        }
        if let Err(e) = self.worklog.save(&self.worklog_path()) {
            self.toasts.error(format!("Saving the work log failed: {e}"));
        }
    }

    /// Debounced autosave and the view shortcut; called every frame.
    pub fn tick_calendar(&mut self, ctx: &egui::Context) {
        if self.form.is_none() && crate::keymap::pressed(ctx, crate::keymap::Command::ViewCalendar) {
            self.view = crate::app::View::Calendar;
        }
        // Whiteboards and the grapher are work too.
        if self.board_ui.dirty.is_some() || self.graph_ui.dirty.is_some() {
            self.log_work();
        }
        if let Some(t) = self.cal_ui.dirty {
            if t.elapsed() > Duration::from_millis(800) {
                self.save_worklog_now();
            } else {
                ctx.request_repaint_after(Duration::from_millis(850));
            }
        }
    }

    pub fn calendar_view(&mut self, ui: &mut egui::Ui, cfg: &mut AppConfig) {
        let p = theme::current(ui);
        let ctx = ui.ctx().clone();
        let today = calendar::today();
        if self.cal_ui.today != today {
            // Past midnight: follow, unless another day was chosen.
            if self.cal_ui.selected == self.cal_ui.today {
                self.cal_ui.selected = today;
            }
            self.cal_ui.today = today;
        }
        self.cal_ui.keep_fresh(&ctx, &cfg.calendar);
        egui::Panel::right("calendar-day")
            .resizable(false)
            .exact_size(300.0)
            .frame(egui::Frame::new().fill(p.panel).inner_margin(egui::Margin { left: 16, right: 10, top: 14, bottom: 8 }))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.set_width(ui.available_width() - 8.0);
                    self.day_panel(ui, &cfg.calendar);
                });
            });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.sunken).inner_margin(16)).show(ui, |ui| {
            if let Some(e) = &self.cal_ui.locked {
                ui.colored_label(p.error, format!("The work log could not be read, so it will not be changed until it is fixed:\n{e}"));
                ui.add_space(8.0);
            }
            self.calendar_bar(ui, &mut cfg.calendar);
            for e in &self.cal_ui.fetched.errors {
                ui.add(egui::Label::new(RichText::new(e).small().color(p.error)).wrap());
            }
            ui.add_space(8.0);
            self.month_grid(ui, &cfg.calendar);
        });
        self.event_dialog(&ctx, &mut cfg.calendar);
        self.link_dialog(&ctx, &mut cfg.calendar);
    }

    /// The month's name, the way to other months, and the linked calendars.
    fn calendar_bar(&mut self, ui: &mut egui::Ui, settings: &mut CalendarSettings) {
        ui.horizontal(|ui| {
            let selected = self.cal_ui.selected;
            if ui.button("‹").on_hover_text("Previous month").clicked() {
                self.cal_ui.selected = selected.checked_sub(1.month()).unwrap_or(selected);
            }
            if ui.button("›").on_hover_text("Next month").clicked() {
                self.cal_ui.selected = selected.checked_add(1.month()).unwrap_or(selected);
            }
            if ui.button("Today").clicked() {
                self.cal_ui.selected = self.cal_ui.today;
            }
            ui.add_space(6.0);
            ui.label(RichText::new(selected.strftime("%B %Y").to_string()).strong().size(18.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let menu = icons::secondary_button(ui, Icon::Calendar, "Calendars");
                egui::Popup::menu(&menu).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                    ui.set_min_width(260.0);
                    self.calendars_menu(ui, settings);
                });
                if !settings.accounts.is_empty() {
                    if self.cal_ui.reading.is_some() {
                        ui.spinner();
                    } else if icons::icon_button(ui, Icon::Refresh, "Refresh the linked calendars").clicked() {
                        self.cal_ui.refresh();
                    }
                }
            });
        });
    }

    fn calendars_menu(&mut self, ui: &mut egui::Ui, settings: &mut CalendarSettings) {
        let p = theme::current(ui);
        let mut unlink = None;
        for (i, a) in settings.accounts.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                let kind = match a.kind {
                    Kind::Google => "Google",
                    Kind::Apple => "Apple",
                    Kind::Link => "Read only",
                };
                ui.label(RichText::new(format!("{kind} · {}", a.user)).small().color(p.muted));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Unlink").on_hover_text("Forget this account here. Its events aren't touched.").clicked() {
                        unlink = Some(i);
                    }
                });
            });
            for c in &mut a.calendars {
                ui.horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot.center(), 5.0, rgb(c.color));
                    ui.checkbox(&mut c.shown, &c.name);
                });
            }
            ui.separator();
        }
        if let Some(i) = unlink {
            let a = settings.accounts.remove(i);
            self.toasts.info(format!("{} is unlinked", a.user));
            if a.kind == Kind::Google && a.server.is_empty() {
                calendar::oauth::revoke(a.secret);
            }
        }
        for (label, kind) in [("Link Google Calendar…", Kind::Google), ("Link Apple Calendar…", Kind::Apple), ("Add a calendar by its address…", Kind::Link)] {
            if ui.button(label).clicked() {
                self.cal_ui.link = Some(LinkDialog::new(kind));
                ui.close();
            }
        }
        ui.label(RichText::new("Linked calendars are yours: they stay on this computer, not in the project.").small().color(p.muted));
    }

    /// The events shown on `day`.
    fn events_on(&self, settings: &CalendarSettings, day: Date) -> Vec<(Event, Color32)> {
        let shown = |e: &&Event| e.details.on(day);
        self.cal_ui
            .fetched
            .events
            .iter()
            .filter(shown)
            .filter_map(|e| settings.find(&e.place).filter(|(_, c)| c.shown).map(|(_, c)| (e.clone(), rgb(c.color))))
            .collect()
    }
}
