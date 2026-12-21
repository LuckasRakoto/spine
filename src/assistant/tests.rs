use super::*;
use super::proposal::*;

fn user(text: &str, attachments: Vec<Attachment>) -> Message {
    Message { role: Role::User, text: text.into(), attachments, model: None }
}

fn answer(text: &str) -> Message {
    Message { role: Role::Assistant, text: text.into(), attachments: Vec::new(), model: Some("m".into()) }
}

fn att(label: &str, text: &str) -> Attachment {
    Attachment { label: label.into(), text: text.into() }
}

#[test]
fn request_sends_the_chat_with_its_attachments() {
    let chat = vec![user("Is this correct?", vec![att("intro.tex, line 3 (selected)", "Their are two.")])];
    let r = request("openrouter/free", &chat, "");
    assert_eq!(r["model"], "openrouter/free");
    let msgs = r["messages"].as_array().unwrap();
    assert_eq!(msgs[0]["role"], "system");
    assert_eq!(msgs[1]["role"], "user");
    assert_eq!(msgs[1]["content"], "Is this correct?\n\nintro.tex, line 3 (selected):\n<<<\nTheir are two.\n>>>");
}

#[test]
fn old_attachments_are_only_named_and_long_chats_trimmed() {
    let mut chat = vec![user("q1", vec![att("a.tex, line 1 (selected)", "OLD")]), answer("a1")];
    chat.push(user("q2", vec![att("b.tex, line 2 (selected)", "MIDDLE")]));
    chat.push(answer("a2"));
    chat.push(user("q3", vec![att("c.tex, line 3 (selected)", "NEW")]));
    let body = request("m", &chat, "").to_string();
    assert!(!body.contains("OLD") && body.contains("Attached then: a.tex, line 1 (selected)."));
    assert!(body.contains("MIDDLE") && body.contains("NEW"), "the latest two are sent");

    let long: Vec<Message> = (0..40).map(|i| if i % 2 == 0 { user(&format!("q{i}"), vec![]) } else { answer(&format!("a{i}")) }).collect();
    let r = request("m", &long[..39], "");
    let msgs = r["messages"].as_array().unwrap();
    assert!(msgs.len() <= MAX_HISTORY + 1);
    assert_eq!(msgs[1]["role"], "user", "the history starts with a question");
    assert_eq!(msgs.last().unwrap()["content"], "q38");
}

#[test]
fn attaches_the_selection_or_the_lines_around_the_cursor() {
    let text: String = (1..=40).map(|i| format!("line {i}\n")).collect();
    let sel_start = text.find("line 3\n").unwrap();
    let sel_end = text.find("line 5\n").unwrap() + "line 5".len();
    let a = text_attachment("intro.tex", &text, sel_start..sel_end).unwrap();
    assert_eq!(a.label, "intro.tex, lines 3–5 (selected)");
    assert_eq!(a.text, "line 3\nline 4\nline 5");

    let cursor = text.find("line 20\n").unwrap();
    let a = text_attachment("intro.tex", &text, cursor..cursor).unwrap();
    assert_eq!(a.label, "intro.tex, lines 10–30 (around the cursor, on line 20)");
    assert!(a.text.starts_with("line 10\n") && a.text.ends_with("line 30"));

    let a = text_attachment("x.tex", "only\n", 0..0).unwrap();
    assert_eq!(a.label, "x.tex, line 1 (around the cursor, on line 1)");
    assert!(text_attachment("x.tex", "\n  \n", 0..0).is_none(), "nothing to send");
    let big = "é".repeat(MAX_ATTACHED_CHARS);
    assert!(text_attachment("x.tex", &big, 0..big.len()).unwrap().text.ends_with('…'), "cut at a character");
}

#[test]
fn whole_files_are_attached_up_to_a_limit() {
    assert!(file_attachment("a.tex", " \n ").is_none(), "empty file");
    let small = file_attachment("chapters/a.tex", "One.\nTwo.\n").unwrap();
    assert_eq!((small.label.as_str(), small.text.as_str()), ("chapters/a.tex (whole file)", "One.\nTwo.\n"));
    let big: String = "é".repeat(MAX_FILE_CHARS + 1234);
    let cut = file_attachment("b.tex", &big).unwrap();
    assert_eq!(cut.label, format!("b.tex (first 24,000 of {} characters)", "25,234"));
    assert_eq!(cut.text.chars().count(), MAX_FILE_CHARS + 1, "cut at a character, with …");
    assert!(cut.text.ends_with('…'));
}

