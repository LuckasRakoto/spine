//! The chatbot panel: past chats, the conversation, what is attached to the
//! next question and the box to ask it.

use super::*;

impl WsState {
    pub fn assistant_panel(&mut self, ui: &mut egui::Ui) {
        let share = crate::theme::Share::right("assistant", 0.23);
        // Closed, and done sliding out: nothing to work out.
        if !self.show_assistant && !self.assistant.panel_drawn {
            return share.skip(ui);
        }
        let mut action: Option<Action> = None;
        let attach_text = self.editor.active_doc().and_then(|d| crate::assistant::text_attachment(&d.rel, &d.text, d.selection.clone()));
        let attach_errors = self.last_outcome.as_ref().and_then(|o| crate::assistant::errors_attachment(&o.diagnostics));
        let access = self.ai.access();
        let provider = self.ai.provider.name();
        let model = self.ai.model().to_string();

        // What the next question would send: the pinned passages, else the
        // automatic ones that are ticked.
        self.assistant.library_context = crate::assistant::library_context(&self.library.papers);
        let size = {
            let mut next: Vec<crate::assistant::Attachment> = self.assistant.pinned.clone();
            if next.is_empty()
                && self.assistant.attach_text
                && let Some(a) = &attach_text
            {
                next.push(a.clone());
            }
            if self.assistant.attach_errors
                && let Some(a) = &attach_errors
            {
                next.push(a.clone());
            }
            crate::assistant::request_tokens(&self.assistant.messages, &self.assistant.library_context, &self.assistant.input, &next)
        };
        let free_left = self.free_requests_left(ui.ctx());
        let shown = share.slide(share.panel().min_size(260.0), ui, self.show_assistant, |ui| {
            ui.horizontal(|ui| {
                ui.strong("Chatbot");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("×").on_hover_text(crate::keymap::fill(ui.ctx(), "Close ({key:toggle-assistant})")).clicked() {
                        action = Some(Action::Close);
                    }
                    let any = !self.assistant.messages.is_empty() || self.assistant.error.is_some();
                    if ui.add_enabled(any, egui::Button::new("New chat").small()).on_hover_text("Start over. This conversation is kept in History.").clicked() {
                        action = Some(Action::Clear);
                    }
                    let past = &self.assistant.past;
                    let history = ui.add_enabled(!past.is_empty(), egui::Button::new("History").small()).on_hover_text("Earlier conversations of this project").on_disabled_hover_text("Earlier conversations of this project show here after New chat");
                    egui::Popup::menu(&history).show(|ui| {
                        egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                            for (i, c) in past.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    if ui.small_button("×").on_hover_text("Delete this conversation").clicked() {
                                        action = Some(Action::DeletePast(i));
                                    }
                                    let when = crate::library::format_date(c.updated);
                                    if ui.button(format!("{} · {when}", c.title)).clicked() {
                                        action = Some(Action::OpenPast(i));
                                        ui.close();
                                    }
                                });
                            }
                        });
                    });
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
                                let tokens = crate::assistant::attachment_tokens(a);
                                ui.weak(egui::RichText::new(format!("~{} tokens", crate::assistant::short_count(tokens))).small());
                                if ui.small_button("×").on_hover_text("Don't send this").clicked() {
                                    action = Some(Action::Unpin(i));
                                }
                            });
                        });
                    });
                }
                let can_add = self.editor.active_doc().is_some_and(|d| crate::assistant::selection_attachment(&d.rel, &d.text, d.selection.clone()).is_some());
                // One click on the selection: ask, without typing.
                if can_add && !self.assistant.busy() {
                    ui.horizontal_wrapped(|ui| {
                        ui.weak(egui::RichText::new("Selection:").small());
                        for (a, short) in [(QuickAction::Grammar, "Fix grammar"), (QuickAction::Concise, "Concise"), (QuickAction::Formal, "Formal")] {
                            if ui.small_button(short).on_hover_text(a.label()).clicked() {
                                action = Some(Action::Quick(a));
                            }
                        }
                        let tr = ui.small_button("Translate");
                        egui::Popup::menu(&tr).show(|ui| {
                            for lang in QuickAction::LANGUAGES {
                                if ui.button(lang).clicked() {
                                    action = Some(Action::Quick(QuickAction::Translate(lang)));
                                    ui.close();
                                }
                            }
                        });
                    });
                }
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
                    let papers = &self.library.papers;
                    let add_paper = ui
                        .add_enabled(!papers.is_empty(), egui::Button::new("+ Add paper").small())
                        .on_hover_text("Ask about a paper of the library: its details, your notes and its AI overview go with the question")
                        .on_disabled_hover_text("Add papers to the library first");
                    egui::Popup::menu(&add_paper).show(|ui| {
                        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                            for p in papers {
                                let title = crate::bibtex::latex_to_plain(&p.entry.display_title());
                                let short: String = title.chars().take(60).collect();
                                if ui.button(format!("{} · {short}", p.entry.key)).clicked() {
                                    action = Some(Action::AddPaper(p.id));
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
                size_meter(ui, self.ai.provider, size);
                let mut sent_to = format!("Sent to {provider} ({model}) only when you press Send.");
                if let Some(left) = &free_left {
                    sent_to.push(' ');
                    sent_to.push_str(left);
                }
                ui.weak(sent_to);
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
            Some(Action::Clear) => self.assistant.new_chat(),
            Some(Action::OpenPast(i)) => self.assistant.open_past(i),
            Some(Action::DeletePast(i)) => self.assistant.delete_past(i),
            Some(Action::Quick(a)) => self.quick_action(ui.ctx(), a),
            Some(Action::AddPaper(id)) => self.add_paper_to_assistant(id),
            Some(Action::Close) => self.set_assistant_shown(false),
            Some(Action::OpenSettings) => {
                self.view = View::Settings;
                self.prefs.tab = crate::settings_view::SettingsTab::Ai;
            }
        }
    }
}
