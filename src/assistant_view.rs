//! The Ask AI panel beside the editor: a chat about LaTeX, wording and
//! grammar (see [`crate::assistant`]).

use crate::app::{View, WsState};
use crate::assistant::{Piece, Role};
use egui::{Key, Modifiers};

/// Questions to start from, shown in an empty chat.
const EXAMPLES: &[&str] = &[
    "Check the grammar and spelling of the selected text.",
    "Make the selected paragraph clearer and more concise.",
    "How do I put two figures side by side, each with its own caption?",
    "How do I make a table with booktabs that fits the page width?",
];

/// What the user did in the panel this frame.
enum Action {
    Send,
    Insert(String),
    Copy(String),
    Example(&'static str),
    Retry,
    Cancel,
    Clear,
    Close,
    OpenSettings,
}

impl WsState {
    /// Show or hide the panel; it takes the keyboard when shown.
    pub fn set_assistant_shown(&mut self, show: bool) {
        self.show_assistant = show;
        self.assistant.focus_input = show;
    }

    pub fn assistant_panel(&mut self, ui: &mut egui::Ui) {
        let mut action: Option<Action> = None;
        let attach_text = self.editor.active_doc().and_then(|d| crate::assistant::text_attachment(&d.rel, &d.text, d.selection.clone()));
        let attach_errors = self.last_outcome.as_ref().and_then(|o| crate::assistant::errors_attachment(&o.diagnostics));
        let access = self.ai.access();
        let provider = self.ai.provider.name();
        let model = self.ai.model().to_string();

        egui::Panel::right("assistant").resizable(true).default_size(340.0).min_size(260.0).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.strong("Ask AI");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("×").on_hover_text(crate::keymap::fill(ui.ctx(), "Close ({key:toggle-assistant})")).clicked() {
                        action = Some(Action::Close);
                    }
                    let any = !self.assistant.messages.is_empty() || self.assistant.error.is_some();
                    if ui.add_enabled(any, egui::Button::new("New chat").small()).on_hover_text("Start over: the AI forgets this conversation").clicked() {
                        action = Some(Action::Clear);
                    }
                });
            });
            ui.separator();

            if access.is_none() {
                ui.add_space(8.0);
                ui.label(format!(
                    "Ask AI answers questions about LaTeX, wording and grammar. It uses AI through {provider}, like the paper overviews: add an API key in Settings > AI (both OpenRouter and Groq have free plans)."
                ));
                ui.add_space(6.0);
                if ui.button("Open Settings > AI").clicked() {
                    action = Some(Action::OpenSettings);
                }
                return;
            }

            // The question box, at the bottom.
            egui::Panel::bottom("assistant-compose").show_separator_line(true).show(ui, |ui| {
                ui.add_space(6.0);
                match &attach_text {
                    Some(a) => {
                        ui.checkbox(&mut self.assistant.attach_text, format!("Include {}", a.label))
                            .on_hover_text("Sent with the question, so the AI can see what you're asking about. Select text in the editor to send just that.");
                    }
                    None => {
                        ui.weak("Open a file to ask about its text.");
                    }
                }
                if let Some(a) = &attach_errors {
                    ui.checkbox(&mut self.assistant.attach_errors, format!("Include {}", a.label));
                }
                let input_id = egui::Id::unique("assistant-question");
                let busy = self.assistant.busy();
                // Enter sends; Shift+Enter is a new line (consume_key ignores Shift).
                let has_focus = ui.memory(|m| m.has_focus(input_id));
                let enter = has_focus && !busy && ui.input_mut(|i| !i.modifiers.shift && i.consume_key(Modifiers::NONE, Key::Enter));
                let r = ui.add(
                    egui::TextEdit::multiline(&mut self.assistant.input)
                        .id(input_id)
                        .hint_text("Ask about LaTeX, wording or grammar…")
                        .desired_rows(3)
                        .desired_width(f32::INFINITY),
                );
                if std::mem::take(&mut self.assistant.focus_input) {
                    r.request_focus();
                }
                let ready = !busy && !self.assistant.input.trim().is_empty();
                ui.horizontal(|ui| {
                    if ui.add_enabled(ready, egui::Button::new("Send")).clicked() || (enter && ready) {
                        action = Some(Action::Send);
                    }
                    ui.add(egui::Label::new(egui::RichText::new("Enter sends · Shift+Enter: new line").weak()).wrap());
                });
                ui.weak(format!("Sent to {provider} ({model}) only when you press Send."));
                ui.add_space(4.0);
            });

            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                    if self.assistant.messages.is_empty() && !self.assistant.busy() {
                        ui.add_space(6.0);
                        ui.weak("Ask anything about LaTeX, or select text in the editor and ask for a grammar check or a clearer wording. For example:");
                        ui.add_space(4.0);
                        for ex in EXAMPLES {
                            if ui.add(egui::Button::new(*ex).wrap()).clicked() {
                                action = Some(Action::Example(ex));
                            }
                        }
                    }
                    for m in &self.assistant.messages {
                        ui.add_space(6.0);
                        match m.role {
                            Role::User => {
                                egui::Frame::new().fill(ui.visuals().faint_bg_color).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(&m.text);
                                    for a in &m.attachments {
                                        ui.weak(egui::RichText::new(format!("+ {}", a.label)).small());
                                    }
                                });
                            }
                            Role::Assistant => {
                                ui.weak(egui::RichText::new(format!("AI · {}", m.model.as_deref().unwrap_or(""))).small());
                                for piece in crate::assistant::pieces(&m.text) {
                                    match piece {
                                        Piece::Text(t) => {
                                            ui.label(t);
                                        }
                                        Piece::Code(code) => code_block(ui, code, &mut action),
                                    }
                                }
                                if ui.small_button("Copy answer").clicked() {
                                    action = Some(Action::Copy(m.text.clone()));
                                }
                            }
                        }
                    }
                    if self.assistant.busy() {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.weak("Thinking…");
                            if ui.small_button("Cancel").clicked() {
                                action = Some(Action::Cancel);
                            }
                        });
                    }
                    if let Some(e) = &self.assistant.error {
                        ui.add_space(6.0);
                        ui.colored_label(ui.visuals().error_fg_color, e);
                        if ui.button("Try again").clicked() {
                            action = Some(Action::Retry);
                        }
                    }
                });
            });
        });

        match action {
            None => {}
            Some(Action::Send) => {
                let Some(access) = access else { return };
                let question = std::mem::take(&mut self.assistant.input);
                let mut attachments = Vec::new();
                if self.assistant.attach_text
                    && let Some(a) = attach_text
                {
                    attachments.push(a);
                }
                if self.assistant.attach_errors
                    && let Some(a) = attach_errors
                {
                    attachments.push(a);
                }
                self.assistant.send(ui.ctx(), access, &model, &question, attachments);
                self.assistant.focus_input = true;
            }
            Some(Action::Retry) => {
                if let Some(access) = access {
                    self.assistant.resend(ui.ctx(), access, &model);
                }
            }
            Some(Action::Insert(code)) => {
                if self.editor.replace_selection(&code) {
                    self.request_scan();
                } else {
                    self.toasts.info("Open a file to insert into.");
                }
            }
            Some(Action::Copy(text)) => {
                ui.ctx().copy_text(text);
                self.toasts.info("Copied.");
            }
            Some(Action::Example(ex)) => {
                self.assistant.input = ex.to_string();
                self.assistant.focus_input = true;
            }
            Some(Action::Cancel) => self.assistant.cancel(),
            Some(Action::Clear) => self.assistant.clear(),
            Some(Action::Close) => self.set_assistant_shown(false),
            Some(Action::OpenSettings) => {
                self.view = View::Settings;
                self.prefs.tab = crate::settings_view::SettingsTab::Ai;
            }
        }
    }
}

/// A code block of an answer, with Copy and Insert.
fn code_block(ui: &mut egui::Ui, code: String, action: &mut Option<Action>) {
    egui::Frame::new().fill(ui.visuals().extreme_bg_color).corner_radius(4.0).inner_margin(6.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(egui::Label::new(egui::RichText::new(&code).monospace()).wrap());
        ui.horizontal(|ui| {
            if ui.small_button("Insert").on_hover_text("Put this in the editor, in place of the selection (or at the cursor)").clicked() {
                *action = Some(Action::Insert(code.clone()));
            }
            if ui.small_button("Copy").clicked() {
                *action = Some(Action::Copy(code.clone()));
            }
        });
    });
}
