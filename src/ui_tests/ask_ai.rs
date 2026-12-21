//! The chatbot and the AI overview, with a fake model answering.

use super::*;

/// The AI overview button only works with a key and a PDF, and only once.
/// No request is sent: the button is never pressed.
#[test]
fn ai_overview_button_states() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let with_pdf = Library::load(&Workspace::open(&root).unwrap().library_path()).unwrap().papers.iter().any(|p| p.pdf.is_some());
    let config = crate::config::AppConfig {
        theme: crate::theme::ThemeChoice::Dark,
        tour_seen: true,
        ai: crate::ai::AiSettings { api_key: "sk-or-v1-test".into(), model: "openrouter/free".into(), ..Default::default() },
        ..Default::default()
    };
    let mut h = harness_with(dir.path(), root, config);
    h.run_steps(3);
    h.get_by_label("Library").click();
    h.run_steps(2);
    let ids: Vec<(u64, bool)> = h.state().ws.as_ref().unwrap().library.papers.iter().map(|p| (p.id, p.pdf.is_some())).collect();
    let select = |h: &mut Harness<'static, ThesisApp>, id: u64| {
        h.state_mut().ws.as_mut().unwrap().lib_ui.selected = Some(id);
        h.run_steps(2);
    };

    // No PDF attached: disabled.
    let (no_pdf, _) = *ids.iter().find(|(_, pdf)| !pdf).unwrap();
    select(&mut h, no_pdf);
    assert!(h.get_by_label("Write with AI").accesskit_node().is_disabled());

    if with_pdf {
        let (id, _) = *ids.iter().find(|(_, pdf)| *pdf).unwrap();
        select(&mut h, id);
        assert!(!h.get_by_label("Write with AI").accesskit_node().is_disabled(), "PDF and key: enabled");

        // Without a key: disabled.
        if std::env::var(crate::ai::KEY_ENV).is_err() {
            h.state_mut().config.ai.api_key.clear();
            h.run_steps(2);
            assert!(h.get_by_label("Write with AI").accesskit_node().is_disabled(), "no key: disabled");
            h.state_mut().config.ai.api_key = "sk-or-v1-test".into();
        }

        // Already written: disabled, and the saved text is shown.
        let w = h.state_mut().ws.as_mut().unwrap();
        w.library.get_mut(id).unwrap().ai_overview =
            Some(crate::library::AiOverview { text: "Gist: Attention replaces recurrence.".into(), model: "google/gemma-4-31b-it:free".into(), created: 1_700_000_000 });
        h.run_steps(2);
        assert!(h.get_by_label("Write with AI").accesskit_node().is_disabled(), "already written: disabled");
        h.get_by_label("Gist: Attention replaces recurrence.");
        h.get_by_label_contains("Written by google/gemma-4-31b-it:free");
    }
}

/// Ask AI: select a sentence, ask about it, insert the corrected text.
#[test]
fn ask_ai_about_the_selection_and_insert_the_answer() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    std::fs::write(root.join("notes.tex"), "Intro.\nTheir are two results.\nEnd.\n").unwrap();
    let config = crate::config::AppConfig {
        tour_seen: true,
        ai: crate::ai::AiSettings { api_key: "sk-or-v1-test".into(), model: "openrouter/free".into(), ..Default::default() },
        ..Default::default()
    };
    let mut h = harness_with(dir.path(), root, config);
    h.run_steps(3);
    let root = h.state().ws.as_ref().unwrap().ws.root.clone();
    h.state_mut().ws.as_mut().unwrap().open_file(&root.join("notes.tex"), None);
    h.state_mut().ws.as_mut().unwrap().assistant.ask = fake_ask;
    h.run_steps(2);
    h.get_by_label("Editor: notes.tex").click();
    h.run_steps(2);
    let sentence = "Intro.\n".len().."Intro.\nTheir are two results.".len();
    h.state_mut().ws.as_mut().unwrap().editor.active_doc_mut().unwrap().select(sentence.clone());
    h.run_steps(3);
    assert_eq!(h.state().ws.as_ref().unwrap().editor.active_doc().unwrap().selection, sentence);

    h.get_by_label("Chatbot").click();
    h.run_steps(3);
    assert!(h.state().ws.as_ref().unwrap().show_assistant);
    h.get_by_label("Include notes.tex, line 2 (selected)");
    for c in "Fix the grammar".chars() {
        h.event(egui::Event::Text(c.to_string()));
        h.step();
    }
    h.key_press(egui::Key::Enter);
    let answered = step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().is_some_and(|w| !w.assistant.busy()));
    let w = h.state().ws.as_ref().unwrap();
    assert!(answered && w.assistant.error.is_none(), "answered: {:?}", w.assistant.error);
    assert_eq!(w.assistant.messages.len(), 2);
    assert!(w.assistant.input.is_empty(), "the box is emptied for the next question");
    h.run_steps(2);
    // The answer shows what it changes in the sentence sent, word by word.
    h.get_by_label("Proposed change");
    h.get_by_label("TheirThere are two results.");
    h.get_by_label("Result").click();
    h.run_steps(2);
    h.get_by_label("There are two results.");
    // Apply finds the sentence even when the cursor has moved on.
    h.state_mut().ws.as_mut().unwrap().editor.active_doc_mut().unwrap().select(0..0);
    h.run_steps(3);
    h.get_by_label("Apply change").click();
    h.run_steps(2);
    assert_eq!(editor_text(&h), "Intro.\nThere are two results.\nEnd.\n", "the correction replaced the sentence it rewrites");
    // The editor shows the change, to keep or undo.
    h.get_by_label_contains("Chatbot change");
    h.get_by_label("Undo").click();
    h.run_steps(2);
    assert_eq!(editor_text(&h), "Intro.\nTheir are two results.\nEnd.\n", "undone");
    assert!(h.state().ws.as_ref().unwrap().editor.active_doc().unwrap().review.is_none());

    h.get_by_label("New chat").click();
    h.run_steps(2);
    let w = h.state().ws.as_ref().unwrap();
    assert!(w.assistant.messages.is_empty());
    assert_eq!(w.assistant.past.len(), 1, "kept in History");
    let saved = std::fs::read_to_string(w.ws.meta_dir().join("chats.json")).unwrap();
    assert!(saved.contains("Fix the grammar"), "kept in the project");

    // One click on the selection: no typing.
    h.state_mut().ws.as_mut().unwrap().editor.active_doc_mut().unwrap().select(sentence.clone());
    h.run_steps(3);
    h.get_by_label("Fix grammar").click();
    let answered = step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().is_some_and(|w| !w.assistant.busy() && w.assistant.messages.len() == 2));
    assert!(answered, "asked at once: {:?}", h.state().ws.as_ref().unwrap().assistant.error);
}

