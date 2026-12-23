//! The window to link a Google or Apple calendar, or one by its address.

use crate::app::WsState;
use crate::calendar::oauth::SignIn;
use crate::calendar::{self, Account, CalendarSettings, GoogleClient, Kind};
use crate::job::Job;
use crate::theme;
use egui::RichText;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const GOOGLE_CONSOLE: &str = "https://console.cloud.google.com/apis/credentials";
const GOOGLE_API: &str = "https://console.cloud.google.com/apis/library/calendar-json.googleapis.com";
const APPLE_ACCOUNT: &str = "https://account.apple.com/account/manage";

pub struct LinkDialog {
    kind: Kind,
    pub user: String,
    pub password: String,
    pub address: String,
    pub name: String,
    /// Another server than Apple's (tests).
    pub server: String,
    job: Option<Job<Account>>,
    error: Option<String>,
    /// Stops waiting for the browser when the window closes.
    cancel: Arc<AtomicBool>,
    /// The sign-in page, in case the browser didn't open.
    page: Option<String>,
}

impl Drop for LinkDialog {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl LinkDialog {
    pub fn new(kind: Kind) -> Self {
        let empty = String::new;
        Self { kind, user: empty(), password: empty(), address: empty(), name: empty(), server: empty(), job: None, error: None, cancel: Default::default(), page: None }
    }

    fn google(&mut self, ui: &mut egui::Ui, settings: &mut CalendarSettings) -> bool {
        let p = theme::current(ui);
        ui.label("Your browser opens Google's page, where you choose the account. Spine can then show, add and change its events.");
        if GoogleClient::built_in().is_none() {
            ui.add_space(6.0);
            ui.label("This copy of Spine isn't registered with Google yet, so it needs a client ID. You make one once, for free:");
            ui.horizontal_wrapped(|ui| {
                ui.label("1. Turn on the");
                ui.hyperlink_to("Google Calendar API", GOOGLE_API);
                ui.label("in a Google Cloud project.");
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("2. In");
                ui.hyperlink_to("Credentials", GOOGLE_CONSOLE);
                ui.label("create an OAuth client ID of the type “Desktop app”. Google asks to set up a consent screen first: add yourself as a test user there.");
            });
            ui.label("3. Paste its ID and secret here.");
            ui.add_space(4.0);
            egui::Grid::new("google-client").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                ui.label("Client ID");
                ui.add(egui::TextEdit::singleline(&mut settings.google_client.id).hint_text("….apps.googleusercontent.com").desired_width(300.0));
                ui.end_row();
                ui.label("Client secret");
                ui.add(egui::TextEdit::singleline(&mut settings.google_client.secret).password(true).desired_width(300.0));
                ui.end_row();
            });
            ui.label(RichText::new("Only want to see your events? Add the calendar by its address instead: Google's calendar settings show a “Secret address in iCal format”.").small().color(p.muted));
        }
        ui.add_space(6.0);
        if let (true, Some(page)) = (self.job.is_some(), &self.page) {
            ui.horizontal_wrapped(|ui| {
                ui.label("Waiting for Google's page.");
                ui.hyperlink_to("Open it again", page);
            });
        }
        let client = settings.google_client.or_built_in();
        if ui.add_enabled(client.is_some() && self.job.is_none(), egui::Button::new("Sign in with Google")).clicked()
            && let Some(client) = client
        {
            match SignIn::start(client.clone()) {
                Ok(s) => {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(&s.address));
                    self.page = Some(s.address.clone());
                    let cancel = self.cancel.clone();
                    self.job = Some(Job::spawn(ui.ctx(), move || calendar::google::connect(&client, s.finish(&cancel)?, "")));
                }
                Err(e) => self.error = Some(e),
            }
            return true;
        }
        false
    }

    fn apple(&mut self, ui: &mut egui::Ui) -> bool {
        let p = theme::current(ui);
        ui.label("Apple gives other apps access with an app-specific password, made for Spine alone.");
        ui.horizontal_wrapped(|ui| {
            ui.label("Create one at");
            ui.hyperlink_to("account.apple.com", APPLE_ACCOUNT);
            ui.label("under Sign-In and Security > App-Specific Passwords.");
        });
        ui.add_space(6.0);
        egui::Grid::new("apple-account").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
            ui.label("Apple Account");
            ui.add(egui::TextEdit::singleline(&mut self.user).hint_text("the e-mail address you sign in with").desired_width(280.0));
            ui.end_row();
            ui.label("App password");
            ui.add(egui::TextEdit::singleline(&mut self.password).password(true).hint_text("xxxx-xxxx-xxxx-xxxx").desired_width(280.0));
            ui.end_row();
        });
        ui.label(RichText::new("Calendars must be in iCloud: ones kept only on a Mac can't be reached.").small().color(p.muted));
        ui.add_space(6.0);
        let ready = !self.user.trim().is_empty() && !self.password.trim().is_empty() && self.job.is_none();
        if ui.add_enabled(ready, egui::Button::new("Link")).clicked() {
            let (user, password, server) = (self.user.clone(), self.password.clone(), self.server.clone());
            self.job = Some(Job::spawn(ui.ctx(), move || calendar::caldav::connect(&user, &password, &server)));
            return true;
        }
        false
    }

    fn link(&mut self, ui: &mut egui::Ui) -> bool {
        ui.label("Any calendar with an iCal address can be shown here, to look at only. In Google Calendar it's in the calendar's settings; in Apple Calendar, share the calendar as a public one.");
        ui.add_space(6.0);
        egui::Grid::new("calendar-link").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
            ui.label("Address");
            ui.add(egui::TextEdit::singleline(&mut self.address).hint_text("https://… or webcal://…").desired_width(300.0));
            ui.end_row();
            ui.label("Name");
            ui.add(egui::TextEdit::singleline(&mut self.name).hint_text("the calendar's own").desired_width(300.0));
            ui.end_row();
        });
        ui.add_space(6.0);
        if ui.add_enabled(!self.address.trim().is_empty() && self.job.is_none(), egui::Button::new("Add calendar")).clicked() {
            let (address, name) = (self.address.clone(), self.name.clone());
            self.job = Some(Job::spawn(ui.ctx(), move || calendar::subscribe(&address, &name)));
            return true;
        }
        false
    }
}

