//! Screenshots of the app for the README and for review, rendered on the GPU
//! (ignored by default: `cargo test screenshots -- --ignored`).

use super::*;

#[test]
#[ignore = "needs a GPU; run with --ignored to write screenshots to target/ui-screenshots"]
fn ui_screenshots() {
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/ui-screenshots");
    std::fs::create_dir_all(&out).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root);
    let save = |h: &mut Harness<'static, ThesisApp>, name: &str| {
        let img = h.render().expect("render");
        img.save(out.join(format!("{name}.png"))).unwrap();
    };
    h.run_steps(3);
    step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().is_some_and(|w| !w.scan.citations.is_empty()));
    if compile_and_wait(&mut h) {
        // let the preview render its pages
        step_until(&mut h, Duration::from_secs(3), |_| false);
    }
    // Open the introduction chapter to show highlighting and the outline.
    let intro = h.state().ws.as_ref().unwrap().ws.root.join("chapters/introduction.tex");
    h.state_mut().ws.as_mut().unwrap().open_file(&intro, Some(3));
    step_until(&mut h, Duration::from_secs(1), |_| false);
    save(&mut h, "1-write");
    h.query_all_by_label("introduction.tex").next().unwrap().click_secondary();
    h.run_steps(3);
    save(&mut h, "1-write-file-menu");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    // Typing past the edge with "Start a new line…" on.
    {
        let w = h.state_mut().ws.as_mut().unwrap();
        w.editor.hard_wrap = true;
        let notes = w.ws.root.join("notes.tex");
        std::fs::write(&notes, "").unwrap();
        w.open_file(&notes, None);
    }
    h.run_steps(2);
    h.get_by_label("Editor: notes.tex").click();
    h.run_steps(2);
    for c in "Spine starts a new line by itself when the text reaches the edge of the editor. % and a comment that keeps going past the edge stays a comment. ".repeat(2).chars() {
        h.event(egui::Event::Text(c.to_string()));
        h.step();
    }
    h.run_steps(3);
    save(&mut h, "1-write-hard-wrap");
    h.state_mut().ws.as_mut().unwrap().editor.hard_wrap = false;
    // Vim normal mode: the block cursor only, no thin caret beside it.
    // (The app keeps the editor in step with this preference.)
    h.state_mut().config.vim_mode = true;
    h.run_steps(2);
    h.get_by_label("Editor: notes.tex").click();
    h.run_steps(2);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    for k in ["g", "g", "w", "w"] {
        h.event(egui::Event::Text(k.into()));
        h.run_steps(1);
    }
    h.run_steps(2);
    save(&mut h, "1-write-vim-normal");
    h.state_mut().config.vim_mode = false;
    h.run_steps(2);

    h.get_by_label("Library").click();
    let id = h.state().ws.as_ref().unwrap().library.papers[0].id;
    h.state_mut().ws.as_mut().unwrap().lib_ui.selected = Some(id);
    step_until(&mut h, Duration::from_millis(500), |_| false);
    save(&mut h, "2-library-overview");

    if h.query_by_label_contains("Read PDF").is_some() {
        h.get_by_label_contains("Read PDF").click();
        step_until(&mut h, Duration::from_secs(3), |_| false);
        save(&mut h, "3-reader");
    }

    h.state_mut().ws.as_mut().unwrap().form = Some(crate::bibform::BibForm::new_paper());
    step_until(&mut h, Duration::from_millis(300), |_| false);
    save(&mut h, "4-add-paper");
    h.state_mut().ws.as_mut().unwrap().form = None;

    h.get_by_label("Settings").click();
    step_until(&mut h, Duration::from_millis(300), |_| false);
    save(&mut h, "5-settings");

    // Source control with a commit and a diff.
    if crate::git::find_git().is_some() {
        let root = h.state().ws.as_ref().unwrap().ws.root.clone();
        let bin = crate::git::find_git().unwrap();
        let g = crate::git::Git::init(bin.clone(), &root).unwrap();
        g.set_identity("A. Student", "student@example.invalid").unwrap();
        g.run(&["config", "commit.gpgsign", "false"]).unwrap();
        g.run(&["config", "core.autocrlf", "false"]).unwrap();
        g.commit("Set up the thesis", true).unwrap();
        std::fs::write(root.join("chapters/methods.tex"), "\\chapter{Methods}\n\\label{ch:methods}\nWe train a small transformer.\n").unwrap();
        g.stage(&["chapters/methods.tex".into()]).unwrap();
        std::fs::write(root.join("chapters/results.tex"), "\\chapter{Results}\nAccuracy improves by 3 points.\n").unwrap();
        std::fs::write(root.join("notes.txt"), "ideas\n").unwrap();
        let w = h.state_mut().ws.as_mut().unwrap();
        w.git = crate::git::GitState::new(&root);
        h.get_by_label("Source control").click();
        step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().is_some_and(|w| w.git.change_count() == 3));
        h.get_by_label("chapters/methods.tex").click();
        step_until(&mut h, Duration::from_secs(3), |a| a.ws.as_ref().is_some_and(|w| w.git_ui.diff.is_some()));
        h.state_mut().ws.as_mut().unwrap().git_ui.message = "Describe the method".into();
        step_until(&mut h, Duration::from_millis(300), |_| false);
        save(&mut h, "9-source-control");
    }

    // A tour step.
    let w = h.state_mut().ws.as_mut().unwrap();
    w.tour = Some(crate::tour::Tour { step: 3 });
    w.view = View::Write;
    step_until(&mut h, Duration::from_millis(400), |_| false);
    save(&mut h, "10-tour");
    h.state_mut().ws.as_mut().unwrap().tour = None;
    step_until(&mut h, Duration::from_millis(100), |_| false);

    // Vim mode: block cursor and the mode in the status line.
    h.state_mut().config.vim_mode = true;
    h.get_by_label("Write").click();
    step_until(&mut h, Duration::from_millis(200), |_| false);
    let label = format!("Editor: {}", h.state().ws.as_ref().unwrap().editor.active_doc().unwrap().rel);
    h.get_by_label(&label).click();
    h.run_steps(2);
    h.get_by_label(&label).type_text("ggjjwvee");
    step_until(&mut h, Duration::from_millis(300), |_| false);
    save(&mut h, "11-vim-visual");
    h.key_press(egui::Key::Escape);
    step_until(&mut h, Duration::from_millis(300), |_| false);
    save(&mut h, "12-vim-normal");
    h.state_mut().config.vim_mode = false;
    step_until(&mut h, Duration::from_millis(100), |_| false);

    // Settings > Snippets with the examples.
    {
        let w = h.state_mut().ws.as_mut().unwrap();
        w.editor.snippets = crate::snippets::examples();
        w.view = crate::app::View::Settings;
        w.prefs.tab = crate::settings_view::SettingsTab::Snippets;
    }
    step_until(&mut h, Duration::from_millis(200), |_| false);
    save(&mut h, "14-snippets");
    h.state_mut().ws.as_mut().unwrap().prefs.tab = crate::settings_view::SettingsTab::Help;
    step_until(&mut h, Duration::from_millis(200), |_| false);
    save(&mut h, "15-help");

    // Settings > Shortcuts with one changed command and one waiting for keys.
    h.state_mut().config.keybindings.insert("compile".into(), vec!["Cmd+K".into(), "F5".into()]);
    {
        let w = h.state_mut().ws.as_mut().unwrap();
        w.view = crate::app::View::Settings;
        w.prefs.tab = crate::settings_view::SettingsTab::Shortcuts;
        w.prefs.shortcuts.capture = Some(crate::keymap::Command::FindNext);
    }
    step_until(&mut h, Duration::from_millis(200), |_| false);
    save(&mut h, "13-shortcuts");
    h.state_mut().ws.as_mut().unwrap().prefs.shortcuts.capture = None;
    h.state_mut().config.keybindings.clear();
    step_until(&mut h, Duration::from_millis(100), |_| false);

    // The same screens in light mode.
    h.get_by_label("Light mode").click();
    step_until(&mut h, Duration::from_millis(300), |_| false);
    save(&mut h, "6-settings-light");
    h.get_by_label("Library").click();
    step_until(&mut h, Duration::from_millis(500), |_| false);
    save(&mut h, "7-library-light");
    // A paper kept only for reading, selected.
    let pdf = dir.path().join("graph_neural-networks.pdf");
    std::fs::write(&pdf, b"%PDF-1.4\n%%EOF\n").unwrap();
    h.state_mut().ws.as_mut().unwrap().add_pdfs(std::slice::from_ref(&pdf));
    step_until(&mut h, Duration::from_millis(300), |_| false);
    save(&mut h, "7b-library-not-in-bib-light");
    h.get_by_label("Write").click();
    step_until(&mut h, Duration::from_millis(500), |_| false);
    save(&mut h, "8-write-light");
    // A narrow window: the toolbar's tools scroll instead of hiding under
    // Wrap / Problems / PDF.
    h.set_size(egui::vec2(1000.0, 700.0));
    step_until(&mut h, Duration::from_millis(500), |_| false);
    save(&mut h, "8-write-narrow");
    h.set_size(egui::vec2(800.0, 700.0));
    step_until(&mut h, Duration::from_millis(500), |_| false);
    save(&mut h, "8-write-narrower");
    h.set_size(egui::vec2(1500.0, 950.0));
    step_until(&mut h, Duration::from_millis(300), |_| false);

    // New thesis: cloning from git.
    let mut d = crate::new_thesis::NewThesisDialog::new(&[]);
    d.mode = crate::new_thesis::Mode::Clone;
    d.url = "git@github.com:me/phd-thesis.git".into();
    d.clone_name = "phd-thesis".into();
    h.state_mut().new_dialog = Some(d);
    step_until(&mut h, Duration::from_millis(300), |_| false);
    save(&mut h, "9-new-thesis-clone");
    h.state_mut().new_dialog = None;

    // Settings from the welcome screen, with no thesis open.
    h.state_mut().ws = None;
    h.state_mut().welcome_settings = true;
    h.state_mut().prefs.tab = crate::settings_view::SettingsTab::Help;
    step_until(&mut h, Duration::from_millis(300), |_| false);
    save(&mut h, "9-welcome-settings");
}