/// Whole files go to Ask AI from the Files menu, the editor's menu and the
/// panel's "+ Add file", with unsaved changes; long ones are cut.
#[test]
fn whole_files_can_be_added_to_ask_ai() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    std::fs::write(root.join("notes.tex"), "Saved line.\n").unwrap();
    std::fs::write(root.join("long.tex"), "word ".repeat(10_000)).unwrap();
    let ai = crate::ai::AiSettings { api_key: "sk-or-v1-test".into(), ..Default::default() };
    let mut h = harness_with(dir.path(), root, crate::config::AppConfig { tour_seen: true, ai, ..Default::default() });
    h.run_steps(3);
    let root = h.state().ws.as_ref().unwrap().ws.root.clone();
    {
        let w = h.state_mut().ws.as_mut().unwrap();
        w.refresh_tree();
        w.open_file(&root.join("notes.tex"), None);
        // Not saved yet: Ask AI still gets it.
        w.editor.active_doc_mut().unwrap().text.push_str("Unsaved line.\n");
    }
    h.run_steps(2);
    let pinned = |h: &Harness<'static, ThesisApp>| h.state().ws.as_ref().unwrap().assistant.pinned.iter().map(|a| a.label.clone()).collect::<Vec<_>>();

    // Files: right-click a file.
    h.query_all_by_label("introduction.tex").next().expect("in Files").click_secondary();
    h.run_steps(2);
    h.get_by_label("Add to Chatbot").click();
    h.run_steps(3);
    assert!(h.state().ws.as_ref().unwrap().show_assistant, "Ask AI opens");
    assert_eq!(pinned(&h), vec!["chapters/introduction.tex (whole file)"]);
    let intro = &h.state().ws.as_ref().unwrap().assistant.pinned[0].text;
    assert!(intro.starts_with("\\chapter{Introduction}") && intro.contains("\\section{Contributions}"), "all of it");

    // The editor: right-click.
    h.get_by_label("Editor: notes.tex").click_secondary();
    h.run_steps(2);
    h.get_by_label("Add whole file to Chatbot").click();
    h.run_steps(3);
    assert_eq!(pinned(&h)[1], "notes.tex (whole file)");
    assert_eq!(h.state().ws.as_ref().unwrap().assistant.pinned[1].text, "Saved line.\nUnsaved line.\n", "with what isn't saved");

    // The panel's menu: the open file first, then the others.
    h.get_by_label_contains("+ Add file").click();
    h.run_steps(2);
    h.get_by_label("notes.tex (open)");
    // (Files on the left lists it too; the menu is on the right.)
    h.get_all_by_label("long.tex").max_by(|a, b| a.rect().left().total_cmp(&b.rect().left())).unwrap().click();
    h.run_steps(3);
    assert_eq!(pinned(&h)[2], "long.tex (first 24,000 of 50,000 characters)", "a long file is cut");
    // The same file only once.
    h.state_mut().ws.as_mut().unwrap().add_file_to_assistant("notes.tex");
    h.run_steps(2);
    assert_eq!(pinned(&h).len(), 3);
    // Not a text file: nothing added.
    h.state_mut().ws.as_mut().unwrap().add_file_to_assistant("figures/plot.png");
    assert_eq!(pinned(&h).len(), 3);
}

