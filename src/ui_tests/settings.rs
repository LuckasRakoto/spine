//! Settings, end to end: shortcuts, snippets, the AI provider and its keys,
//! and opening them from the welcome screen.

use super::*;

/// Settings > Shortcuts: add a key to a command, steal one from another
/// command, reject plain letters, cancel with Esc, reset.
#[test]
fn rebinding_shortcuts() {
    use crate::keymap::Command;
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root);
    h.run_steps(3);
    h.get_by_label("Settings").click();
    h.run_steps(2);
    h.get_by_label("Shortcuts").click();
    h.run_steps(2);

    // F7 for "Go to Library".
    h.get_by_label("Add shortcut for Go to Library").click();
    h.run_steps(2);
    assert!(crate::keymap::capturing(&h.ctx), "waiting for a key");
    h.key_press(egui::Key::F7);
    h.run_steps(2);
    assert!(!crate::keymap::capturing(&h.ctx));
    assert_eq!(h.state().config.keybindings.get("view-library"), Some(&vec!["Cmd+2".to_string(), "F7".to_string()]));
    // and it works
    h.get_by_label("Write").click();
    h.run_steps(2);
    h.key_press(egui::Key::F7);
    h.run_steps(2);
    assert_eq!(h.state().ws.as_ref().unwrap().view, crate::app::View::Library);

    // Taking ⌘S away from Save.
    h.get_by_label("Settings").click();
    h.run_steps(2);
    h.get_by_label("Add shortcut for Compile").click();
    h.run_steps(2);
    // a plain letter is refused and capture continues
    h.key_press(egui::Key::K);
    h.run_steps(2);
    assert!(crate::keymap::capturing(&h.ctx));
    assert!(!h.state().config.keybindings.contains_key("compile"));
    // while capturing, ⌘S doesn't save — it becomes the binding
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
    h.run_steps(2);
    let km = crate::keymap::Keymap::from_overrides(&h.state().config.keybindings);
    assert!(km.get(Command::Save).is_empty(), "Save lost ⌘S");
    assert_eq!(km.get(Command::Compile).len(), 2);
    h.get_by_label("Reset Save all (and compile, if enabled)").click();
    h.run_steps(2);
    h.get_by_label("Reset Compile").click();
    h.run_steps(2);
    // Esc cancels a capture without binding anything.
    h.get_by_label("Add shortcut for Quit").click();
    h.run_steps(2);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(!crate::keymap::capturing(&h.ctx));
    // Removing a key.
    let remove = format!("Remove {} from Save all (and compile, if enabled)", crate::keymap::label(&h.ctx, Command::Save));
    h.get_by_label(&remove).click();
    h.run_steps(2);
    assert_eq!(h.state().config.keybindings.get("save"), Some(&vec![]));
    h.get_by_label("Reset all").click();
    h.run_steps(2);
    assert!(h.state().config.keybindings.is_empty(), "{:?}", h.state().config.keybindings);
    // The page says vim's keys aren't edited here, and marks what vim takes over.
    h.get_by_label("Vim keys are not changed here");
    assert!(h.query_by_label("vim: :w").is_none());
    h.state_mut().config.vim_mode = true;
    h.run_steps(2);
    h.get_by_label("vim: :w");
    h.state_mut().config.vim_mode = false;
    h.run_steps(2);
    // Leaving the page drops a pending capture so shortcuts work again.
    h.get_by_label("Add shortcut for Quit").click();
    h.run_steps(2);
    h.get_by_label("Write").click();
    h.run_steps(3);
    assert!(!crate::keymap::capturing(&h.ctx));
}

