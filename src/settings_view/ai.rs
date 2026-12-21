//! Settings > AI: the provider, its key and model, and Groq's usage limits.

use super::*;

impl PrefsUi {
    /// The provider, its key and model, and what the key may still use.
    pub(super) fn ai_section(&mut self, ui: &mut egui::Ui, cfg: &mut AppConfig) {
        use crate::ai::{self, Provider};
        let p = theme::current(ui);
        section_title(ui, "AI", "Optional help from AI models, through OpenRouter or Groq. Nothing is sent until you press an AI button.");
        let mut key_focused = false;
        let provider = cfg.ai.provider;
        egui::Grid::new("ai-settings").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
            ui.label("Provider");
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    for choice in Provider::ALL {
                        ui.radio_value(&mut cfg.ai.provider, choice, choice.name());
                    }
                });
                let about = match provider {
                    Provider::OpenRouter => "One key for many models, some of them free (with a daily limit).",
                    Provider::Groq => "Fast open models: a free plan with low limits, and a cheap pay-as-you-go plan.",
                };
                ui.label(egui::RichText::new(about).small().color(p.muted));
            });
            ui.end_row();

            ui.label(format!("{} API key", provider.name()));
            ui.vertical(|ui| {
                let saved = match provider {
                    Provider::OpenRouter => &mut cfg.ai.api_key,
                    Provider::Groq => &mut cfg.ai.groq_key,
                };
                ui.horizontal(|ui| {
                    let r = ui.add(egui::TextEdit::singleline(saved).password(!self.ai.show_key).hint_text(provider.key_hint()).desired_width(340.0));
                    key_focused = r.has_focus();
                    let eye = if self.ai.show_key { "Hide" } else { "Show" };
                    if ui.small_button(eye).clicked() {
                        self.ai.show_key = !self.ai.show_key;
                    }
                });
                let from_env = saved.trim().is_empty();
                // A key that can't work, said before anything is sent.
                if let Some(problem) = cfg.ai.key_for(provider).and_then(|k| ai::key_problem(provider, &k)) {
                    ui.add(egui::Label::new(egui::RichText::new(format!("⚠ {problem}")).small().color(p.warning)).wrap());
                }
                ui.horizontal(|ui| {
                    let site = provider.keys_url().trim_start_matches("https://").split('/').next().unwrap_or("");
                    ui.hyperlink_to(format!("Create a free key at {site}"), provider.keys_url());
                });
                let from_env = from_env && cfg.ai.key_for(provider).is_some();
                let env = provider.key_env();
                let note = if from_env {
                    format!("Using {env} from the environment.")
                } else {
                    format!("Saved as plain text in the preferences file (Help shows where). Or leave it empty and set {env}.")
                };
                ui.label(egui::RichText::new(note).small().color(p.muted));
            });
            ui.end_row();

            ui.label("");
            ui.vertical(|ui| {
                let access = cfg.ai.access();
                ui.horizontal(|ui| {
                    let busy = self.ai.test_job.is_some();
                    let test = ui
                        .add_enabled(access.is_some() && !busy, egui::Button::new("Test key"))
                        .on_hover_text("Send a one-word question with this key and model, to see that they work")
                        .on_disabled_hover_text("Add a key first");
                    if test.clicked()
                        && let Some(a) = access
                    {
                        self.ai.test(ui.ctx(), a, cfg.ai.model().to_string());
                    }
                    if busy {
                        ui.spinner();
                    }
                });
                match &self.ai.test_result {
                    Some(Ok(m)) => {
                        ui.label(egui::RichText::new(m).color(p.success));
                    }
                    Some(Err(e)) => error_text(ui, e),
                    None => {}
                }
            });
            ui.end_row();

            ui.label("Model");
            ui.vertical(|ui| {
                let (model, list, list_label) = match provider {
                    Provider::OpenRouter => (&mut cfg.ai.model, &self.ai.free_models, "Free models"),
                    Provider::Groq => (&mut cfg.ai.groq_model, &self.ai.groq_models, "Models"),
                };
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(model).hint_text(provider.default_model()).desired_width(340.0));
                    if !list.is_empty() {
                        egui::ComboBox::from_id_salt(("ai-models", provider.name())).selected_text(list_label).width(130.0).show_ui(ui, |ui| {
                            for m in list {
                                ui.selectable_value(model, m.clone(), m);
                            }
                        });
                    }
                });
                let note = match provider {
                    Provider::OpenRouter => format!(
                        "{} picks any free model that is available. Models ending in :free cost nothing but share the daily limit below.",
                        ai::DEFAULT_MODEL
                    ),
                    Provider::Groq => format!("{} is a good model for writing. The list shows the models your key can use.", ai::GROQ_DEFAULT_MODEL),
                };
                ui.label(egui::RichText::new(note).small().color(p.muted));
            });
            ui.end_row();
        });

        ui.add_space(18.0);
        if provider == Provider::Groq {
            self.groq_limits(ui, cfg, key_focused);
            return;
        }
        let key = cfg.ai.key();
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Usage and limits").strong());
            let busy = self.ai.account_job.is_some();
            if busy {
                ui.spinner();
            } else if ui.add_enabled(key.is_some(), egui::Button::new("↻ Check").small()).on_disabled_hover_text("Add a key first").clicked()
                && let Some(k) = key.clone()
            {
                self.ai.refresh(ui.ctx(), k);
            }
        });
        // Fetch once per key, when the key isn't being typed.
        if let Some(k) = &key
            && !key_focused
            && self.ai.checked_key.as_ref() != Some(k)
        {
            self.ai.refresh(ui.ctx(), k.clone());
        }
        if key.is_none() {
            self.ai.account = None;
            self.ai.checked_key = None;
        }
        match &self.ai.account {
            None if key.is_none() => {
                ui.weak("Add a key to see how many requests it has left.");
            }
            None => {}
            Some(Err(e)) => error_text(ui, e),
            Some(Ok(info)) => {
                let money = |v: Option<f64>| format!("${:.2}", v.unwrap_or(0.0));
                egui::Grid::new("ai-usage").num_columns(2).spacing([16.0, 6.0]).striped(true).show(ui, |ui| {
                    ui.weak("Free models today");
                    match &info.free_model_daily_requests {
                        Some(f) => {
                            let limit = f.limit.map_or(info.free_daily_limit(), |l| l as u32);
                            let used = f.used.unwrap_or(0.0) as u32;
                            let left = f.remaining.map_or(limit.saturating_sub(used), |r| r as u32);
                            ui.vertical(|ui| {
                                ui.label(format!("{used} of {limit} requests used, {left} left"));
                                ui.add(egui::ProgressBar::new(if limit == 0 { 1.0 } else { used as f32 / limit as f32 }).desired_width(260.0).desired_height(6.0));
                            });
                        }
                        None => {
                            ui.label(format!("Up to {} requests a day", info.free_daily_limit()));
                        }
                    }
                    ui.end_row();
                    ui.weak("Free models per minute");
                    ui.label(format!("Up to {} requests", ai::FREE_PER_MINUTE));
                    ui.end_row();
                    ui.weak("Account");
                    ui.label(match info.is_free_tier {
                        Some(true) => "Free tier (no credits bought)",
                        Some(false) => "Credits bought",
                        None => "Unknown",
                    });
                    ui.end_row();
                    ui.weak("Spent with this key");
                    ui.label(format!("{} today, {} this month, {} in total", money(info.usage_daily), money(info.usage_monthly), money(info.usage)));
                    ui.end_row();
                    ui.weak("Spending limit of the key");
                    ui.label(match info.limit {
                        None => "None".to_string(),
                        Some(l) => {
                            let reset = info.limit_reset.as_deref().map(|r| format!(", resets {r}")).unwrap_or_default();
                            format!("{} ({} left{reset})", money(Some(l)), money(info.limit_remaining))
                        }
                    });
                    ui.end_row();
                });
            }
        }
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(format!(
                "OpenRouter's limits on free models: {} requests a minute, and {} a day ({} a day once you've bought at least 10 credits). Each AI overview uses one request and is saved with the paper.",
                ai::FREE_PER_MINUTE,
                ai::FREE_PER_DAY,
                ai::FREE_PER_DAY_WITH_CREDITS
            ))
            .small()
            .color(p.muted),
        );
    }
}

