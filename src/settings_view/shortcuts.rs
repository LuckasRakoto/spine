//! Settings > Shortcuts: every command's keys, grouped, with recording a new
//! shortcut and the clashes it would make.

use super::*;

/// The vim key that takes over a command in the editor while Vim mode is on.
pub(super) fn vim_replacement(c: crate::keymap::Command) -> Option<&'static str> {
    use crate::keymap::Command::*;
    Some(match c {
        Save => ":w",
        Undo => "u",
        Redo => "Ctrl+R",
        Find => "/",
        FindNext => "n",
        FindPrevious => "N",
        CloseTab => ":q",
        _ => return None,
    })
}

pub(super) const GROUPS: [&str; 6] = ["Editing", "Navigation", "Project", "Source control", "Whiteboard", "Formatting"];

impl PrefsUi {
    /// The rebinding table.
    pub(super) fn shortcuts_section(&mut self, ui: &mut egui::Ui, cfg: &mut AppConfig, toasts: &mut crate::app::Toasts) {
        use crate::keymap::{Binding, Command, PLACE, edit};
        let p = theme::current(ui);
        let ctx = ui.ctx().clone();
        let mac = ctx.os().is_mac();
        let tools = cfg.numbered_commands();
        section_title(
            ui,
            "Keyboard shortcuts",
            "Click + next to a command, then press the keys. Esc cancels.",
        );

        // A key press while capturing becomes the new binding.
        if let Some(c) = self.shortcuts.capture {
            let pressed = ui.input_mut(|i| {
                let found = i.events.iter().find_map(|e| match e {
                    egui::Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
                    _ => None,
                });
                if found.is_some() {
                    // nothing else may react to these keys
                    i.events.retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_)));
                }
                found
            });
            if let Some((key, m)) = pressed {
                let plain = !m.any();
                if key == egui::Key::Escape && plain {
                    self.shortcuts.capture = None;
                    self.shortcuts.capture_hint = None;
                } else {
                    let b = Binding::from_press(key, m, mac);
                    if !b.usable() {
                        self.shortcuts.capture_hint = Some(format!(
                            "{} is for typing. Add {} or Alt, or use a function key.",
                            b.text(&ctx),
                            if mac { "⌘, Ctrl" } else { "Ctrl" }
                        ));
                    } else {
                        let stolen = edit::add(&mut cfg.keybindings, &tools, c, b);
                        if !stolen.is_empty() {
                            let names: Vec<&str> = stolen.iter().map(|o| o.label()).collect();
                            toasts.info(format!("{} now runs {}; removed it from {}.", b.text(&ctx), c.label(), names.join(", ")));
                        }
                        self.shortcuts.capture = None;
                        self.shortcuts.capture_hint = None;
                    }
                }
            }
        }

        let km = cfg.keymap();
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.shortcuts.filter).hint_text("Search commands or keys").desired_width(260.0))
                .accessible_name("Search shortcuts");
            let any_changed = !cfg.keybindings.is_empty();
            if ui.add_enabled(any_changed, egui::Button::new("Reset all")).on_hover_text("Go back to the default shortcuts").clicked() {
                cfg.keybindings.clear();
                self.shortcuts.capture = None;
            }
        });
        // Vim's keys are not part of this table: say so plainly.
        ui.add_space(8.0);
        egui::Frame::new().fill(p.accent_soft).corner_radius(6.0).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new("Vim keys are not changed here").strong());
            let text = if cfg.vim_mode {
                "This page sets the app's shortcuts only. Vim mode's keys (h j k l, w b e, d c y, :w, u, Ctrl+R, / n N and the rest) are fixed and can't be rebound. \
                 Vim mode is on, so in the editor the commands marked \"vim\" below use vim's key instead of the shortcut shown."
            } else {
                "This page sets the app's shortcuts only. Vim mode's keys (h j k l, w b e, d c y, :w, u, Ctrl+R, / n N and the rest) are fixed and can't be rebound. \
                 Vim mode is off; turn it on in Settings > Editor."
            };
            ui.label(egui::RichText::new(text).small());
        });
        ui.add_space(10.0);

        let filter = self.shortcuts.filter.to_lowercase();
        let mut action: Option<(Command, Option<Binding>, bool)> = None; // (command, binding to remove, reset)
        for group in GROUPS {
            let rows: Vec<Command> = Command::ALL
                .iter()
                .copied()
                .filter(|c| c.group() == group)
                .filter(|&c| {
                    filter.is_empty()
                        || c.label().to_lowercase().contains(&filter)
                        || km.get(c).iter().any(|b| b.text(&ctx).to_lowercase().contains(&filter) || b.to_config().to_lowercase().contains(&filter))
                })
                .collect();
            if rows.is_empty() {
                continue;
            }
            ui.label(egui::RichText::new(group).strong());
            if group == "Navigation" {
                let cmd = if mac { "⌘" } else { "Ctrl+" };
                let text = format!("{cmd}1, {cmd}2… open the sidebar's icons from the top. Drag the icons to change their order.");
                ui.label(egui::RichText::new(text).small().color(p.muted));
            }
            ui.add_space(2.0);
            egui::Grid::new(("shortcut-grid", group)).num_columns(3).spacing([16.0, 6.0]).min_col_width(60.0).show(ui, |ui| {
                for c in rows {
                    ui.allocate_ui_with_layout(egui::vec2(250.0, 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_min_width(250.0);
                        ui.add(egui::Label::new(c.label()).truncate());
                        if cfg.vim_mode
                            && let Some(k) = vim_replacement(c)
                        {
                            ui.label(egui::RichText::new(format!("vim: {k}")).small().monospace().color(p.accent))
                                .on_hover_text(format!("In the editor with Vim mode on, use {k}. The shortcut still works elsewhere, where it applies."));
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for &b in km.get(c) {
                            let conflict = !km.conflicts(c, b).is_empty();
                            let text = egui::RichText::new(b.text(&ctx)).monospace().color(if conflict { p.error } else { p.text });
                            egui::Frame::new().fill(p.accent_soft).corner_radius(4.0).inner_margin(egui::Margin::symmetric(6, 2)).show(ui, |ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                let r = ui.label(text);
                                if conflict {
                                    let others: Vec<&str> = km.conflicts(c, b).iter().map(|o| o.label()).collect();
                                    r.on_hover_text(format!("Also used by {}", others.join(", ")));
                                }
                                let x = ui.add(egui::Button::new(egui::RichText::new("×").small()).frame(false)).on_hover_text("Remove this shortcut");
                                let x = x.accessible_name(format!("Remove {} from {}", b.text(&ctx), c.label()));
                                if x.clicked() {
                                    action = Some((c, Some(b), false));
                                }
                            });
                        }
                        if self.shortcuts.capture == Some(c) {
                            egui::Frame::new().stroke(egui::Stroke::new(1.0, p.accent)).corner_radius(4.0).inner_margin(egui::Margin::symmetric(6, 2)).show(ui, |ui| {
                                ui.label(egui::RichText::new("Press keys…").color(p.accent));
                            });
                            if ui.small_button("Cancel").clicked() {
                                self.shortcuts.capture = None;
                                self.shortcuts.capture_hint = None;
                            }
                        } else {
                            if km.get(c).is_empty() {
                                ui.label(egui::RichText::new("none").color(p.muted));
                            }
                            let add = ui.small_button("+").on_hover_text("Add a shortcut");
                            let add = add.accessible_name(format!("Add shortcut for {}", c.label()));
                            if add.clicked() {
                                self.shortcuts.capture = Some(c);
                                self.shortcuts.capture_hint = None;
                            }
                        }
                    });
                    if km.is_default(c) {
                        ui.label("");
                    } else {
                        let defaults: Vec<String> = c.defaults().iter().filter_map(|d| Binding::parse(d)).map(|b| b.text(&ctx)).collect();
                        let back_to = if c.defaults() == [PLACE] { "its number in the sidebar".to_string() } else { defaults.join(", ") };
                        let r = ui.small_button("Reset").on_hover_text(format!("Back to {back_to}"));
                        if r.accessible_name(format!("Reset {}", c.label())).clicked() {
                            action = Some((c, None, true));
                        }
                    }
                    ui.end_row();
                    if self.shortcuts.capture == Some(c)
                        && let Some(h) = &self.shortcuts.capture_hint
                    {
                        ui.label("");
                        ui.label(egui::RichText::new(h).small().color(p.error));
                        ui.end_row();
                    }
                }
            });
            ui.add_space(10.0);
        }
        match action {
            Some((c, Some(b), _)) => edit::remove(&mut cfg.keybindings, &tools, c, b),
            Some((c, None, true)) => edit::reset(&mut cfg.keybindings, c),
            _ => {}
        }

        ui.label(egui::RichText::new("Fixed").strong());
        ui.add_space(2.0);
        egui::Grid::new("fixed-shortcuts").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
            let cmd = if mac { "⌘" } else { "Ctrl" };
            for (k, v) in [
                (format!("{cmd}-click in the PDF"), "Jump to the source line"),
                (format!("{cmd} + scroll, or pinch"), "Zoom the PDF"),
                ("Up, Down, Tab, Enter, Esc".to_string(), "Choose, insert or dismiss a completion"),
                ("Delete, Esc".to_string(), "Delete or deselect on the whiteboard"),
            ] {
                ui.allocate_ui_with_layout(egui::vec2(250.0, 18.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_min_width(250.0);
                    ui.label(egui::RichText::new(k).monospace());
                });
                ui.label(v);
                ui.end_row();
            }
        });
    }
}