#[test]
fn added_passages_replace_the_automatic_one_and_are_used_once() {
    let text = "One.\nTwo.\nThree.\n";
    assert!(selection_attachment("a.tex", text, 3..3).is_none(), "nothing selected");
    let two = selection_attachment("a.tex", text, 5..9).unwrap();
    assert_eq!((two.label.as_str(), two.text.as_str()), ("a.tex, line 2", "Two."));
    let both = selection_attachment("a.tex", text, 0..9).unwrap();
    assert_eq!(both.label, "a.tex, lines 1–2");

    let mut ai = Assistant::default();
    let auto = || Some(att("a.tex, line 1 (selected)", "One."));
    let errors = || Some(att("the error of the last compile", "x"));
    assert_eq!(ai.take_attachments(auto(), errors()), vec![auto().unwrap(), errors().unwrap()], "nothing added: the automatic one");
    assert!(ai.pin(two.clone()) && ai.pin(both.clone()));
    assert!(!ai.pin(two.clone()), "the same passage only once");
    assert_eq!(ai.take_attachments(auto(), None), vec![two, both], "only what was added");
    assert!(ai.pinned.is_empty(), "used up");
    ai.attach_text = false;
    assert!(ai.take_attachments(auto(), None).is_empty());
}

#[test]
fn attaches_compile_errors_only() {
    let d = |severity, file: Option<&str>, line, message: &str| Diagnostic { severity, file: file.map(Into::into), line, message: message.into() };
    assert!(errors_attachment(&[d(Severity::Warning, None, None, "Overfull \\hbox")]).is_none());
    let a = errors_attachment(&[d(Severity::Error, Some("./ch/intro.tex"), Some(4), "Undefined control sequence."), d(Severity::Warning, None, None, "w")]).unwrap();
    assert_eq!(a.label, "the error of the last compile");
    assert_eq!(a.text, "./ch/intro.tex:4: Undefined control sequence.");
}

#[test]
fn rewrites_are_compared_word_by_word() {
    use Change::*;
    assert_eq!(
        word_diff("Their are two result.", "There are two results."),
        vec![(Removed, "Their".into()), (Added, "There".into()), (Same, " are two ".into()), (Removed, "result".into()), (Added, "results".into()), (Same, ".".into())]
    );
    assert_eq!(word_diff("same", "same"), vec![(Same, "same".into())]);
    assert_eq!(word_diff("", "new"), vec![(Added, "new".into())]);
    assert_eq!(word_diff("\\emph{a}", "\\textbf{a}"), vec![(Same, "\\".into()), (Removed, "emph".into()), (Added, "textbf".into()), (Same, "{a}".into())]);

    let sent = [att("the error of the last compile", "Undefined control sequence."), att("a.tex, line 2 (selected)", "Their are two results.\n")];
    let p = proposal(&sent, "There are two results.").unwrap();
    assert_eq!(p.original, "Their are two results.", "compared with the passage it rewrites");
    assert!(p.diff.contains(&(Added, "There".into())));
    assert!(proposal(&sent, "\\begin{figure}\n\\centering\n\\end{figure}").is_none(), "new code isn't a rewrite");
    assert!(proposal(&sent, "Their are two results.").is_none(), "nothing changed");
    assert!(proposal(&[att("a.tex (first 24,000 of 30,000 characters)", "Their are two results…")], "There are two results.").is_none(), "cut passages aren't compared");
}

#[test]
fn each_change_can_be_kept_or_left_out() {
    let p = proposal(&[att("a.tex, line 1 (selected)", "Their are two result.")], "There are two results.").unwrap();
    assert_eq!(p.hunks().len(), 2);
    assert_eq!(p.apply(&[]), "There are two results.", "all kept");
    assert_eq!(p.apply(&[true, false]), "There are two result.");
    assert_eq!(p.apply(&[false, false]), "Their are two result.");
}

