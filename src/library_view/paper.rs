//! One paper: its header, the overview (details, notes, annotations, AI
//! summary) and the PDF reader.

use super::*;

impl WsState {
    pub(super) fn paper_header(&mut self, ui: &mut egui::Ui, id: u64) {
        let Some(p) = self.library.get(id) else { return };
        let key = p.entry.key.clone();
        let has_pdf = p.pdf.is_some();
        let floating = p.floating;
        // Until the first scan, nothing is known to be cited.
        let cites = self.cite_count(&key);
        let uncited = !self.scan.files.is_empty() && cites == 0;
        let mut act = inline::heading(ui, &mut self.lib_ui.inline, p);
        let mut edit = false;
        let mut copy = false;
        let mut insert = false;
        let mut to_bib = false;
        let mut out_of_bib = false;
        if floating {
            ui.horizontal(|ui| {
                ui.weak("Only in the library, for reading: not in the .bib.");
                if crate::icons::accent_button(ui, crate::icons::Icon::Plus, "Add to .bib")
                    .on_hover_text("Fill in its details and make it a reference you can cite. Citing it in the project adds it too.")
                    .clicked()
                {
                    to_bib = true;
                }
            });
        }
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.lib_ui.tab, PaperTab::Overview, "ℹ Overview");
            if ui.add_enabled(has_pdf, egui::Button::selectable(self.lib_ui.tab == PaperTab::Reader, "📖 Read PDF")).on_disabled_hover_text("Attach a PDF first").clicked() {
                self.lib_ui.tab = PaperTab::Reader;
            }
            ui.separator();
            act = inline::detail(ui, &mut self.lib_ui.inline, p, inline::KEY, egui::TextStyle::Monospace).or(act.take());
            if cites > 0 && self.lib_ui.inline.as_ref().is_some_and(|e| e.is(id, inline::KEY)) {
                ui.weak(format!("Cited {cites}×: a new key changes those \\cite too."));
            }
            if ui.small_button("🗐 \\cite").on_hover_text("Copy \\cite{key}").clicked() {
                copy = true;
            }
            if ui.small_button("✏ Insert").on_hover_text("Insert \\cite{key} at the editor cursor").clicked() {
                insert = true;
            }
            if ui.small_button("✏ Edit BibTeX").on_hover_text("All the fields in one form. To change just one, click it.").clicked() {
                edit = true;
            }
            if !floating
                && ui
                    .add_enabled(uncited, egui::Button::new("Out of .bib").small())
                    .on_hover_text("Keep it in the library, for reading, but leave it out of the .bib")
                    .on_disabled_hover_text("It's cited in the project, so it stays in the .bib")
                    .clicked()
            {
                out_of_bib = true;
            }
            if ui.small_button("🗑").on_hover_text("Delete paper").clicked() {
                self.lib_ui.confirm_delete = Some(id);
            }
        });
        self.inline_act(id, act);
        // What was being typed goes in first; if it can't, its input says why.
        if (edit || to_bib || copy || insert) && !self.finish_inline_edit() {
            return;
        }
        let key = self.library.get(id).map_or(key, |p| p.entry.key.clone());
        if copy {
            ui.ctx().copy_text(format!("\\cite{{{key}}}"));
            self.toasts.info("Copied to clipboard");
        }
        if edit
            && let Some(p) = self.library.get(id) {
                self.form = Some(BibForm::edit(p));
            }
        if to_bib && let Some(p) = self.library.get(id) {
            self.form = Some(BibForm::to_bib(p));
        }
        if out_of_bib && let Some(p) = self.library.get_mut(id) {
            p.floating = true;
            p.touch();
            self.mark_library_dirty();
            self.toasts.info(format!("{key} is out of the .bib, still in the library"));
        }
        if insert {
            self.editor.insert_at_cursor(&format!("\\cite{{{key}}}"));
            self.view = View::Write;
        }
    }

    pub(super) fn paper_overview(&mut self, ui: &mut egui::Ui, id: u64) {
        let mut changed = false;
        let mut act = None;
        let mut goto: Option<(std::path::PathBuf, usize)> = None;
        let mut open_annotation: Option<(usize, u64, f32)> = None;
        let mut open_comment = None;
        self.poll_pdf_comments(ui.ctx(), id);
        let mut attach = false;
        let mut detach = false;
        let mut open_reader = false;
        let mut start_ai = false;
        let mut send = None;
        let ai_busy_with = self.ai_overview_job.as_ref().map(|(i, _)| *i);
        let ai_model = self.ai.key().map(|_| self.ai.model().to_string());
        let palette = crate::theme::current(ui);
        let root = self.ws.root.clone();
        let uses = self.library.get(id).and_then(|p| self.scan.citations.get(&p.entry.key)).cloned().unwrap_or_default();
        let rel = |p: &std::path::Path| crate::fsutil::relative_to(p, &root).unwrap_or_else(|| p.display().to_string());
        let Some(p) = self.library.get_mut(id) else { return };

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.columns(2, |cols| {
                // ----- left column: metadata & reading info -----
                let ui = &mut cols[0];
                ui.strong("Details");
                egui::Grid::new("paper-meta").num_columns(2).spacing([12.0, 4.0]).striped(true).show(ui, |ui| {
                    let row = |ui: &mut egui::Ui, k: &str, v: String| {
                        if !v.is_empty() {
                            ui.weak(k);
                            ui.add(egui::Label::new(v).wrap());
                            ui.end_row();
                        }
                    };
                    act = inline::entry_rows(ui, &mut self.lib_ui.inline, p);
                    row(ui, "Added", library::format_date(p.added));
                    row(ui, "Last opened", date_or_never(p.last_opened));
                    row(ui, "Times opened", p.open_count.to_string());
                    if p.modified > 0 {
                        row(ui, "Last edited", library::format_date(p.modified));
                    }
                    if let Some(n) = p.page_count {
                        row(ui, "PDF pages", n.to_string());
                    }
                    row(ui, "Annotations", format!("{} ({} notes)", p.annotations.len(), p.annotations.iter().filter(|a| !a.text.is_empty()).count()));
                });
                if let Some(progress) = p.progress() {
                    ui.add(egui::ProgressBar::new(progress).text(format!("Read up to page {} of {}", p.last_page + 1, p.page_count.unwrap_or(0))));
                }
                ui.add_space(8.0);

                ui.horizontal(|ui| {
                    ui.weak("Status");
                    for s in ReadStatus::ALL {
                        if ui.selectable_label(p.status == s, RichText::new(s.label()).color(status_color(s))).clicked() {
                            p.status = s;
                            changed = true;
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.weak("Rating");
                    for star in 1..=5u8 {
                        let filled = p.rating >= star;
                        if ui.add(egui::Button::new(if filled { "★" } else { "☆" }).frame(false)).clicked() {
                            p.rating = if p.rating == star { 0 } else { star };
                            changed = true;
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.weak("Tags");
                    let mut remove = None;
                    for (i, t) in p.tags.iter().enumerate() {
                        if ui.small_button(format!("#{t} ✖")).on_hover_text("Remove tag").clicked() {
                            remove = Some(i);
                        }
                    }
                    if let Some(i) = remove {
                        p.tags.remove(i);
                        changed = true;
                    }
                    let r = ui.add(egui::TextEdit::singleline(&mut self.lib_ui.new_tag).hint_text("+ tag").desired_width(80.0));
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        let t = self.lib_ui.new_tag.trim().trim_start_matches('#').to_string();
                        if !t.is_empty() && !p.tags.contains(&t) {
                            p.tags.push(t);
                            changed = true;
                        }
                        self.lib_ui.new_tag.clear();
                    }
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.weak("PDF");
                    match &p.pdf {
                        Some(path) => {
                            ui.monospace(path);
                            if ui.small_button("📖 Read").clicked() {
                                open_reader = true;
                            }
                            if ui.small_button("↗").on_hover_text("Open in the system PDF viewer").clicked() {
                                let _ = crate::fsutil::open_external(&root.join(path));
                            }
                            if ui.small_button("Replace…").clicked() {
                                attach = true;
                            }
                            if ui.small_button("Detach").on_hover_text("Unlink the PDF (the file stays in papers/)").clicked() {
                                detach = true;
                            }
                        }
                        None => {
                            if ui.button("📎 Attach PDF…").clicked() {
                                attach = true;
                            }
                        }
                    }
                });
                ui.add_space(8.0);
                ui.strong(format!("Cited in the project ({})", uses.len()));
                if uses.is_empty() {
                    ui.weak("Not cited yet.");
                }
                for u in &uses {
                    if ui.link(format!("{}:{}", rel(&u.file), u.line)).clicked() {
                        goto = Some((u.file.clone(), u.line));
                    }
                }
                act = inline::abstract_text(ui, &mut self.lib_ui.inline, p).or(act.take());

                // ----- right column: notes, ideas, annotations -----
                let ui = &mut cols[1];
                ui.horizontal(|ui| {
                    ui.strong("✨ AI overview");
                    let why_not = if p.ai_overview.is_some() {
                        Some("Already written for this paper: it's saved below, so the paper isn't sent twice.")
                    } else if p.pdf.is_none() {
                        Some("Attach a PDF first: the overview is written from the paper's text.")
                    } else if ai_model.is_none() {
                        Some("Add an OpenRouter API key in Settings > AI first.")
                    } else if ai_busy_with.is_some() {
                        Some("An overview is being written. One at a time, to spare the free requests.")
                    } else {
                        None
                    };
                    let button = egui::Button::new("Write with AI").small();
                    let r = ui.add_enabled(why_not.is_none(), button).on_disabled_hover_text(why_not.unwrap_or_default());
                    if r.on_hover_text(format!(
                        "Sends the PDF's text to {} through OpenRouter and saves a short overview here. Uses one request.",
                        ai_model.as_deref().unwrap_or_default()
                    ))
                    .clicked()
                    {
                        start_ai = true;
                    }
                });
                if ai_busy_with == Some(id) {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.weak("Reading the paper and writing an overview…");
                    });
                } else if let Some(ov) = &p.ai_overview {
                    egui::Frame::new().fill(palette.surface).stroke(egui::Stroke::new(1.0, palette.border)).corner_radius(6.0).inner_margin(8).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(egui::Label::new(&ov.text).selectable(true).wrap());
                    });
                    ui.label(RichText::new(format!("Written by {} on {}. AI can be wrong: check against the paper.", ov.model, library::format_date(ov.created))).small().color(palette.muted));
                } else if p.pdf.is_some() {
                    ui.weak("A five-line overview (gist, contribution, method, findings, limitations), written once and saved.");
                }
                ui.add_space(6.0);
                ui.strong("📝 Summary & notes");
                let r = ui.add(
                    egui::TextEdit::multiline(&mut p.notes)
                        .hint_text("Main contributions, methods, results, critique…")
                        .desired_rows(10)
                        .desired_width(f32::INFINITY),
                );
                text_field(&r, Field::Notes);
                changed |= r.changed();
                ui.add_space(6.0);
                ui.strong("💡 Ideas for the project");
                let r = ui.add(
                    egui::TextEdit::multiline(&mut p.ideas)
                        .hint_text("How does this relate to my work? Where could I cite it? Follow-ups…")
                        .desired_rows(6)
                        .desired_width(f32::INFINITY),
                );
                text_field(&r, Field::Ideas);
                changed |= r.changed();
                ui.add_space(6.0);
                ui.strong(format!("🖊 Highlights & post-its ({})", p.annotations.len()));
                if p.annotations.is_empty() {
                    ui.weak("Open the PDF reader to highlight, draw or stick notes on pages.");
                }
                let mut delete = None;
                let has_pdf = p.pdf.is_some();
                let order: Vec<u64> = p.annotations_in_reading_order().iter().map(|a| a.id).collect();
                for aid in order {
                    let Some(a) = p.annotation_mut(aid) else { continue };
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 18.0), egui::Sense::hover());
                        ui.painter().rect_filled(rect, 2.0, rgb(a.color));
                        if ui.link(format!("p. {}", a.page + 1)).on_hover_text("Show in the reader").clicked() {
                            open_annotation = Some((a.page, a.id, a.bounds()[1]));
                        }
                        ui.weak(a.kind_label());
                        // The button first, from the right; the comment in what is
                        // left, so the row is never wider than the panel.
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("🗑").clicked() {
                                delete = Some(aid);
                            }
                            if has_pdf
                                && matches!(a.kind, library::AnnotationKind::Highlight { .. })
                                && ui.small_button("To editor").on_hover_text(quote::HINT).clicked()
                            {
                                send = Some(aid);
                            }
                            let r = ui.add(egui::TextEdit::singleline(&mut a.text).hint_text("comment").desired_width(f32::INFINITY));
                            text_field(&r, Field::Comment(aid));
                            if r.changed() {
                                changed = true;
                            }
                        });
                    });
                }
                if let Some(aid) = delete {
                    p.remove_annotation(aid);
                    changed = true;
                }
                open_comment = self.lib_ui.comments.show(ui);
            });
        });

        if changed {
            if let Some(p) = self.library.get_mut(id) {
                p.touch();
            }
            self.mark_library_dirty();
        }
        self.inline_act(id, act);
        if detach {
            if let Some(p) = self.library.get_mut(id) {
                p.pdf = None;
            }
            self.mark_library_dirty();
        }
        if attach
            && let Some(src) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).pick_file() {
                let key = self.library.get(id).map(|p| p.entry.key.clone()).unwrap_or_default();
                match library::import_pdf(&self.ws.root, &self.ws.papers_dir(), &key, &src) {
                    Ok(rel) => {
                        if let Some(p) = self.library.get_mut(id) {
                            p.pdf = Some(rel);
                            p.page_count = None;
                            p.last_page = 0;
                        }
                        self.mark_library_dirty();
                    }
                    Err(e) => self.toasts.error(e),
                }
            }
        if let Some(aid) = send {
            self.send_highlight(ui.ctx(), id, aid);
        }
        if start_ai {
            self.start_ai_overview(ui.ctx(), id);
        }
        if open_reader {
            self.lib_ui.tab = PaperTab::Reader;
        }
        if let Some((page, aid, y)) = open_annotation {
            self.lib_ui.tab = PaperTab::Reader;
            self.ensure_reader_loaded(id);
            self.reader.open_annotation(page, aid, y);
        }
        if let Some((nth, comment)) = open_comment {
            self.open_pdf_comment(id, nth, &comment);
        }
        if let Some((f, l)) = goto {
            self.open_file(&f, Some(l));
        }
    }

    pub(super) fn ensure_reader_loaded(&mut self, id: u64) {
        let Some(p) = self.library.get(id) else { return };
        let Some(pdf) = p.pdf.clone() else { return };
        if self.lib_ui.reader_loaded.as_ref() != Some(&(id, pdf.clone())) {
            let abs = self.ws.root.join(&pdf);
            self.reader.load(&abs);
            self.reader.scroll_to(p.last_page, 0.0, false);
            self.lib_ui.reader_loaded = Some((id, pdf));
        }
    }

    pub(super) fn paper_reader(&mut self, ui: &mut egui::Ui, id: u64) {
        self.ensure_reader_loaded(id);
        let share = crate::theme::Share::right("reader-notes", 0.2);
        share.slide(share.panel().min_size(180.0), ui, !self.lib_ui.hide_reader_notes, |ui| {
            let mut changed = false;
            if let Some(p) = self.library.get_mut(id) {
                ui.horizontal(|ui| {
                    ui.strong("📝 Notes");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("⏵").on_hover_text("Hide notes").clicked() {
                            self.lib_ui.hide_reader_notes = true;
                        }
                    });
                });
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    let r = ui.add(egui::TextEdit::multiline(&mut p.notes).hint_text("Summary & notes").desired_rows(14).desired_width(f32::INFINITY));
                    text_field(&r, Field::Notes);
                    changed |= r.changed();
                    ui.strong("💡 Ideas");
                    let r = ui.add(egui::TextEdit::multiline(&mut p.ideas).hint_text("Ideas for the project").desired_rows(8).desired_width(f32::INFINITY));
                    text_field(&r, Field::Ideas);
                    changed |= r.changed();
                });
            }
            if changed {
                if let Some(p) = self.library.get_mut(id) {
                    p.touch();
                }
                self.mark_library_dirty();
            }
        });
        egui::CentralPanel::default().show(ui, |ui| {
            if self.lib_ui.hide_reader_notes
                && ui.small_button("⏴ Show notes").clicked() {
                    self.lib_ui.hide_reader_notes = false;
                }
            let r = self.reader.show(ui, self.library.get_mut(id));
            let mut dirty = r.annotations_changed;
            if let Some(p) = self.library.get_mut(id) {
                if let Some(n) = r.loaded_pages {
                    p.record_open(n);
                    dirty = true;
                }
                if p.page_count.is_some() && p.last_page != self.reader.current_page && self.reader.page_count() > 0 {
                    p.last_page = self.reader.current_page;
                    dirty = true;
                }
            }
            if dirty {
                self.mark_library_dirty();
            }
            if let Some(aid) = r.quote {
                self.send_highlight(ui.ctx(), id, aid);
            }
        });
    }
}