/// Like VS Code's "Add selection to chat": ⌘L, the editor's menu and the
/// panel's button add passages; × takes one away; Send sends just those.
#[test]
fn passages_can_be_added_to_ask_ai() {
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let text = "First point.\nSecond point.\nThird point.\n";
    std::fs::write(root.join("notes.tex"), text).unwrap();
    let config = crate::config::AppConfig {
        tour_seen: true,
        ai: crate::ai::AiSettings { api_key: "sk-or-v1-test".into(), model: "openrouter/free".into(), ..Default::default() },
        ..Default::default()
    };
    let mut h = harness_with(dir.path(), root, config);
    h.run_steps(3);
    let root = h.state().ws.as_ref().unwrap().ws.root.clone();
    h.state_mut().ws.as_mut().unwrap().open_file(&root.join("notes.tex"), None);
    h.state_mut().ws.as_mut().unwrap().assistant.ask = fake_ask_added;
    h.run_steps(2);
    h.get_by_label("Editor: notes.tex").click();
    h.run_steps(2);
    let select = |h: &mut Harness<'static, ThesisApp>, part: &str| {
        let start = text.find(part).unwrap();
        h.state_mut().ws.as_mut().unwrap().editor.active_doc_mut().unwrap().select(start..start + part.len());
        h.run_steps(3);
    };
    let pinned = |h: &Harness<'static, ThesisApp>| h.state().ws.as_ref().unwrap().assistant.pinned.iter().map(|a| a.label.clone()).collect::<Vec<_>>();

    // ⌘L with nothing selected only says so.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::L);
    h.run_steps(2);
    assert!(pinned(&h).is_empty() && !h.state().ws.as_ref().unwrap().show_assistant);

    select(&mut h, "First point.");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::L);
    h.run_steps(3);
    assert!(h.state().ws.as_ref().unwrap().show_assistant, "⌘L opens Ask AI");
    assert_eq!(pinned(&h), vec!["notes.tex, line 1"]);

    // The editor's right-click menu; the right-click keeps the selection.
    select(&mut h, "Second point.");
    h.get_by_label("Editor: notes.tex").click_secondary();
    h.run_steps(2);
    h.get_by_label_contains("Add to Chatbot").click();
    h.run_steps(3);
    assert_eq!(pinned(&h), vec!["notes.tex, line 1", "notes.tex, line 2"]);

    // The panel's button, then × on the second passage.
    select(&mut h, "Third point.");
    h.get_by_label("+ Add selection").click();
    h.run_steps(10);
    assert_eq!(pinned(&h), vec!["notes.tex, line 1", "notes.tex, line 2", "notes.tex, line 3"]);
    assert!(h.query_by_label_contains("(selected)").is_none(), "the automatic passage gives way");
    // The passages' × are in the question area at the bottom (the tabs' and
    // the panel's are at the top).
    {
        let mut crosses: Vec<_> = h.get_all_by_label("×").filter(|n| n.rect().top() > 400.0).collect();
        crosses.sort_by(|a, b| a.rect().top().total_cmp(&b.rect().top()));
        assert_eq!(crosses.len(), 3, "one × per passage");
        crosses[1].click();
    }
    h.run_steps(2);
    assert_eq!(pinned(&h), vec!["notes.tex, line 1", "notes.tex, line 3"]);

    h.state_mut().ws.as_mut().unwrap().assistant.focus_input = true;
    h.run_steps(2);
    for c in "Are these clear?".chars() {
        h.event(egui::Event::Text(c.to_string()));
        h.step();
    }
    h.key_press(egui::Key::Enter);
    let done = step_until(&mut h, Duration::from_secs(5), |a| a.ws.as_ref().is_some_and(|w| !w.assistant.busy()));
    let w = h.state().ws.as_ref().unwrap();
    assert!(done && w.assistant.error.is_none(), "sent just the added passages: {:?}", w.assistant.error);
    assert!(w.assistant.pinned.is_empty(), "used up by the question");
    let sent: Vec<&str> = w.assistant.messages[0].attachments.iter().map(|a| a.label.as_str()).collect();
    assert_eq!(sent, vec!["notes.tex, line 1", "notes.tex, line 3"]);
}

/// Without an API key, Ask AI says where to add one.
#[test]
fn ask_ai_without_a_key_points_to_settings() {
    if std::env::var(crate::ai::KEY_ENV).is_ok() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = demo_workspace(dir.path());
    let mut h = harness(dir.path(), root);
    h.run_steps(3);
    h.key_press_modifiers(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::A);
    h.run_steps(2);
    assert!(h.state().ws.as_ref().unwrap().show_assistant, "the shortcut opens it");
    h.get_by_label("Open Settings > AI").click();
    h.run_steps(2);
    let w = h.state().ws.as_ref().unwrap();
    assert_eq!(w.view, View::Settings);
    assert_eq!(w.prefs.tab, crate::settings_view::SettingsTab::Ai);
}
