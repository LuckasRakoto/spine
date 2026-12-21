use super::*;
use super::{chat::*, http::*, models::*, pdf_text::*};

#[test]
fn settings_default_to_the_free_router() {
    let s = AiSettings::default();
    assert_eq!(s.model(), DEFAULT_MODEL);
    let s = AiSettings { api_key: "  sk-or-v1-abc  ".into(), model: "  ".into(), ..Default::default() };
    assert_eq!(s.key().as_deref(), Some("sk-or-v1-abc"));
    assert_eq!(s.model(), DEFAULT_MODEL);
    // Old preference files without the section still load.
    let cfg: crate::config::AppConfig = serde_json::from_str("{}").unwrap();
    assert_eq!(cfg.ai, AiSettings::default());
}

#[test]
fn each_provider_keeps_its_own_key_and_model() {
    // A file from before Groq: OpenRouter, as it was.
    let old: AiSettings = serde_json::from_str(r#"{"api_key":"sk-or-v1-abc","model":"z-ai/glm-5.3:free"}"#).unwrap();
    assert_eq!(old.provider, Provider::OpenRouter);
    assert_eq!((old.key().as_deref(), old.model()), (Some("sk-or-v1-abc"), "z-ai/glm-5.3:free"));
    let mut s = AiSettings { groq_key: "gsk_123".into(), ..old };
    s.provider = Provider::Groq;
    assert_eq!(s.access(), Some(Access { provider: Provider::Groq, key: "gsk_123".into(), from_env: false }));
    assert_eq!(s.model(), GROQ_DEFAULT_MODEL);
    assert_eq!(s.key_for(Provider::OpenRouter).as_deref(), Some("sk-or-v1-abc"), "switching loses nothing");
    assert_eq!(serde_json::to_value(&s).unwrap()["provider"], "groq");
}

#[test]
fn requests_are_adjusted_for_groq() {
    let body = |model: &str| json!({"model": model, "messages": [], "max_tokens": 100, "reasoning": {"effort": "low", "exclude": true}});
    assert_eq!(adapt_request(Provider::OpenRouter, body("m")), body("m"), "OpenRouter's own format");
    let llama = adapt_request(Provider::Groq, body(GROQ_DEFAULT_MODEL));
    assert_eq!(llama, json!({"model": GROQ_DEFAULT_MODEL, "messages": [], "max_completion_tokens": 100}), "no reasoning fields for a model without reasoning");
    let oss = adapt_request(Provider::Groq, body("openai/gpt-oss-120b"));
    assert_eq!((oss["reasoning_effort"].as_str(), oss["include_reasoning"].as_bool()), (Some("low"), Some(false)));
    assert!(oss.get("reasoning_format").is_none(), "gpt-oss doesn't take it");
    assert_eq!(adapt_request(Provider::Groq, body("qwen/qwen3.8-27b"))["reasoning_format"], "hidden");
    // Thinking a model leaves in the answer is dropped.
    assert_eq!(without_thinking("<think>hmm</think>\nAnswer."), "\nAnswer.");
    assert_eq!(without_thinking("Answer."), "Answer.");
}

#[test]
fn groq_errors_and_models() {
    let g = Provider::Groq;
    let e = parse_reply(g, 401, r#"{"error":{"message":"Invalid API Key","type":"invalid_request_error"}}"#).unwrap_err();
    assert!(e.starts_with("Groq didn't accept the API key") && e.contains("Invalid API Key"), "status code without an error code: {e}");
    assert!(parse_reply(g, 429, r#"{"error":{"message":"Rate limit reached"}}"#).unwrap_err().contains("console.groq.com/settings/limits"));
    assert!(parse_reply(g, 413, "{}").unwrap_err().contains("too much text"));
    assert!(parse_reply(g, 500, "<html>").unwrap_err().starts_with("Groq had a problem on its side (error 500)"));
    let v = json!({"object": "list", "data": [
        {"id": "openai/gpt-oss-120b", "active": true}, {"id": "whisper-large-v3"}, {"id": "llama-3.3-70b-versatile"},
        {"id": "meta-llama/llama-prompt-guard-2-86m"}, {"id": "old-model", "active": false}, {"id": "canopylabs/orpheus-v1-english"}]});
    assert_eq!(groq_models(&v), vec!["llama-3.3-70b-versatile", "openai/gpt-oss-120b"]);
    assert_eq!(Provider::Groq.max_paper_chars(), GROQ_MAX_PAPER_CHARS);
}

#[test]
fn request_is_short_and_bounded() {
    let meta = PaperMeta { title: "Attention".into(), authors: "A. Vaswani".into(), year: "2017".into(), abstract_: String::new() };
    let v = overview_request("openrouter/free", &meta, "Some text.");
    assert_eq!(v["model"], "openrouter/free");
    assert_eq!(v["max_tokens"], MAX_ANSWER_TOKENS);
    let system = v["messages"][0]["content"].as_str().unwrap();
    assert!(system.contains(&format!("At most {OVERVIEW_MAX_WORDS} words")));
    let user = v["messages"][1]["content"].as_str().unwrap();
    assert!(user.starts_with("Title: Attention\nAuthors: A. Vaswani\nYear: 2017\n"));
    assert!(!user.contains("Abstract"), "empty fields are left out");
    assert!(user.ends_with("<<<\nSome text.\n>>>"));
}

#[test]
fn chat_answers_and_errors() {
    let ok = json!({"model": "google/gemma-4-31b-it:free", "choices": [{"finish_reason": "stop", "message": {"content": "**Gist:** A.\n\n- Method: B."}}]});
    assert_eq!(parse_chat(&ok, "openrouter/free", clean_overview).unwrap(), ("Gist: A.\nMethod: B.".to_string(), "google/gemma-4-31b-it:free".to_string()));
    let cut = json!({"choices": [{"finish_reason": "length", "message": {"content": null}}]});
    assert!(parse_chat(&cut, "m", clean_overview).unwrap_err().contains("used up its room"));
    let or = Provider::OpenRouter;
    assert!(parse_reply(or, 401, r#"{"error":{"code":401,"message":"Invalid API key"}}"#).unwrap_err().starts_with("OpenRouter didn't accept the API key"));
    let limited = parse_reply(or, 429, r#"{"error":{"code":429,"message":"Rate limit exceeded"}}"#).unwrap_err();
    assert!(limited.contains("20 requests a minute") && limited.contains("Rate limit exceeded"));
    assert!(parse_reply(or, 200, r#"{"error":{"code":502,"message":"Provider down"}}"#).is_err(), "errors inside a 200 reply");
    assert!(parse_reply(or, 500, "<html>").unwrap_err().contains("500"));
}

#[test]
fn keys_that_cannot_work_are_explained() {
    let (or, g) = (Provider::OpenRouter, Provider::Groq);
    assert_eq!(key_problem(or, "sk-or-v1-abc"), None);
    assert_eq!(key_problem(g, " gsk_abc\n"), None, "spaces around are trimmed");
    assert!(key_problem(or, "gsk_abc").unwrap().starts_with("This looks like a key from Groq"));
    assert!(key_problem(g, "sk-or-v1-abc").unwrap().contains("key from OpenRouter"));
    assert!(key_problem(or, "sk-proj-abc").unwrap().contains("start with sk-or-"));
    assert!(key_problem(or, "\"sk-or-v1-abc\"").unwrap().contains("quotes"));
    assert!(key_problem(or, "Bearer sk-or-v1-abc").unwrap().contains("Bearer"));
    assert!(key_problem(or, "sk-or-v1-a bc").unwrap().contains("spaces"));
    assert!(key_problem(or, "sk-or-v1-…").unwrap().contains("characters"), "the hint pasted as a key");

    // Refused: what to check, then what the provider said.
    let access = Access { provider: or, key: "gsk_abc".into(), from_env: true };
    let e = with_key_hints(&access, 401, parse_reply(or, 401, r#"{"error":{"code":401,"message":"User not found."}}"#).unwrap_err());
    let (main, details) = e.split_once("\n\nDetails: ").unwrap();
    assert!(main.starts_with("OpenRouter didn't accept the API key"));
    assert!(main.contains("key from Groq") && main.contains("OPENROUTER_API_KEY") && main.contains("openrouter.ai/settings/keys"), "{main}");
    assert_eq!(details, "OpenRouter answered with error 401: “User not found.”");
    assert_eq!(with_key_hints(&access, 429, "x".into()), "x", "only for a refused key");
    // A key that can't go in a header isn't sent (it used to look like a network error).
    let bad = Access { provider: g, key: "gsk_ab\u{2026}".into(), from_env: false };
    assert!(check_sendable(&bad).unwrap_err().contains("can't be sent"));
    // What the model's own provider said comes along.
    let up = parse_reply(or, 200, r#"{"error":{"code":502,"message":"Provider returned error","metadata":{"provider_name":"Chutes","raw":"overloaded"}}}"#).unwrap_err();
    assert!(up.ends_with("“Provider returned error (Chutes: overloaded)”"), "{up}");
    assert!(network_message(or, &ureq::Error::HostNotFound).starts_with("Couldn't find openrouter.ai"));
}

#[test]
fn streamed_answers_arrive_piece_by_piece() {
    let sse = ": OPENROUTER PROCESSING\n\ndata: {\"model\":\"m:free\",\"choices\":[{\"delta\":{\"content\":\"<think>hm</think>Hel\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"lo.\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n";
    let mut seen = Vec::new();
    let r = read_stream(Provider::OpenRouter, sse.as_bytes(), "asked", &mut |p| {
        seen.push(p.to_string());
        true
    });
    assert_eq!(r.unwrap(), ("Hello.".to_string(), "m:free".to_string()));
    assert_eq!(seen, vec!["<think>hm</think>Hel", "lo."]);
    assert_eq!(visible_answer("<think>still thinking"), "");
    assert_eq!(visible_answer("<think>hm</think>\nHel"), "Hel");
    // An error after the answer started.
    let broken = "data: {\"choices\":[{\"delta\":{\"content\":\"Hi\"}}]}\ndata: {\"error\":{\"code\":502,\"message\":\"Upstream down\"}}\n";
    assert!(read_stream(Provider::OpenRouter, broken.as_bytes(), "a", &mut |_| true).unwrap_err().contains("Upstream down"));
    let cut = "data: {\"choices\":[{\"delta\":{\"content\":\"\"},\"finish_reason\":\"length\"}]}\n";
    assert!(read_stream(Provider::Groq, cut.as_bytes(), "a", &mut |_| true).unwrap_err().contains("used up its room"));
    let stopped = read_stream(Provider::Groq, sse.as_bytes(), "a", &mut |_| false);
    assert_eq!(stopped.unwrap_err(), "Stopped.");
}

#[test]
fn key_info_with_and_without_free_counts() {
    let v = json!({"data": {"label": "sk-or-v1-abc...", "limit": null, "usage": 0.5, "usage_daily": 0.0, "is_free_tier": true,
        "free_model_daily_requests": {"used": 3, "limit": 50, "remaining": 47}, "rate_limit": {"requests": 10}}});
    let k = parse_key_info(&v).unwrap();
    assert_eq!(k.free_model_daily_requests.as_ref().unwrap().remaining, Some(47.0));
    assert_eq!(k.limit, None);
    assert_eq!(k.free_daily_limit(), 50);
    let paid = parse_key_info(&json!({"data": {"is_free_tier": false}})).unwrap();
    assert_eq!(paid.free_daily_limit(), FREE_PER_DAY_WITH_CREDITS);
}

#[test]
fn free_model_list() {
    let v = json!({"data": [{"id": "openai/gpt-5.2"}, {"id": "z-ai/glm-5.3:free"}, {"id": "~z-ai/glm-latest:free"}, {"id": "google/gemma-4-31b-it:free"}, {"id": "openrouter/free"}]});
    assert_eq!(free_models(&v), vec!["openrouter/free", "google/gemma-4-31b-it:free", "z-ai/glm-5.3:free"]);
}

#[test]
fn text_preparation() {
    let raw = "Intro\n\n\n\nThe exam-\nple works.\n1 Body\nMore.\n7 References\n[1] Someone. A paper.";
    let prepare = |raw: &str| prepare_text_within(raw, MAX_PAPER_CHARS);
    assert_eq!(prepare(raw), "Intro\n\nThe example works.\n1 Body\nMore.");
    // A "References" heading early on (a table of contents) is kept.
    assert!(prepare("References\na\nb\nc").contains('c'));
    let long: String = "é".repeat(MAX_PAPER_CHARS + 5000);
    let cut = prepare(&long);
    assert!(cut.contains("middle of the paper is left out"));
    assert!(cut.chars().count() < MAX_PAPER_CHARS + 100);
    let for_groq = prepare_text_within(&long, GROQ_MAX_PAPER_CHARS);
    assert!(for_groq.chars().count() < GROQ_MAX_PAPER_CHARS + 100);
}

#[test]
fn markdown_is_stripped_from_answers() {
    assert_eq!(clean_overview("## Gist: x\n\n* Findings: **y**\n"), "Gist: x\nFindings: y");
}

#[test]
fn glyph_positions_become_words_and_lines() {
    let mut s = TextSink::default();
    // "ab" tight, then a word gap, then a new line.
    s.push_glyph("a", 0.0, 5.0, 100.0, 10.0);
    s.push_glyph("b", 5.2, 10.0, 100.0, 10.0);
    s.push_glyph("c", 14.0, 19.0, 100.0, 10.0);
    s.push_glyph("d", 0.0, 5.0, 112.0, 10.0);
    s.push_glyph(" ", 5.0, 8.0, 112.0, 10.0);
    s.push_glyph("e", 8.5, 12.0, 112.0, 10.0);
    assert_eq!(s.text, "ab c\nd e");
}

/// Extracts words from a LaTeX-made PDF, when TeX is installed.
#[test]
fn reads_text_from_a_latex_pdf() {
    let tc = crate::compiler::Toolchain::discover(None);
    let Some(pdflatex) = tc.find("pdflatex") else { return };
    let dir = tempfile::tempdir().unwrap();
    let body = "The quick brown fox jumps over the lazy dog. ".repeat(20);
    std::fs::write(dir.path().join("p.tex"), format!("\\documentclass{{article}}\\begin{{document}}\\section{{Introduction}}{body}\\end{{document}}")).unwrap();
    let ok = std::process::Command::new(pdflatex).args(["-interaction=nonstopmode", "p.tex"]).current_dir(dir.path()).output().is_ok_and(|o| o.status.success());
    if !ok {
        return;
    }
    let text = pdf_text(&dir.path().join("p.pdf")).unwrap();
    assert!(text.contains("Introduction"), "{text}");
    assert!(text.contains("The quick brown fox jumps over the lazy dog."), "{text}");
}