impl WsState {
    pub(super) fn link_dialog(&mut self, ctx: &egui::Context, settings: &mut CalendarSettings) {
        let Some(mut d) = self.cal_ui.link.take() else { return };
        if let Some(result) = d.job.as_ref().and_then(Job::poll) {
            d.job = None;
            match result {
                Ok(account) => {
                    self.toasts.info(format!("{} is linked", account.user));
                    settings.add(account);
                    return;
                }
                Err(e) => d.error = Some(e),
            }
        }
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("calendar-link-dialog")).show(ctx, |ui| {
            let p = theme::current(ui);
            ui.set_width(440.0);
            let title = match d.kind {
                Kind::Google => "Link Google Calendar",
                Kind::Apple => "Link Apple Calendar",
                Kind::Link => "Add a calendar by its address",
            };
            ui.label(RichText::new(title).strong().size(16.0));
            ui.add_space(6.0);
            let started = match d.kind {
                Kind::Google => d.google(ui, settings),
                Kind::Apple => d.apple(ui),
                Kind::Link => d.link(ui),
            };
            if started && d.job.is_some() {
                d.error = None;
            }
            if let Some(e) = &d.error {
                ui.add(egui::Label::new(RichText::new(e).color(p.error)).wrap());
            }
            ui.add_space(4.0);
            ui.label(RichText::new("The access is saved as plain text in your preferences file on this computer, never in the project.").small().color(p.muted));
            ui.horizontal(|ui| {
                close = ui.button("Cancel").clicked();
                if d.job.is_some() {
                    ui.spinner();
                }
            });
        });
        close |= modal.is_top_modal && ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if !close {
            self.cal_ui.link = Some(d);
        }
    }
}