#[test]
#[ignore = "needs a GPU; writes target/ui-screenshots/whiteboard-*.png"]
fn whiteboard_screenshots() {
    use crate::whiteboard::{BRect, ItemKind};
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/ui-screenshots");
    std::fs::create_dir_all(&out).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root);
    h.run_steps(3);
    step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().is_some_and(|w| !w.scan.outline.is_empty()));
    h.get_by_label("Whiteboard").click();
    h.run_steps(2);
    {
        let w = h.state_mut().ws.as_mut().unwrap();
        w.board_from_outline();
        let paper = w.library.papers[0].id;
        let b = w.boards.active_mut().unwrap();
        let ellipse = b.add([70, 120, 235], ItemKind::Ellipse { rect: BRect::from_points([60.0, 260.0], [300.0, 380.0]), width: 2.0 });
        let text = b.add(crate::whiteboard_view::INK, ItemKind::Text { pos: [100.0, 300.0], text: "Core argument".into(), size: 22.0 });
        b.add([230, 70, 70], ItemKind::Arrow { from: [300.0, 320.0], to: [420.0, 420.0], width: 2.0 });
        b.add(crate::whiteboard_view::INK, ItemKind::Paper { rect: BRect::from_min_size([420.0, 400.0], [240.0, 116.0]), paper_id: paper });
        b.add([60, 180, 100], ItemKind::Stroke { points: (0..40).map(|i| [700.0 + i as f32 * 6.0, 420.0 + (i as f32 * 0.4).sin() * 20.0]).collect(), width: 4.0 });
        b.add([160, 90, 220], ItemKind::Rect { rect: BRect::from_points([690.0, 380.0], [960.0, 470.0]), width: 2.0 });
        // Two items selected: one box with eight resize handles.
        w.board_ui.selected = vec![ellipse, text];
    }
    step_until(&mut h, Duration::from_millis(300), |_| false);
    h.render().unwrap().save(out.join("whiteboard-dark.png")).unwrap();
    h.get_by_label("Light mode").click();
    step_until(&mut h, Duration::from_millis(300), |_| false);
    h.render().unwrap().save(out.join("whiteboard-light.png")).unwrap();
}

