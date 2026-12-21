//! Asking the model: the overview of a paper, a streamed chat answer and the
//! test of a key.

use super::*;

/// The answer's text, tidied by `clean`, and the model that wrote it.
pub(super) fn parse_chat(v: &Value, asked: &str, clean: fn(&str) -> String) -> Result<(String, String), String> {
    let choice = v.get("choices").and_then(|c| c.get(0)).ok_or("No answer came back.")?;
    let content = choice.pointer("/message/content").and_then(Value::as_str).unwrap_or("");
    let text = clean(without_thinking(content));
    if text.is_empty() {
        return Err(empty_answer(choice.get("finish_reason").and_then(Value::as_str)));
    }
    let model = v.get("model").and_then(Value::as_str).filter(|m| !m.is_empty()).unwrap_or(asked);
    Ok((text, model.to_string()))
}

/// Why an answer came back empty, from the reason the model stopped.
pub(super) fn empty_answer(finish_reason: Option<&str>) -> String {
    match finish_reason {
        Some("length") => "The model used up its room before answering. Try again, or pick another model in Settings > AI.",
        Some("content_filter") => "The model's provider refused to answer.",
        _ => "The model sent an empty answer. Try again, or pick another model in Settings > AI.",
    }
    .into()
}

/// Remove Markdown a model may add anyway, and blank lines.
pub fn clean_overview(s: &str) -> String {
    s.lines()
        .map(|l| l.trim().trim_start_matches('#').trim_start_matches(['-', '*', '•']).replace("**", "").replace("__", "").trim().to_string())
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Read the PDF, ask the model, and return the overview to save.
pub fn write_overview(access: &Access, model: &str, meta: &PaperMeta, pdf: &Path) -> Result<AiOverview, String> {
    let start = std::time::Instant::now();
    let raw = pdf_text(pdf).inspect_err(|e| log::warn!("no text from {}: {e}", pdf.display()))?;
    let text = prepare_text_within(&raw, access.provider.max_paper_chars());
    log::info!("AI overview: sending {} characters of {} to {model} on {}", text.len(), pdf.display(), access.provider.name());
    let reply = post_chat(access, overview_request(model, meta, &text), 180)?;
    let (text, used) = parse_chat(&reply, model, clean_overview)?;
    log::info!("AI overview: answer from {used} in {:.1}s", start.elapsed().as_secs_f32());
    Ok(AiOverview { text, model: used, created: crate::library::now_unix() })
}

/// Send a chat request (`body`, as the assistant builds it) and return the
/// answer, with its line breaks and code blocks, and the model that wrote it.
/// The answer is streamed: `on_text` gets each new piece as it arrives
/// (thinking included) and returns false to stop.
pub fn chat(access: &Access, body: &Value, on_text: &mut dyn FnMut(&str) -> bool) -> Result<(String, String), String> {
    let asked = body.get("model").and_then(Value::as_str).unwrap_or(access.provider.default_model()).to_string();
    let start = std::time::Instant::now();
    let mut body = body.clone();
    body["stream"] = json!(true);
    let resp = send_chat(access, body, 180)?;
    let status = resp.status().as_u16();
    let streamed = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).is_some_and(|t| t.contains("event-stream"));
    let (text, used) = if status >= 400 || !streamed {
        // An error, or a provider that answered all at once.
        let reply = read_reply(access.provider, resp).map_err(|e| with_key_hints(access, status, e))?;
        let (text, used) = parse_chat(&reply, &asked, |s| s.trim().to_string())?;
        on_text(&text);
        (text, used)
    } else {
        let reader = std::io::BufReader::new(resp.into_body().into_reader());
        read_stream(access.provider, reader, &asked, on_text)?
    };
    log::info!("AI assistant: answer from {used} on {} in {:.1}s", access.provider.name(), start.elapsed().as_secs_f32());
    Ok((text, used))
}

/// Read a streamed answer (server-sent events, as OpenAI's API sends them).
pub(super) fn read_stream(provider: Provider, reader: impl std::io::BufRead, asked: &str, on_text: &mut dyn FnMut(&str) -> bool) -> Result<(String, String), String> {
    let mut raw = String::new();
    let mut model: Option<String> = None;
    let mut finish: Option<String> = None;
    for line in reader.lines() {
        let line = line.map_err(|e| {
            log::warn!("{} stream broke off: {e}", provider.name());
            format!("The answer stopped coming before it was finished. Check the internet connection and try again.\n\nDetails: {e}")
        })?;
        // Comments (": OPENROUTER PROCESSING") keep the connection open.
        let Some(data) = line.strip_prefix("data:").map(str::trim) else { continue };
        if data == "[DONE]" {
            break;
        }
        let Ok(v) = serde_json::from_str::<Value>(data) else { continue };
        // An error after the answer started (the model's provider failed).
        if let Some(err) = v.get("error") {
            return Err(error_of(provider, 200, err));
        }
        if model.is_none() {
            model = v.get("model").and_then(Value::as_str).filter(|m| !m.is_empty()).map(str::to_string);
        }
        let choice = v.pointer("/choices/0");
        if let Some(delta) = choice.and_then(|c| c.pointer("/delta/content")).and_then(Value::as_str)
            && !delta.is_empty()
        {
            raw.push_str(delta);
            if !on_text(delta) {
                return Err("Stopped.".into());
            }
        }
        if let Some(f) = choice.and_then(|c| c.get("finish_reason")).and_then(Value::as_str) {
            finish = Some(f.to_string());
        }
    }
    let text = without_thinking(&raw).trim().to_string();
    if text.is_empty() {
        return Err(empty_answer(finish.as_deref()));
    }
    Ok((text, model.unwrap_or_else(|| asked.to_string())))
}

/// Send a tiny question to check the key and the model work.
pub fn test_key(access: &Access, model: &str) -> Result<String, String> {
    let start = std::time::Instant::now();
    let body = json!({
        "model": model,
        "messages": [{ "role": "user", "content": "Reply with the single word OK." }],
        "max_tokens": 300,
        "reasoning": { "effort": "low", "exclude": true },
    });
    let reply = post_chat(access, body, 60)?;
    let (_, used) = parse_chat(&reply, model, |s| s.trim().to_string())?;
    Ok(format!("The key works: {used} answered in {:.1} s.", start.elapsed().as_secs_f32()))
}