/// Snippets: add the examples in Settings (saved in the thesis folder),
/// then type a trigger + Tab in the editor and fill the stops with Tab.
#[test]
fn snippets_from_settings_to_editor() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root.clone());
    h.run_steps(3);
    h.get_by_label("Settings").click();
    h.run_steps(2);
    h.get_by_label("Snippets").click();
    h.run_steps(2);
    h.get_by_label("Add examples").click();
    h.run_steps(2);
    let saved = crate::snippets::load(&root).unwrap();
    assert_eq!(saved, crate::snippets::examples(), "saved in the thesis");
    assert!(crate::snippets::path(&root).starts_with(root.join(crate::workspace::META_DIR)));
    // a new, empty snippet shows what's missing
    h.get_by_label("New snippet").click();
    h.run_steps(2);
    h.get_by_label("needs a trigger");
    h.get_by_label("Snippet 1 trigger").click();
    h.run_steps(1);
    h.get_by_label("Snippet 1 trigger").type_text("bf");
    h.run_steps(1);
    h.get_by_label("Snippet 1 body").click();
    h.run_steps(1);
    h.get_by_label("Snippet 1 body").type_text("\\textbf{$1}$0");
    h.run_steps(2);
    assert_eq!(crate::snippets::load(&root).unwrap()[0].trigger, "bf");

    h.get_by_label("Write").click();
    h.run_steps(2);
    h.get_by_label("Editor: main.tex").click();
    h.run_steps(2);
    let before = editor_text(&h);
    h.get_by_label("Editor: main.tex").type_text("\neq");
    h.run_steps(2);
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    let text = editor_text(&h);
    assert!(text.contains("\\begin{equation}\n  E = mc^2\n  \\label{eq:name}\n\\end{equation}\n"), "{text}");
    // the first stop (E = mc^2) is selected: typing replaces it
    h.get_by_label("Editor: main.tex").type_text("a+b");
    h.run_steps(2);
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    h.get_by_label("Editor: main.tex").type_text("sum");
    h.run_steps(2);
    let text = editor_text(&h);
    assert!(text.contains("  a+b\n  \\label{eq:sum}\n\\end{equation}"), "{text}");
    // Shift+Tab goes back a stop, Tab forward again.
    let selected = |h: &Harness<'static, ThesisApp>| {
        let d = h.state().ws.as_ref().unwrap().editor.active_doc().unwrap();
        d.text[d.selection.clone()].to_string()
    };
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Tab);
    h.run_steps(2);
    assert_eq!(selected(&h), "a+b");
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    assert_eq!(selected(&h), "sum");
    // Tab to $0 ends the snippet; then the menu inserts one too.
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    assert!(h.state().ws.as_ref().unwrap().editor.active_doc().unwrap().snippet.is_none());
    // undo takes the whole thing back in a few steps, never past the original
    for _ in 0..6 {
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        h.run_steps(1);
    }
    assert_eq!(editor_text(&h), before);
    h.get_by_label("Snippets").click();
    h.run_steps(2);
    h.get_by_label_contains("Bulleted list").click();
    h.run_steps(2);
    assert!(editor_text(&h).contains("\\begin{itemize}"));

    // Enter takes the highlighted snippet as Tab does…
    h.state_mut().ws.as_mut().unwrap().editor.active_doc_mut().unwrap().snippet = None;
    let end = editor_text(&h).len();
    h.state_mut().ws.as_mut().unwrap().editor.active_doc_mut().unwrap().select(end..end);
    h.run_steps(2);
    h.get_by_label("Editor: main.tex").type_text("\nbf");
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    h.get_by_label("Editor: main.tex").type_text("bold");
    h.run_steps(2);
    assert!(editor_text(&h).ends_with("\n\\textbf{bold}"), "{}", editor_text(&h));
    // …and Shift+Enter is a plain new line, the word left as typed.
    h.state_mut().ws.as_mut().unwrap().editor.active_doc_mut().unwrap().snippet = None;
    let end = editor_text(&h).len();
    h.state_mut().ws.as_mut().unwrap().editor.active_doc_mut().unwrap().select(end..end);
    h.run_steps(2);
    h.get_by_label("Editor: main.tex").type_text("\nbf");
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Enter);
    h.run_steps(2);
    assert!(editor_text(&h).ends_with("\\textbf{bold}\nbf\n"), "{}", editor_text(&h));
}