#[test]
#[ignore = "needs a GPU; writes target/ui-screenshots/indent-guides-*.png"]
fn indent_guides_screenshots() {
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/ui-screenshots");
    std::fs::create_dir_all(&out).unwrap();
    for (name, theme) in [("dark", crate::theme::ThemeChoice::Dark), ("light", crate::theme::ThemeChoice::Light)] {
        let dir = tempfile::tempdir().unwrap();
        let root = demo_workspace(dir.path());
        std::fs::write(
            root.join("notes.tex"),
            "\\section{Results}\n\\begin{itemize}\n  \\item The first finding, which is long enough to wrap onto a second row on screen so the guides stop there.\n  \\item A nested list:\n  \\begin{enumerate}\n    \\item one\n\n    \\item two\n    \\begin{equation}\n      E = mc^2\n    \\end{equation}\n  \\end{enumerate}\n\\end{itemize}\n",
        )
        .unwrap();
        let mut h = harness_with_theme(dir.path(), root, theme);
        h.run_steps(3);
        let root = h.state().ws.as_ref().unwrap().ws.root.clone();
        h.state_mut().ws.as_mut().unwrap().open_file(&root.join("notes.tex"), None);
        h.run_steps(3);
        h.render().unwrap().save(out.join(format!("indent-guides-{name}.png"))).unwrap();
    }
}