#[test]
fn quick_actions_lines_and_papers() {
    assert!(QuickAction::Grammar.question().contains("one code block"));
    assert_eq!(QuickAction::Translate("French").label(), "Translate into French");
    let text = "a\nb\nc\nd\n";
    let a = lines_attachment("x.tex", text, 2, 3, "around the error").unwrap();
    assert_eq!((a.label.as_str(), a.text.as_str()), ("x.tex, lines 2–3 (around the error)", "b\nc"));
    assert_eq!(lines_attachment("x.tex", text, 0, 99, "e").unwrap().text, "a\nb\nc\nd", "clamped to the file");

    let mut entry = crate::bibtex::BibEntry { key: "vaswani2017".into(), ..Default::default() };
    entry.set("title", "Attention Is All You Need");
    entry.set("author", "Vaswani, Ashish and Shazeer, Noam");
    entry.set("year", "2017");
    let mut lib = crate::library::Library::default();
    let id = lib.add(entry);
    let mut paper = lib.get(id).unwrap().clone();
    paper.notes = "Key paper for chapter 2.".into();
    let a = paper_attachment(&paper, None);
    assert!(a.label.starts_with("paper vaswani2017"));
    assert!(a.text.contains("Citation key: vaswani2017") && a.text.contains("notes: Key paper"));
    assert_eq!(library_context(std::slice::from_ref(&paper)), "vaswani2017: Vaswani, Ashish, 2017, Attention Is All You Need");
    let r = request("m", &[user("Which paper?", vec![])], &library_context(&[paper]));
    assert!(r["messages"][0]["content"].as_str().unwrap().ends_with("vaswani2017: Vaswani, Ashish, 2017, Attention Is All You Need"));
}

#[test]
fn request_size_is_estimated() {
    let small = request_tokens(&[], "", "Hi", &[]);
    let big = request_tokens(&[], "", "Hi", &[att("a.tex (whole file)", &"word ".repeat(8000))]);
    assert!(small < 500 && big > 10_000 && big < 11_000, "{small} {big}");
    assert_eq!(attachment_tokens(&att("x", "abcdefg")), 2);
    assert_eq!((short_count(950), short_count(3200), short_count(12000)), ("950".into(), "3.2k".into(), "12k".into()));
}

#[test]
fn chats_are_kept_and_reopened() {
    let mut ai = Assistant { messages: vec![user("First question\nmore", vec![]), answer("a")], ..Default::default() };
    ai.new_chat();
    assert!(ai.messages.is_empty() && ai.chats_changed);
    assert_eq!(ai.past[0].title, "First question");
    ai.messages = vec![user("Second", vec![])];
    ai.open_past(0);
    assert_eq!(ai.messages[0].text, "First question\nmore");
    assert_eq!(ai.past.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(), vec!["Second"], "the current one is put aside");
    ai.new_chat();
    ai.new_chat();
    assert_eq!(ai.past.len(), 2, "an empty chat isn't kept");
    let json = serde_json::to_string(&ai.file()).unwrap();
    let back: ChatFile = serde_json::from_str(&json).unwrap();
    assert_eq!(back, ai.file());
    let old: ChatFile = serde_json::from_str("{}").unwrap();
    assert!(old.current.is_empty());
}

#[test]
fn stopping_keeps_what_has_arrived() {
    fn slow(_: &crate::ai::Access, _: &Value, on_text: &mut dyn FnMut(&str) -> bool) -> Result<(String, String), String> {
        on_text("<think>hmm</think>Half an ");
        on_text("answer");
        while on_text("") {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        Err("Stopped.".into())
    }
    let ctx = egui::Context::default();
    let mut ai = Assistant { ask: slow, ..Default::default() };
    let access = crate::ai::Access { provider: crate::ai::Provider::OpenRouter, key: "sk-or-v1-x".into(), from_env: false };
    ai.send(&ctx, access, "m", "Hi", Vec::new());
    let start = std::time::Instant::now();
    while ai.streamed() != "Half an answer" && start.elapsed().as_secs() < 5 {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(ai.streamed(), "Half an answer", "shown as it comes, without the thinking");
    ai.cancel();
    assert!(!ai.busy());
    assert_eq!(ai.messages.last().map(|m| (m.text.as_str(), m.model.as_deref())), Some(("Half an answer", Some("m, stopped"))));
}

#[test]
fn answers_split_into_prose_and_code() {
    let ans = "## Fix\nUse **booktabs**:\n\n\n```latex\n\\toprule\n  a & b \\\\\n```\nThen:\n- one\n  * two\n```\nunfinished";
    assert_eq!(
        pieces(ans),
        vec![
            Piece::Text("Fix\nUse booktabs:".into()),
            Piece::Code("\\toprule\n  a & b \\\\".into()),
            Piece::Text("Then:\n• one\n  • two".into()),
            Piece::Code("unfinished".into()),
        ]
    );
    assert_eq!(pieces("Just text."), vec![Piece::Text("Just text.".into())]);
}
