//! The Chatbot panel beside the editor: a chat about LaTeX, wording and
//! grammar (see [`crate::assistant`]).

use crate::app::{View, WsState};
use crate::assistant::{Change, Piece, Proposal, Role};
use std::sync::Arc;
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
    /// Put the code in place of the passage it rewrites: (passage, code).
    Apply(String, String),
    Copy(String),
    Example(&'static str),
    Retry,
    Cancel,
    Clear,
    Close,
    OpenSettings,
    AddSelection,
    AddFile(String),
    Unpin(usize),
}

impl WsState {
    /// Show or hide the panel; it takes the keyboard when shown.
    pub fn set_assistant_shown(&mut self, show: bool) {
        self.show_assistant = show;
        self.assistant.focus_input = show;
    }

    /// The editor's selection, for the next question (⌘L or the editor's
    /// menu, like VS Code's "Add selection to chat").
    pub fn add_selection_to_assistant(&mut self) {
        let Some(a) = self.editor.active_doc().and_then(|d| crate::assistant::selection_attachment(&d.rel, &d.text, d.selection.clone())) else {
            self.toasts.info("Select some text in the editor first.");
            return;
        };
        if !self.assistant.pin(a) {
            self.toasts.info("That passage is already in the chatbot.");
        }
        self.set_assistant_shown(true);
    }

    /// A whole file of the thesis (`rel`), for the next question: its text in
    /// the editor when open (unsaved changes included), else on disk.
    pub fn add_file_to_assistant(&mut self, rel: &str) {
        let path = self.ws.root.join(rel);
        if !crate::workspace::is_text_file(&path) {
            self.toasts.info(format!("{rel} isn't a text file the chatbot can read."));
            return;
        }
        let text = match self.editor.text_of(&path) {
            Some(t) => t.to_string(),
            None => match std::fs::read_to_string(&path) {
                Ok(t) => t,
                Err(e) => {
                    self.toasts.error(format!("Could not read {rel}: {e}"));
                    return;
                }
            },
        };
        let Some(a) = crate::assistant::file_attachment(rel, &text) else {
            self.toasts.info(format!("{rel} is empty."));
            return;
        };
        if text.chars().count() > crate::assistant::MAX_FILE_CHARS {
            self.toasts.info(format!("{rel} is long: only its first part goes to the chatbot. Select a passage to ask about a later one."));
        }
        if !self.assistant.pin(a) {
            self.toasts.info(format!("{rel} is already in the chatbot."));
        }
        self.set_assistant_shown(true);
    }

    /// The thesis's text files, for the "+ Add file" menu: the open file first.
    fn text_files(&self) -> Vec<String> {
        fn walk(nodes: &[crate::workspace::FileNode], out: &mut Vec<String>) {
            for n in nodes {
                if n.is_dir {
                    walk(&n.children, out);
                } else if crate::workspace::is_text_file(std::path::Path::new(&n.rel)) {
                    out.push(n.rel.clone());
                }
            }
        }
        let mut files = Vec::new();
        walk(&self.file_tree, &mut files);
        if let Some(active) = self.editor.active_doc().map(|d| d.rel.clone())
            && let Some(i) = files.iter().position(|f| *f == active)
        {
            let f = files.remove(i);
            files.insert(0, f);
        }
        files
    }