#[test]
#[ignore = "needs a GPU; writes target/ui-screenshots/ask-ai-*.png"]
fn ask_ai_screenshots() {
    use crate::assistant::{Attachment, Message, Role};
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/ui-screenshots");
    std::fs::create_dir_all(&out).unwrap();
    for (name, theme) in [("dark", crate::theme::ThemeChoice::Dark), ("light", crate::theme::ThemeChoice::Light)] {
        let dir = tempfile::tempdir().unwrap();
        let root = demo_workspace(dir.path());
        let config = crate::config::AppConfig {
            theme,
            tour_seen: true,
            ai: crate::ai::AiSettings { api_key: "sk-or-v1-test".into(), model: "openrouter/free".into(), ..Default::default() },
            ..Default::default()
        };
        let mut h = harness_with(dir.path(), root, config);
        h.run_steps(3);
        let w = h.state_mut().ws.as_mut().unwrap();
        w.set_assistant_shown(true);
        w.assistant.messages = vec![
            Message {
                role: Role::User,
                text: "Is this sentence correct?".into(),
                attachments: vec![Attachment { label: "chapters/introduction.tex, line 3 (selected)".into(), text: "Transformers \\citep{vaswani2017attention} changed NLP.".into() }],
                model: None,
            },
            Message {
                role: Role::Assistant,
                text: "Almost. \"changed NLP\" reads better as \"have changed natural language processing\":\n```latex\nTransformers \\citep{vaswani2017attention} have changed natural language processing.\n```\n- Present perfect: the change still matters.\n- Spell out NLP the first time.".into(),
                attachments: Vec::new(),
                model: Some("google/gemma-4-31b-it:free".into()),
            },
        ];
        w.assistant.input = "And how do I add a footnote?".into();
        h.run_steps(4);
        h.render().unwrap().save(out.join(format!("ask-ai-{name}.png"))).unwrap();

        // Two passages added for the next question.
        let w = h.state_mut().ws.as_mut().unwrap();
        for (label, text) in [("chapters/intro.tex, lines 3–5", "Their are two results."), ("chapters/methods.tex (whole file)", "\\chapter{Methods}\n\\begin{tabular}{ll}")] {
            w.assistant.pin(crate::assistant::Attachment { label: label.into(), text: text.into() });
        }
        w.assistant.pin(crate::assistant::Attachment { label: "chapters/results.tex (whole file)".into(), text: "The results. ".repeat(2000) });
        w.assistant.input = "Are these consistent?".into();
        // A change the chatbot made, shown in the editor.
        w.editor.replace_passage("\\title{Learning Things Offline}", "\\title{Learning Without a Network}");
        h.run_steps(10);
        h.render().unwrap().save(out.join(format!("ask-ai-added-{name}.png"))).unwrap();
        h.state_mut().ws.as_mut().unwrap().assistant.pinned.clear();

        // A key the provider refused.
        let w = h.state_mut().ws.as_mut().unwrap();
        w.assistant.input.clear();
        w.assistant.error = Some("OpenRouter didn't accept the API key. Check it in Settings > AI.\n• This looks like a key from Groq (gsk_…), but OpenRouter is chosen. Choose Groq as the provider, or paste a key from OpenRouter (sk-or-v1-…).\n• Check at openrouter.ai/settings/keys that the key still exists: a deleted or regenerated key stops working at once.\n\nDetails: OpenRouter answered with error 401: “User not found.”".into());
        h.run_steps(4);
        h.render().unwrap().save(out.join(format!("ask-ai-error-{name}.png"))).unwrap();
        h.state_mut().ws.as_mut().unwrap().assistant.error = None;

        // Settings > AI with Groq chosen.
        h.state_mut().config.ai.provider = crate::ai::Provider::Groq;
        let w = h.state_mut().ws.as_mut().unwrap();
        w.view = View::Settings;
        w.prefs.tab = crate::settings_view::SettingsTab::Ai;
        h.run_steps(4);
        h.render().unwrap().save(out.join(format!("settings-ai-groq-{name}.png"))).unwrap();
    }
}

#[test]
#[ignore = "needs a GPU; writes target/ui-screenshots/library-swipe-*.png"]
fn library_swipe_screenshots() {
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/ui-screenshots");
    std::fs::create_dir_all(&out).unwrap();
    for (name, theme) in [("dark", crate::theme::ThemeChoice::Dark), ("light", crate::theme::ThemeChoice::Light)] {
        let dir = tempfile::tempdir().unwrap();
        let root = demo_workspace(dir.path());
        let mut h = harness_with_theme(dir.path(), root, theme);
        h.run_steps(3);
        h.get_by_label("Library").click();
        h.run_steps(3);
        let id = h.state().ws.as_ref().unwrap().library.papers.iter().find(|p| p.entry.key == "lecun2015deep").unwrap().id;
        h.state_mut().ws.as_mut().unwrap().lib_ui.swipe.open = Some(id);
        h.run_steps(10);
        h.render().unwrap().save(out.join(format!("library-swipe-{name}.png"))).unwrap();
    }
}