#[test]
fn settings_from_the_welcome_screen() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let cfg = dir.path().join("config.json");
    crate::config::AppConfig { theme: crate::theme::ThemeChoice::Dark, tour_seen: true, ..Default::default() }.save(&cfg).unwrap();
    let cfg2 = cfg.clone();
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_eframe(move |cc| ThesisApp::with_config(cc, cfg2, None));
    h.run_steps(2);
    assert!(h.state().ws.is_none(), "welcome screen");

    h.get_by_label("Settings").click();
    h.run_steps(2);
    assert!(h.state().welcome_settings);
    // Only the settings for every thesis: a thesis's own need one open.
    assert_eq!(h.query_all_by_label("Personalization").count(), 2, "the tab, and its page");
    for tab in ["Project", "Compiler", "Snippets"] {
        assert!(h.query_by_label(tab).is_none(), "{tab} needs a thesis");
    }
    h.get_by_label("Editor").click();
    h.run_steps(2);
    assert!(h.state().config.show_line_numbers);
    h.get_by_label("Show line numbers").click();
    h.run_steps(2);
    assert!(!h.state().config.show_line_numbers);
    assert!(!crate::config::AppConfig::load(&cfg).show_line_numbers, "saved");
    // Help, without a thesis: no tour, but updates and the spine command.
    h.get_by_label("Help").click();
    h.run_steps(2);
    assert!(h.query_by_label("Take the tour").is_none());
    h.get_by_label_contains("You have Spine");

    // Back to New / Open.
    h.get_by_label("Close settings").click();
    h.run_steps(2);
    assert!(!h.state().welcome_settings);
    h.get_by_label("New project…");

    // Opening a thesis takes the settings state along: Help is still the tab.
    h.state_mut().open_workspace(&egui::Context::default(), &root);
    h.run_steps(2);
    let w = h.state_mut().ws.as_mut().expect("thesis opened");
    assert_eq!(w.prefs.tab, crate::settings_view::SettingsTab::Help);
    assert!(!w.editor.line_numbers, "the editor uses the setting");
    w.view = crate::app::View::Settings;
    h.run_steps(2);
    h.get_by_label("Take the tour");
    h.get_by_label("Project").click();
    h.run_steps(2);
    h.get_by_label("Main file");
}

/// Settings > AI switches between OpenRouter and Groq, each with its own key;
/// Ask AI then says where questions go.
#[test]
fn groq_can_be_chosen_in_settings() {
    if std::env::var(crate::ai::GROQ_KEY_ENV).is_ok() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let config = crate::config::AppConfig {
        tour_seen: true,
        ai: crate::ai::AiSettings { api_key: "sk-or-v1-test".into(), ..Default::default() },
        ..Default::default()
    };
    let mut h = harness_with(dir.path(), root, config);
    h.run_steps(3);
    {
        let w = h.state_mut().ws.as_mut().unwrap();
        w.view = View::Settings;
        w.prefs.tab = crate::settings_view::SettingsTab::Ai;
    }
    h.run_steps(2);
    h.get_by_label("OpenRouter API key");
    h.get_by_label("Groq").click();
    h.run_steps(2);
    assert_eq!(h.state().config.ai.provider, crate::ai::Provider::Groq);
    h.get_by_label("Groq API key");
    h.get_by_label_contains("Create a free key at console.groq.com");
    assert!(h.state().ws.as_ref().unwrap().ai.key().is_none(), "the OpenRouter key isn't used for Groq");

    h.state_mut().config.ai.groq_key = "gsk_test".into();
    h.run_steps(2);
    let w = h.state_mut().ws.as_mut().unwrap();
    assert_eq!(w.ai.access(), Some(crate::ai::Access { provider: crate::ai::Provider::Groq, key: "gsk_test".into(), from_env: false }), "the thesis follows the preference");
    w.view = View::Write;
    w.set_assistant_shown(true);
    h.run_steps(3);
    h.get_by_label(&format!("Sent to Groq ({}) only when you press Send.", crate::ai::GROQ_DEFAULT_MODEL));
}

/// The AI keys (one per provider) survive using the app and starting it again.
#[test]
fn ai_keys_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let ai = crate::ai::AiSettings { api_key: "sk-or-v1-keep".into(), groq_key: "gsk_keep".into(), ..Default::default() };
    let config = crate::config::AppConfig { tour_seen: true, ai: ai.clone(), ..Default::default() };
    let cfg = dir.path().join("config.json");
    let keys = |path: &Path| {
        let c = crate::config::AppConfig::load(path);
        (c.ai.api_key, c.ai.groq_key)
    };
    let expected = ("sk-or-v1-keep".to_string(), "gsk_keep".to_string());
    for round in 0..2 {
        let mut h = if round == 0 { harness_with(dir.path(), root.clone(), config.clone()) } else {
            let (cfg, root) = (cfg.clone(), root.clone());
            Harness::builder().with_size(egui::vec2(1500.0, 950.0)).build_eframe(move |cc| ThesisApp::with_config(cc, cfg, Some(root)))
        };
        h.run_steps(5);
        assert_eq!(h.state().config.ai, ai, "round {round}: loaded");
        h.state_mut().config.word_wrap = !h.state().config.word_wrap;
        h.run_steps(3);
        assert_eq!(keys(&cfg), expected, "round {round}: saved after a change");
        h.state_mut().shutdown_for_test();
        assert_eq!(keys(&cfg), expected, "round {round}: saved on quit");
    }
}
