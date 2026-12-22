//! Settings > Personalization (theme cards, fonts) and Settings > Editor.

use super::*;

/// A clickable miniature of a theme; `System` shows both halves.
pub(super) fn theme_card(ui: &mut egui::Ui, choice: ThemeChoice, selected: bool) -> egui::Response {
    let size = egui::vec2(132.0, 104.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let cur = theme::current(ui);
    let painter = ui.painter();
    let preview = egui::Rect::from_min_size(rect.min, egui::vec2(size.x, 76.0));
    let draw = |clip: egui::Rect, dark: bool| {
        let p = theme::palette(dark);
        let painter = painter.with_clip_rect(clip);
        painter.rect_filled(preview, 8.0, p.panel);
        let side = egui::Rect::from_min_size(preview.min, egui::vec2(18.0, preview.height()));
        painter.rect_filled(side, egui::CornerRadius { nw: 8, sw: 8, ne: 0, se: 0 }, p.sidebar);
        painter.rect_filled(egui::Rect::from_min_size(side.min + egui::vec2(4.0, 8.0), egui::vec2(10.0, 10.0)), 3.0, p.accent_soft);
        let x = side.right() + 8.0;
        for (i, w) in [70.0, 52.0, 62.0, 40.0].iter().enumerate() {
            let y = preview.top() + 12.0 + i as f32 * 12.0;
            painter.rect_filled(egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(*w, 5.0)), 2.5, if i == 0 { p.text } else { p.muted.gamma_multiply(0.7) });
        }
        painter.rect_filled(egui::Rect::from_min_size(egui::pos2(x, preview.bottom() - 16.0), egui::vec2(34.0, 9.0)), 4.0, p.accent);
    };
    match choice {
        ThemeChoice::Light => draw(preview, false),
        ThemeChoice::Dark => draw(preview, true),
        ThemeChoice::System => {
            let mid = preview.center().x;
            draw(egui::Rect::from_min_max(preview.min, egui::pos2(mid, preview.max.y)), false);
            draw(egui::Rect::from_min_max(egui::pos2(mid, preview.min.y), preview.max), true);
        }
    }
    let stroke = if selected {
        egui::Stroke::new(2.0, cur.accent)
    } else if resp.hovered() {
        egui::Stroke::new(1.0, cur.muted)
    } else {
        egui::Stroke::new(1.0, cur.border)
    };
    painter.rect_stroke(preview, 8.0, stroke, egui::StrokeKind::Outside);
    let label_color = if selected { cur.accent } else { cur.text };
    painter.text(
        egui::pos2(rect.center().x, preview.bottom() + 16.0),
        egui::Align2::CENTER_CENTER,
        choice.label(),
        egui::TextStyle::Body.resolve(ui.style()),
        label_color,
    );
    resp.accessible_name(format!("{} theme", choice.label()))
}

pub(super) fn personalization(ui: &mut egui::Ui, cfg: &mut AppConfig) {
    section_title(ui, "Personalization", "Make the app look the way you like.");
    ui.label(egui::RichText::new("Theme").strong());
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        for choice in ThemeChoice::ALL {
            if theme_card(ui, choice, cfg.theme == choice).clicked() {
                cfg.theme = choice;
            }
        }
    });
    ui.label(egui::RichText::new("System follows your computer's light/dark setting.").small().color(theme::current(ui).muted));
    ui.add_space(18.0);
    egui::Grid::new("personal-settings").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
        ui.label("Interface size");
        ui.horizontal(|ui| {
            for (label, z) in [("Small", 0.9_f32), ("Default", 1.0), ("Large", 1.15), ("Larger", 1.3)] {
                if ui.selectable_label((cfg.ui_zoom - z).abs() < 0.01, label).clicked() {
                    cfg.ui_zoom = z;
                }
            }
        });
        ui.end_row();
        ui.label("");
        ui.add(egui::Slider::new(&mut cfg.ui_zoom, 0.7..=2.0).fixed_decimals(2).text("custom"));
        ui.end_row();
        ui.label("Animations");
        ui.checkbox(&mut cfg.animations, "Slide panels in and out").on_hover_text(
            "The PDF, Chatbot, Files and Problems panels slide in and out, and menus fade, all in about a tenth of a second. Off: they appear and go at once.",
        );
        ui.end_row();
        ui.label("Library");
        ui.checkbox(&mut cfg.confirm_paper_delete, "Ask before deleting a paper")
            .on_hover_text(format!("Deleting a paper also moves its PDF to the {}. Off: it happens without asking.", crate::file_ops::trash_name()));
        ui.end_row();
    });
    ui.add_space(18.0);
    ui.label(egui::RichText::new("Sidebar").strong());
    let cmd = if ui.ctx().os().is_mac() { "⌘" } else { "Ctrl+" };
    ui.label(egui::RichText::new(format!("The tools shown in the bar on the left. Drag the icons there to reorder them: {cmd}1, {cmd}2… open them from the top. Write is always there. A hidden tool has no number, but a shortcut you gave it in Settings > Shortcuts still opens it.")).small().color(theme::current(ui).muted));
    ui.add_space(4.0);
    for tool in cfg.tools().into_iter().filter(|t| t.can_hide()) {
        let mut shown = cfg.shows_tool(tool);
        if ui.checkbox(&mut shown, tool.name()).changed() {
            cfg.set_tool_shown(tool, shown);
        }
    }
    if !cfg.tool_order.is_empty() {
        ui.add_space(4.0);
        if ui.button("Default order").on_hover_text("Put the sidebar's icons back in their original order").clicked() {
            cfg.tool_order.clear();
        }
    }
}

