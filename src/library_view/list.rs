//! The list of papers: search, filters, sorting, and rows that swipe to
//! reveal their actions.

use super::*;

impl WsState {
    pub(super) fn paper_list(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let add = crate::icons::accent_button(ui, crate::icons::Icon::Plus, "Add paper").on_hover_text(crate::keymap::label(ui.ctx(), crate::keymap::Command::AddPaper));
            self.anchor(crate::tour::Anchor::AddPaper, add.rect);
            if add.clicked() {
                self.form = Some(BibForm::new_paper());
            }
            if ui
                .button("Add PDFs…")
                .on_hover_text("Add PDFs to read, without making them references: they stay out of the .bib until you add them there or cite them. You can also drop PDFs onto the window.")
                .clicked()
                && let Some(files) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).pick_files()
            {
                self.add_pdfs(&files);
            }
            if ui.button("Import .bib…").clicked()
                && let Some(p) = rfd::FileDialog::new().add_filter("BibTeX", &["bib"]).pick_file() {
                    self.import_bib_file(&p);
                }
        });
        let hint = if self.lib_ui.inside.on { "🔍 Search inside the papers and your annotations…" } else { "🔍 Search title, author, notes, tags…" };
        ui.add(egui::TextEdit::singleline(&mut self.lib_ui.query).hint_text(hint).desired_width(f32::INFINITY));
        self.search_mode(ui);
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("status-filter")
                .selected_text(self.lib_ui.status.map(|s| s.label()).unwrap_or("Any status"))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.lib_ui.status, None, "Any status");
                    for s in ReadStatus::ALL {
                        ui.selectable_value(&mut self.lib_ui.status, Some(s), s.label());
                    }
                });
            let tags = self.library.all_tags();
            egui::ComboBox::from_id_salt("tag-filter")
                .selected_text(self.lib_ui.tag.clone().map(|t| format!("#{t}")).unwrap_or_else(|| "Any tag".into()))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.lib_ui.tag, None, "Any tag");
                    for t in tags {
                        ui.selectable_value(&mut self.lib_ui.tag, Some(t.clone()), format!("#{t}"));
                    }
                });
            egui::ComboBox::from_id_salt("cite-filter").selected_text(self.lib_ui.cite_filter.label()).show_ui(ui, |ui| {
                for f in CiteFilter::ALL {
                    ui.selectable_value(&mut self.lib_ui.cite_filter, f, f.label());
                }
            });
            egui::ComboBox::from_id_salt("sort")
                .selected_text(format!("↕ {}", self.lib_ui.sort.label()))
                .show_ui(ui, |ui| {
                    for s in SortBy::ALL {
                        ui.selectable_value(&mut self.lib_ui.sort, s, s.label());
                    }
                });
        });

        let missing = self.missing_keys();
        if !missing.is_empty() {
            let mut add = None;
            let mut add_all = false;
            egui::CollapsingHeader::new(RichText::new(format!("⚠ {} cited key(s) not in the library", missing.len())).color(ui.visuals().warn_fg_color))
                .default_open(false)
                .show(ui, |ui| {
                    if ui
                        .button(format!("➕ Add all ({})", missing.len()))
                        .on_hover_text("Add every key, with its entry from the project's .bib files when one has it. Keys found nowhere get an empty entry to fill in.")
                        .clicked()
                    {
                        add_all = true;
                    }
                    for k in &missing {
                        ui.horizontal(|ui| {
                            ui.monospace(k);
                            if let Some(u) = self.scan.citations.get(k).and_then(|v| v.first()) {
                                ui.weak(format!("{}:{}", self.ws.rel(&u.file), u.line));
                            }
                            if ui.small_button("➕ add").clicked() {
                                add = Some(k.clone());
                            }
                        });
                    }
                });
            if let Some(k) = add {
                self.form = Some(BibForm::with_key(&k));
            }
            if add_all {
                self.add_missing_keys(&missing);
            }
        }
        ui.separator();

        let ids = filter_papers(&self.library, &self.lib_ui, &|k| self.cite_count(k));
        if self.inside_results(ui, &ids) {
            // No paper rows to swipe.
            self.lib_ui.swipe.rows.clear();
            self.lib_ui.swipe.open = None;
            return;
        }
        ui.weak(format!("{} of {} papers", ids.len(), self.library.papers.len()));
        // Size rows from the actual text so the three lines always fit inside
        // their box, whatever the theme's fonts and spacing are.
        let (pad, line_gap, row_gap) = (egui::vec2(6.0, 4.0), 2.0, 4.0);
        let body_h = ui.text_style_height(&egui::TextStyle::Body);
        let small_h = ui.text_style_height(&egui::TextStyle::Small);
        let row_h = (pad.y * 2.0 + body_h + small_h * 2.0 + line_gap * 2.0 + row_gap).ceil();
        let mut select = None;
        // Until the first scan, nothing is known to be cited.
        let scanned = !self.scan.files.is_empty();

        // Swipe left on a paper (two fingers on a trackpad) for its Delete button.
        let line_points = ui.ctx().options(|o| o.input_options.line_scroll_speed);
        let (wheel, pointer, now, pressed_at) = ui.input(|i| {
            let wheel: Vec<Wheel> = i
                .events
                .iter()
                .filter_map(|e| match *e {
                    egui::Event::MouseWheel { unit, delta, phase, source, .. } => Some(Wheel::new(delta, unit, phase, source, line_points)),
                    _ => None,
                })
                .collect();
            (wheel, i.pointer.latest_pos(), i.time, i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten())
        });
        let swipe = &mut self.lib_ui.swipe;
        swipe.input(&wheel, pointer, now);
        if swipe.holds_scroll() {
            ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
        }
        if swipe.waiting() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(160));
        }
        // Esc or a click anywhere else hides the Delete button.
        if let Some(open) = swipe.open {
            let open_rect = swipe.rows.iter().find(|(id, _)| *id == open).map(|(_, r)| *r);
            let elsewhere = pressed_at.is_some_and(|p| !open_rect.is_some_and(|r| r.contains(p)));
            if elsewhere || ui.input(|i| i.key_pressed(egui::Key::Escape)) || !ids.contains(&open) {
                swipe.open = None;
            }
        }
        let open = swipe.open;
        let dragging: Option<(u64, f32)> = ids.iter().find_map(|id| swipe.dragging(*id).map(|d| (*id, d)));
        let mut rows = Vec::new();
        let mut delete = None;
        let mut close = false;
        let anim_time = ui.style().animation_time;

        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, row_h, ids.len(), |ui, range| {
            for id in &ids[range] {
                let Some(p) = self.library.get(*id) else { continue };
                let selected = self.lib_ui.selected == Some(*id);
                let cites = self.cite_count(&p.entry.key);
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), row_h - row_gap), egui::Sense::click());
                let clip = rect.intersect(ui.clip_rect());
                rows.push((*id, clip));
                // Follows the fingers while swiping, then settles.
                let anim = egui::Id::unique(("paper-swipe", *id));
                let offset = match dragging {
                    Some((d_id, d)) if d_id == *id => ui.ctx().animate_value_with_time(anim, d, 0.0),
                    _ => ui.ctx().animate_value_with_time(anim, if open == Some(*id) { -SWIPE_REVEAL } else { 0.0 }, anim_time),
                };
                if offset < -0.5 {
                    let button = egui::Rect::from_min_max(egui::pos2(rect.right() + offset, rect.top()), rect.max);
                    let r = ui.interact(button, egui::Id::unique(("paper-swipe-delete", *id)), egui::Sense::click());
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Delete paper"));
                    let painter = ui.painter().with_clip_rect(clip);
                    // A deep red in both themes, for white text (Mail's).
                    let red = Color32::from_rgb(214, 48, 49);
                    painter.rect_filled(button, 4.0, if r.hovered() { Color32::from_rgb(190, 36, 38) } else { red });
                    if button.width() > 40.0 {
                        painter.text(button.center(), egui::Align2::CENTER_CENTER, "Delete", egui::TextStyle::Button.resolve(ui.style()), Color32::WHITE);
                    }
                    if r.clicked() {
                        delete = Some(*id);
                    }
                }
                let rect = rect.translate(egui::vec2(offset, 0.0));
                let painter = ui.painter().with_clip_rect(clip);
                if selected {
                    painter.rect_filled(rect, 4.0, ui.visuals().selection.bg_fill);
                } else if resp.hovered() {
                    painter.rect_filled(rect, 4.0, ui.visuals().widgets.hovered.weak_bg_fill);
                }
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(pad)));
                // Lines are plain labels: drop the theme's tall widget height so
                // each line is only as tall as its text, and never paint outside the box.
                child.spacing_mut().interact_size.y = 0.0;
                child.spacing_mut().item_spacing.y = line_gap;
                child.set_clip_rect(clip);
                child.horizontal(|ui| {
                    ui.colored_label(status_color(p.status), "⚫").on_hover_text(p.status.label());
                    let title: String = p.entry.display_title().chars().take(70).collect();
                    ui.add(egui::Label::new(RichText::new(title).strong()).truncate());
                });
                child.horizontal(|ui| {
                    let mut meta = format!("{} {}", p.entry.display_authors(), p.entry.get("year"));
                    let venue = p.entry.display_venue();
                    if !venue.is_empty() {
                        meta.push_str(&format!(" · {venue}"));
                    }
                    ui.add(egui::Label::new(RichText::new(meta).weak().small()).truncate());
                });
                child.horizontal(|ui| {
                    ui.label(RichText::new(&p.entry.key).monospace().small());
                    if p.pdf.is_some() {
                        ui.small("📄");
                    }
                    if !p.annotations.is_empty() {
                        ui.small(format!("🖊{}", p.annotations.len()));
                    }
                    if !p.notes.trim().is_empty() {
                        ui.small("📝");
                    }
                    if p.floating {
                        ui.small(RichText::new("not in .bib").italics().weak()).on_hover_text("Only in the library, for reading. Add it to the .bib, or cite it, to use it as a reference.");
                    } else if cites > 0 {
                        ui.small(RichText::new(format!("cited ×{cites}")).color(Color32::from_rgb(90, 170, 240)));
                    } else if scanned {
                        ui.small(RichText::new("unused").color(ui.visuals().warn_fg_color))
                            .on_hover_text("In the library but not cited anywhere in the project yet");
                    }
                });
                // A click on a paper showing its Delete button only hides it.
                if resp.clicked() {
                    if open == Some(*id) {
                        close = true;
                    } else {
                        select = Some(*id);
                    }
                }
                resp.context_menu(|ui| {
                    if ui.button("Delete…").clicked() {
                        delete = Some(*id);
                        ui.close();
                    }
                });
            }
        });
        let swipe = &mut self.lib_ui.swipe;
        swipe.rows = rows;
        if close {
            swipe.open = None;
        }
        if let Some(id) = delete {
            swipe.open = None;
            self.lib_ui.confirm_delete = Some(id);
        }
        if let Some(id) = select {
            self.lib_ui.selected = Some(id);
        }
    }
}