/// An AI error: what happened, what to check, and the provider's own words.
pub(super) fn error_text(ui: &mut egui::Ui, e: &str) {
    let p = theme::current(ui);
    let (main, details) = e.split_once("\n\nDetails: ").map_or((e, None), |(m, d)| (m, Some(d)));
    let mut lines = main.lines();
    ui.add(egui::Label::new(egui::RichText::new(lines.next().unwrap_or("")).color(p.error)).wrap());
    for l in lines.filter(|l| !l.trim().is_empty()) {
        ui.add(egui::Label::new(egui::RichText::new(l).small()).wrap());
    }
    if let Some(d) = details {
        ui.add(egui::Label::new(egui::RichText::new(format!("Details: {d}")).small().color(p.muted)).wrap());
    }
}

impl PrefsUi {
    /// Groq doesn't report a key's usage to apps: fetch the models the key
    /// can use, and point to Groq's own page for the limits.
    pub(super) fn groq_limits(&mut self, ui: &mut egui::Ui, cfg: &AppConfig, key_focused: bool) {
        use crate::ai;
        let p = theme::current(ui);
        let key = cfg.ai.key();
        // Fetch once per key, when the key isn't being typed.
        if let Some(k) = &key
            && !key_focused
            && self.ai.groq_checked_key.as_ref() != Some(k)
        {
            self.ai.refresh_groq(ui.ctx(), k.clone());
        }
        if key.is_none() {
            self.ai.groq_models.clear();
            self.ai.groq_checked_key = None;
        }
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Usage and limits").strong());
            if self.ai.groq_models_job.is_some() {
                ui.spinner();
            }
        });
        if let Some(e) = &self.ai.groq_error
            && key.is_some()
        {
            error_text(ui, e);
            ui.add_space(4.0);
        } else if !self.ai.groq_models.is_empty() {
            ui.label(egui::RichText::new(format!("The key works: it can use {} models.", self.ai.groq_models.len())).color(p.success));
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Groq doesn't tell apps what a key has used. See your limits and usage at");
            ui.hyperlink_to("console.groq.com", ai::GROQ_LIMITS_URL);
        });
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(format!(
                "Each model has its own limits on requests and tokens a minute and a day, lower on the free plan. An AI overview sends at most {} characters of a paper to Groq, to stay within them.",
                ai::GROQ_MAX_PAPER_CHARS
            ))
            .small()
            .color(p.muted),
        );
    }
}