    pub fn assistant_panel(&mut self, ui: &mut egui::Ui) {
        // Closed, and done sliding out: nothing to work out.
        if !self.show_assistant && !self.assistant.panel_drawn {
            return;
        }
        let mut action: Option<Action> = None;
        let attach_text = self.editor.active_doc().and_then(|d| crate::assistant::text_attachment(&d.rel, &d.text, d.selection.clone()));
        let attach_errors = self.last_outcome.as_ref().and_then(|o| crate::assistant::errors_attachment(&o.diagnostics));
        let access = self.ai.access();
        let provider = self.ai.provider.name();
        let model = self.ai.model().to_string();

        let panel = egui::Panel::right("assistant").resizable(true).default_size(340.0).min_size(260.0);
        let shown = crate::theme::slide(panel, ui, self.show_assistant, |ui| {
            ui.horizontal(|ui| {
                ui.strong("Chatbot");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("×").on_hover_text(crate::keymap::fill(ui.ctx(), "Close ({key:toggle-assistant})")).clicked() {
                        action = Some(Action::Close);
                    }
                    let any = !self.assistant.messages.is_empty() || self.assistant.error.is_some();
                    if ui.add_enabled(any, egui::Button::new("New chat").small()).on_hover_text("Start over: the chatbot forgets this conversation").clicked() {
                        action = Some(Action::Clear);
                    }
                });
            });
            ui.separator();

            if access.is_none() {
                ui.add_space(8.0);
                ui.label(format!(
                    "The chatbot answers questions about LaTeX, wording and grammar. It uses AI through {provider}, like the paper overviews: add an API key in Settings > AI (both OpenRouter and Groq have free plans)."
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
                // Passages added with ⌘L or the editor's menu, sent instead of
                // the automatic one.
                for (i, a) in self.assistant.pinned.iter().enumerate() {
                    // Each passage gets its own id, so their × don't clash.
                    ui.push_id(("pinned", &a.label), |ui| {
                        egui::Frame::new().fill(ui.visuals().faint_bg_color).corner_radius(4.0).inner_margin(egui::Margin::symmetric(6, 2)).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let preview: String = a.text.chars().take(600).collect();
                                ui.label(egui::RichText::new(&a.label).small()).on_hover_text(egui::RichText::new(preview).monospace());
                                if ui.small_button("×").on_hover_text("Don't send this").clicked() {
                                    action = Some(Action::Unpin(i));
                                }
                            });
                        });
                    });
                }
                let can_add = self.editor.active_doc().is_some_and(|d| crate::assistant::selection_attachment(&d.rel, &d.text, d.selection.clone()).is_some());
                // The automatic passage gives way to what was added.
                if self.assistant.pinned.is_empty() {
                    match &attach_text {
                        Some(a) => {
                            ui.checkbox(&mut self.assistant.attach_text, format!("Include {}", a.label)).on_hover_text(
                                "Sent with the question, so the chatbot can see what you're asking about. Select text in the editor to send just that, or add passages with Add selection.",
                            );
                        }
                        None => {
                            ui.weak("Open a file to ask about its text.");
                        }
                    }
                }
                let hint = crate::keymap::fill(ui.ctx(), "Add the editor's selection to this question ({key:add-to-assistant}, or right-click in the editor). Add several, from any file.");
                ui.horizontal(|ui| {
                    if ui.add_enabled(can_add, egui::Button::new("+ Add selection").small()).on_hover_text(hint.as_str()).on_disabled_hover_text(hint.as_str()).clicked() {
                        action = Some(Action::AddSelection);
                    }
                    let files = self.text_files();
                    let active = self.editor.active_doc().map(|d| d.rel.clone());
                    // A small button like "+ Add selection", opening a list of files.
                    let add_file = ui
                        .add_enabled(!files.is_empty(), egui::Button::new("+ Add file").small())
                        .on_hover_text("Add a whole file of the project to this question (or right-click it in Files). Long files are cut.");
                    egui::Popup::menu(&add_file).show(|ui| {
                        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                            for f in &files {
                                let label = if active.as_deref() == Some(f.as_str()) { format!("{f} (open)") } else { f.clone() };
                                if ui.button(label).clicked() {
                                    action = Some(Action::AddFile(f.clone()));
                                    ui.close();
                                }
                            }
                        });
                    });
                });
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
                    // The passages sent with the question an answer replies to.
                    let mut asked: &[crate::assistant::Attachment] = &[];
                    for (mi, m) in self.assistant.messages.iter().enumerate() {
                        ui.add_space(6.0);
                        match m.role {
                            Role::User => {
                                asked = &m.attachments;
                                egui::Frame::new().fill(ui.visuals().faint_bg_color).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(&m.text);
                                    for a in &m.attachments {
                                        ui.weak(egui::RichText::new(format!("+ {}", a.label)).small());
                                    }
                                });
                            }
                            Role::Assistant => {
                                ui.weak(egui::RichText::new(format!("Chatbot · {}", m.model.as_deref().unwrap_or(""))).small());
                                for (pi, piece) in crate::assistant::pieces(&m.text).into_iter().enumerate() {
                                    match piece {
                                        Piece::Text(t) => {
                                            ui.label(t);
                                        }
                                        Piece::Code(code) => match cached_proposal(ui, asked, &code) {
                                            Some(p) => proposal_block(ui, (mi, pi), &p, code, &mut action),
                                            None => code_block(ui, code, &mut action),
                                        },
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
                        // The answer as it arrives, word by word.
                        let so_far = self.assistant.streamed();
                        if !so_far.is_empty() {
                            ui.weak(egui::RichText::new(format!("Chatbot · {model}")).small());
                            for piece in crate::assistant::pieces(&so_far) {
                                match piece {
                                    Piece::Text(t) => {
                                        ui.label(t);
                                    }
                                    Piece::Code(code) => code_text(ui, &code),
                                }
                            }
                        }
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.weak(if so_far.is_empty() { "Thinking…" } else { "Writing…" });
                            if ui.small_button("Stop").on_hover_text("Stop the answer here: what has arrived stays").clicked() {
                                action = Some(Action::Cancel);
                            }
                        });
                    }
                    if let Some(e) = &self.assistant.error {
                        ui.add_space(6.0);
                        error_box(ui, e, &mut action);
                    }
                });
            });
        });
        self.assistant.panel_drawn = shown.is_some();

        match action {
            None => {}
            Some(Action::Send) => {
                let Some(access) = access else { return };
                let question = std::mem::take(&mut self.assistant.input);
                let attachments = self.assistant.take_attachments(attach_text, attach_errors);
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
            Some(Action::Apply(original, code)) => {
                if self.editor.replace_passage(&original, &code) {
                    self.request_scan();
                } else if self.editor.replace_selection(&code) {
                    self.toasts.info("The passage changed since you asked, so the text went in place of the selection.");
                    self.request_scan();
                } else {
                    self.toasts.info("Open the file to change it.");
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
            Some(Action::AddSelection) => self.add_selection_to_assistant(),
            Some(Action::AddFile(rel)) => self.add_file_to_assistant(&rel),
            Some(Action::Unpin(i)) => {
                if i < self.assistant.pinned.len() {
                    self.assistant.pinned.remove(i);
                }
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

/// A code block still arriving: just the text.
fn code_text(ui: &mut egui::Ui, code: &str) {
    egui::Frame::new().fill(ui.visuals().extreme_bg_color).corner_radius(4.0).inner_margin(6.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(egui::Label::new(egui::RichText::new(code).monospace()).wrap());
    });
}

/// How `code` rewrites one of the passages `asked` about, worked out once.
fn cached_proposal(ui: &egui::Ui, asked: &[crate::assistant::Attachment], code: &str) -> Option<Arc<Proposal>> {
    let id = egui::Id::unique(("assistant-proposal", asked.iter().map(|a| a.text.as_str()).collect::<Vec<_>>(), code));
    if let Some(cached) = ui.data(|d| d.get_temp::<Option<Arc<Proposal>>>(id)) {
        return cached;
    }
    let p = crate::assistant::proposal(asked, code).map(Arc::new);
    ui.data_mut(|d| d.insert_temp(id, p.clone()));
    p
}

/// A code block that rewrites a passage the student sent: the changes
/// (removed words struck out, added ones highlighted) or the result, and
/// Apply, which puts it in place of that passage in the editor.
fn proposal_block(ui: &mut egui::Ui, at: (usize, usize), p: &Proposal, code: String, action: &mut Option<Action>) {
    let pal = crate::theme::current(ui);
    let show_id = ui.scope_id().with(("assistant-show-changes", at));
    let mut show_changes = ui.data(|d| d.get_temp::<bool>(show_id)).unwrap_or(true);
    egui::Frame::new().fill(ui.visuals().extreme_bg_color).corner_radius(4.0).inner_margin(6.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.weak(egui::RichText::new("Proposed change").small());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.selectable_value(&mut show_changes, false, egui::RichText::new("Result").small()).on_hover_text("The text as it will be");
                ui.selectable_value(&mut show_changes, true, egui::RichText::new("Changes").small()).on_hover_text("What changes in the passage you sent");
            });
        });
        if show_changes {
            let font = egui::TextStyle::Monospace.resolve(ui.style());
            let mut job = egui::text::LayoutJob::default();
            for (kind, text) in &p.diff {
                let format = match kind {
                    Change::Same => egui::TextFormat::simple(font.clone(), ui.visuals().text_color()),
                    Change::Removed => egui::TextFormat {
                        font_id: font.clone(),
                        color: pal.error,
                        background: pal.error.gamma_multiply(0.18),
                        strikethrough: egui::Stroke::new(1.0, pal.error),
                        ..Default::default()
                    },
                    Change::Added => egui::TextFormat { font_id: font.clone(), color: pal.success, background: pal.success.gamma_multiply(0.18), ..Default::default() },
                };
                job.append(text, 0.0, format);
            }
            job.wrap.max_width = ui.available_width();
            ui.add(egui::Label::new(job).wrap());
        } else {
            ui.add(egui::Label::new(egui::RichText::new(&code).monospace()).wrap());
        }
        ui.horizontal(|ui| {
            if ui.small_button("Apply change").on_hover_text("Put this in place of the passage you sent, in the open file").clicked() {
                *action = Some(Action::Apply(p.original.clone(), code.clone()));
            }
            if ui.small_button("Copy").clicked() {
                *action = Some(Action::Copy(code.clone()));
            }
        });
    });
    ui.data_mut(|d| d.insert_temp(show_id, show_changes));
}

