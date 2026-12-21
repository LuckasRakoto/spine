//! Parts of an answer: code, a proposed change to keep or drop, an error to
//! fix, and the meter of how much the question sends.

use super::*;

/// How big the next request is, against what the provider takes: a bar,
/// and words when it is getting too big.
pub(super) fn size_meter(ui: &mut egui::Ui, provider: crate::ai::Provider, tokens: usize) {
    let pal = crate::theme::current(ui);
    let b = provider.budget();
    let (color, note) = if tokens > b.max {
        (pal.error, Some(format!("Too big: likely to be refused. {} Remove a passage, select a shorter one, or start a New chat (the conversation so far is sent too).", provider.budget_reason())))
    } else if tokens > b.warn {
        (pal.warning, Some("Getting big: some models may refuse it or answer slowly.".to_string()))
    } else {
        (pal.muted, None)
    };
    let fraction = (tokens as f32 / b.max as f32).min(1.0);
    ui.horizontal(|ui| {
        ui.add(egui::ProgressBar::new(fraction).fill(color).desired_width(90.0).desired_height(5.0));
        ui.label(egui::RichText::new(format!("~{} of {} tokens", crate::assistant::short_count(tokens), crate::assistant::short_count(b.max))).small().color(color))
            .on_hover_text(format!("About how much this question sends, with the conversation and attached text. {}", provider.budget_reason()));
    });
    if let Some(n) = note {
        ui.add(egui::Label::new(egui::RichText::new(n).small().color(color)).wrap());
    }
}

/// A code block still arriving: just the text.
pub(super) fn code_text(ui: &mut egui::Ui, code: &str) {
    egui::Frame::new().fill(ui.visuals().extreme_bg_color).corner_radius(4.0).inner_margin(6.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(egui::Label::new(egui::RichText::new(code).monospace()).wrap());
    });
}

/// How `code` rewrites one of the passages `asked` about, worked out once.
pub(super) fn cached_proposal(ui: &egui::Ui, asked: &[crate::assistant::Attachment], code: &str) -> Option<Arc<Proposal>> {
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
pub(super) fn proposal_block(ui: &mut egui::Ui, at: (usize, usize), p: &Proposal, code: String, action: &mut Option<Action>) {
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
        // Several changes: each can be left out.
        let hunks = p.hunks();
        let keep_id = ui.scope_id().with(("assistant-keep", at));
        let mut keep: Vec<bool> = ui.data(|d| d.get_temp(keep_id)).unwrap_or_else(|| vec![true; hunks.len()]);
        keep.resize(hunks.len(), true);
        if hunks.len() > 1 {
            ui.add_space(2.0);
            for (h, r) in hunks.iter().enumerate() {
                let side = |k: Change| p.diff[r.clone()].iter().filter(|(c, _)| *c == k).map(|(_, t)| t.as_str()).collect::<String>();
                let clip = |s: String| {
                    let s = s.trim().replace('\n', " ");
                    if s.chars().count() > 40 { format!("{}…", s.chars().take(40).collect::<String>()) } else { s }
                };
                let (old, new) = (clip(side(Change::Removed)), clip(side(Change::Added)));
                let what = match (old.is_empty(), new.is_empty()) {
                    (true, _) => format!("add “{new}”"),
                    (_, true) => format!("remove “{old}”"),
                    _ => format!("“{old}” to “{new}”"),
                };
                ui.checkbox(&mut keep[h], egui::RichText::new(what).small());
            }
        }
        let kept = keep.iter().filter(|k| **k).count();
        ui.horizontal(|ui| {
            let label = if hunks.len() > 1 && kept < hunks.len() { format!("Apply {kept} of {} changes", hunks.len()) } else { "Apply change".to_string() };
            if ui.add_enabled(kept > 0, egui::Button::new(label).small()).on_hover_text("Put this in place of the passage you sent, in the open file. The editor then shows what changed, to keep or undo.").clicked() {
                *action = Some(Action::Apply(p.original.clone(), p.apply(&keep)));
            }
            if ui.small_button("Copy").clicked() {
                *action = Some(Action::Copy(code.clone()));
            }
        });
        ui.data_mut(|d| d.insert_temp(keep_id, keep));
    });
    ui.data_mut(|d| d.insert_temp(show_id, show_changes));
}

/// An error, said plainly: what happened (first line), what to check (the
/// lines after it), and what the provider said exactly ("Details: …").
pub(super) fn error_box(ui: &mut egui::Ui, error: &str, action: &mut Option<Action>) {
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
pub(super) fn code_block(ui: &mut egui::Ui, code: String, action: &mut Option<Action>) {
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