pub(super) fn editor_settings(ui: &mut egui::Ui, cfg: &mut AppConfig) {
    section_title(ui, "Editor", "Writing comfort in the LaTeX editor.");
    egui::Grid::new("editor-settings").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
        ui.label("Font size");
        ui.add(egui::Slider::new(&mut cfg.editor_font_size, 9.0..=28.0).fixed_decimals(0));
        ui.end_row();
        ui.label("");
        ui.checkbox(&mut cfg.word_wrap, "Wrap long lines on screen");
        ui.end_row();
        ui.label("");
        ui.checkbox(&mut cfg.hard_wrap, "Start a new line when typing reaches the edge").on_hover_text(
            "In .tex files, adds a real line break at the last space, as if you pressed Enter. LaTeX reads a single line break as a space, so the PDF doesn't change. A comment continues with %.",
        );
        ui.end_row();
        ui.label("");
        ui.checkbox(&mut cfg.show_line_numbers, "Show line numbers");
        ui.end_row();
        ui.label("");
        ui.checkbox(&mut cfg.indent_guides, "Show indentation guides")
            .on_hover_text("A faint vertical line at each level of indentation, to see which lines go together.");
        ui.end_row();
        ui.label("Tab key");
        ui.horizontal(|ui| {
            ui.radio_value(&mut cfg.indent_with_spaces, false, "Inserts a tab");
            ui.radio_value(&mut cfg.indent_with_spaces, true, "Inserts spaces");
        });
        ui.end_row();
        if cfg.indent_with_spaces {
            ui.label("Spaces per Tab");
            let r = ui.add(egui::Slider::new(&mut cfg.indent_spaces, 1..=8));
            let _ = r.accessible_name("Spaces per Tab");
            ui.end_row();
        }
        ui.label("");
        ui.label(
            egui::RichText::new("Tab indents the selected lines, and Shift+Tab takes one level of indentation away.")
                .small()
                .color(theme::current(ui).muted),
        );
        ui.end_row();
        ui.label("Autosave");
        ui.add(egui::Slider::new(&mut cfg.autosave_secs, 0..=300).suffix(" s").text("0 = off"));
        ui.end_row();
        ui.label("Saving");
        ui.checkbox(&mut cfg.compile_on_save, crate::keymap::fill(ui.ctx(), "Compile when saving ({key:save}, or :w in vim mode)"));
        ui.end_row();
        ui.label("");
        ui.label(egui::RichText::new("Autosave never compiles; only an explicit save does.").small().color(theme::current(ui).muted));
        ui.end_row();
    });
    ui.add_space(14.0);
    ui.label(egui::RichText::new("Keybindings").strong());
    ui.add_space(4.0);
    ui.checkbox(&mut cfg.vim_mode, "Vim mode").on_hover_text("Modal editing: Normal, Insert and Visual modes");
    let p = theme::current(ui);
    if cfg.vim_mode {
        ui.label(egui::RichText::new(
            "Vim's keys are fixed: they can't be changed in Settings > Shortcuts, which only sets the app's shortcuts. While Vim mode is on, the editor's Save, Undo, Redo, Find, Find next/previous and Close tab shortcuts are off: use :w, u, Ctrl+R, / ? n N and :q. Other shortcuts (Compile, Show in PDF, Go to…, Insert citation, copy and paste) keep working.\n\nEsc or Ctrl+[ for Normal mode. Motions h j k l w b e 0 ^ $ gg G { } % f t F T ; ,  ·  operators d c y > < gu gU with motions and text objects (iw aw i{ a{ i( i[ i\" …)  ·  x X r s S D C J ~ p P o O i a I A v V  ·  u and Ctrl+R to undo/redo  ·  / ? n N * #  ·  :w :q :wq :x :<line>. Yanks also go to the system clipboard.",
        ).small().color(p.muted));
    } else {
        ui.label(egui::RichText::new(crate::keymap::fill(ui.ctx(), "{key:undo} undoes, {key:redo} redoes. Turn on Vim mode for modal editing.")).small().color(p.muted));
    }
}