/// An error, said plainly: what happened (first line), what to check (the
/// lines after it), and what the provider said exactly ("Details: …").
fn error_box(ui: &mut egui::Ui, error: &str, action: &mut Option<Action>) {
    let pal = crate::theme::current(ui);
    let (main, details) = match error.split_once("\n\nDetails: ") {
        Some((m, d)) => (m, Some(d)),
        None => (error, None),
    };
    let mut lines = main.lines();
    let headline = lines.next().unwrap_or("");
    egui::Frame::new()
        .fill(pal.error.gamma_multiply(0.10))
        .stroke(egui::Stroke::new(1.0, pal.error.gamma_multiply(0.5)))
        .corner_radius(6.0)
        .inner_margin(8.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(egui::RichText::new(headline).strong().color(pal.error)).wrap());
            for l in lines.filter(|l| !l.trim().is_empty()) {
                ui.add(egui::Label::new(l).wrap());
            }
            if let Some(d) = details {
                ui.add_space(2.0);
                ui.add(egui::Label::new(egui::RichText::new(format!("Details: {d}")).small().weak()).wrap());
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button("Try again").clicked() {
                    *action = Some(Action::Retry);
                }
                if error.contains("Settings > AI") && ui.button("Open Settings > AI").clicked() {
                    *action = Some(Action::OpenSettings);
                }
                if ui.small_button("Copy error").on_hover_text("To paste in a message when asking for help").clicked() {
                    *action = Some(Action::Copy(error.to_string()));
                }
            });
        });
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
