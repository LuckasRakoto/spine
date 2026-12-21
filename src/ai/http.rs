//! Talking to the provider: requests, the key's problems and the errors it
//! sends back, explained.

use super::*;

pub(super) fn agent(timeout_secs: u64) -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        // Read error bodies: the providers explain what went wrong in them.
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(timeout_secs)))
        .build();
    ureq::Agent::new_with_config(config)
}

pub(super) fn network_error(provider: Provider) -> impl Fn(ureq::Error) -> String {
    move |e| {
        log::warn!("{} request failed: {e}", provider.name());
        network_message(provider, &e)
    }
}

/// What went wrong before the provider could answer, in plain words.
pub(super) fn network_message(provider: Provider, e: &ureq::Error) -> String {
    let name = provider.name();
    let host = provider.api().trim_start_matches("https://").split('/').next().unwrap_or("");
    let text = e.to_string();
    let lower = text.to_lowercase();
    let plain = match e {
        ureq::Error::Timeout(_) => format!("{name} took too long to answer. Try again, or pick a faster model in Settings > AI."),
        ureq::Error::HostNotFound => format!("Couldn't find {host}. Check the internet connection (or a VPN, proxy or firewall that may block it)."),
        ureq::Error::Http(_) => "The API key has characters that can't be sent (a space, a line break or a symbol copied by mistake). Paste the key again in Settings > AI.".to_string(),
        _ if lower.contains("tls") || lower.contains("certificate") => {
            format!("The secure connection to {name} failed. A proxy, VPN or antivirus may be intercepting it, or the computer's clock may be wrong.")
        }
        _ => format!("Couldn't reach {name}. Check the internet connection."),
    };
    format!("{plain}\n\nDetails: {text}")
}

/// Why `key` may not work with `provider`, judged from how it looks.
pub fn key_problem(provider: Provider, key: &str) -> Option<String> {
    let key = key.trim();
    if key.is_empty() {
        return None;
    }
    let name = provider.name();
    let hint = provider.key_hint();
    if key.starts_with(['"', '\'', '“', '”']) || key.ends_with(['"', '\'', '“', '”']) {
        return Some("Leave out the quotes around the key: paste just the key.".into());
    }
    if key.to_lowercase().starts_with("bearer ") {
        return Some("Leave out “Bearer”: paste just the key.".into());
    }
    if key.chars().any(|c| !c.is_ascii_graphic()) {
        return Some(format!("The key has spaces, line breaks or characters that aren't part of a key. Copy it again from {name} and paste it as is."));
    }
    let other = match provider {
        Provider::OpenRouter => Provider::Groq,
        Provider::Groq => Provider::OpenRouter,
    };
    let looks_like = |p: Provider| key.starts_with(p.key_prefix());
    if looks_like(other) {
        return Some(format!(
            "This looks like a key from {} ({}), but {name} is chosen. Choose {} as the provider, or paste a key from {name} ({hint}).",
            other.name(),
            other.key_hint(),
            other.name()
        ));
    }
    if !looks_like(provider) {
        return Some(format!("{name} keys start with {}, and this one doesn't. Keys from other services (OpenAI, Anthropic, Google…) don't work here.", provider.key_prefix()));
    }
    None
}

/// What to check about the key when the provider refused it.
pub(super) fn key_hints(access: &Access) -> Vec<String> {
    let provider = access.provider;
    let mut hints = Vec::new();
    if let Some(p) = key_problem(provider, &access.key) {
        hints.push(p);
    }
    if access.from_env {
        hints.push(format!(
            "The key comes from the environment variable {}, because the key box in Settings > AI is empty. That variable may hold an old key: paste a key in Settings > AI to use it instead.",
            provider.key_env()
        ));
    }
    let site = provider.keys_url().trim_start_matches("https://");
    hints.push(format!("Check at {site} that the key still exists: a deleted or regenerated key stops working at once."));
    hints
}

/// `err`, with what to check about the key when the provider refused it.
pub(super) fn with_key_hints(access: &Access, status: u16, err: String) -> String {
    if status != 401 {
        return err;
    }
    let hints: String = key_hints(access).iter().map(|h| format!("\n• {h}")).collect();
    match err.split_once("\n\n") {
        Some((head, details)) => format!("{head}{hints}\n\n{details}"),
        None => format!("{err}{hints}"),
    }
}

/// Refuse a key that can't go in a request header, before sending it.
pub(super) fn check_sendable(access: &Access) -> Result<(), String> {
    if access.key.chars().all(|c| c.is_ascii_graphic()) {
        return Ok(());
    }
    let name = access.provider.name();
    let place = if access.from_env { format!("the environment variable {}", access.provider.key_env()) } else { "Settings > AI".to_string() };
    Err(format!(
        "The {name} API key can't be sent: it has spaces, line breaks or characters that aren't part of a key (in {place}).\n• Copy the key again from {} and paste it as is.",
        access.provider.keys_url().trim_start_matches("https://")
    ))
}

/// The JSON of a reply, or the provider's error in plain words.
pub(super) fn read_reply(provider: Provider, mut resp: ureq::http::Response<ureq::Body>) -> Result<Value, String> {
    let status = resp.status().as_u16();
    let body = resp.body_mut().read_to_string().map_err(network_error(provider))?;
    log::debug!("{} answered {status} ({} bytes)", provider.name(), body.len());
    parse_reply(provider, status, &body).inspect_err(|e| log::warn!("{} error (HTTP {status}): {e}", provider.name()))
}

pub(super) fn parse_reply(provider: Provider, status: u16, body: &str) -> Result<Value, String> {
    let name = provider.name();
    let Ok(v) = serde_json::from_str::<Value>(body) else {
        return Err(if status >= 400 { explain_error(provider, status, "") } else { format!("{name} sent a reply Spine couldn't read.") });
    };
    // Errors can also come with status 200, when the model's provider fails.
    if let Some(err) = v.get("error") {
        return Err(error_of(provider, status, err));
    }
    if status >= 400 {
        return Err(explain_error(provider, status, ""));
    }
    Ok(v)
}

/// The provider's `error` object, explained.
pub(super) fn error_of(provider: Provider, status: u16, err: &Value) -> String {
    let code = err.get("code").and_then(Value::as_u64).map(|c| c as u16).unwrap_or(status);
    let mut message = err.get("message").and_then(Value::as_str).unwrap_or("").trim().to_string();
    // OpenRouter passes on what the model's own provider said.
    let upstream = err.pointer("/metadata/provider_name").and_then(Value::as_str);
    if let Some(raw) = err.pointer("/metadata/raw").and_then(Value::as_str).map(str::trim).filter(|r| !r.is_empty() && *r != message) {
        let raw: String = raw.chars().take(300).collect();
        message = match upstream {
            Some(p) => format!("{message} ({p}: {raw})"),
            None => format!("{message} ({raw})"),
        };
    }
    explain_error(provider, code, &message)
}

/// What an error means and what to do, then what the provider said exactly
/// (after a blank line, as "Details: …").
pub(super) fn explain_error(provider: Provider, code: u16, message: &str) -> String {
    let name = provider.name();
    let plain = match (provider, code) {
        (_, 400) => format!("{name} couldn't use the request. The model name in Settings > AI may be wrong, or the model may not take this kind of question."),
        (_, 401) => format!("{name} didn't accept the API key. Check it in Settings > AI."),
        (Provider::OpenRouter, 402) => "The OpenRouter account is out of credits. Free models (ending in :free) still work while the balance isn't negative.".to_string(),
        (Provider::OpenRouter, 403) => "OpenRouter refused the request (a spending limit or the model's moderation).".to_string(),
        (Provider::Groq, 403) => "Groq refused the request (the key's permissions or the organization's settings).".to_string(),
        (Provider::OpenRouter, 404) => "OpenRouter has no model by that name (any more), or none that can answer right now. Pick another one in Settings > AI.".to_string(),
        (Provider::Groq, 404) => "Groq doesn't have this model (any more). Pick another one in Settings > AI.".to_string(),
        (_, 408) => "The model took too long to answer. Try again later.".to_string(),
        (Provider::Groq, 413) => "That's too much text for this model on Groq's plan. Send less (select a shorter passage) or pick another model.".to_string(),
        (Provider::OpenRouter, 429) => format!(
            "Rate limit reached. Free models allow {FREE_PER_MINUTE} requests a minute and {FREE_PER_DAY} a day ({FREE_PER_DAY_WITH_CREDITS} once you've bought 10 credits). Try again later."
        ),
        (Provider::Groq, 429) => "Rate limit reached. Groq limits requests and tokens a minute and a day for each model, lower on the free plan (see console.groq.com/settings/limits). Try again later, or pick another model.".to_string(),
        (_, 498 | 502 | 503) => "The model is unavailable right now. Try again later or pick another model in Settings > AI.".to_string(),
        (_, 500..=599) => format!("{name} had a problem on its side (error {code}). Try again in a moment."),
        _ => format!("{name} answered with error {code}."),
    };
    let said = if message.is_empty() { String::new() } else { format!(": “{message}”") };
    format!("{plain}\n\nDetails: {name} answered with error {code}{said}")
}

/// A request written for OpenRouter, adjusted to `provider`'s API.
pub(super) fn adapt_request(provider: Provider, mut body: Value) -> Value {
    if provider == Provider::Groq
        && let Some(obj) = body.as_object_mut()
    {
        // OpenRouter's reasoning switch isn't Groq's; Groq renamed max_tokens.
        obj.remove("reasoning");
        if let Some(max) = obj.remove("max_tokens") {
            obj.insert("max_completion_tokens".into(), max);
        }
        // Keep reasoning short and out of the answer, where the model supports it.
        let model = obj.get("model").and_then(Value::as_str).unwrap_or("").to_string();
        if model.starts_with("openai/gpt-oss") {
            obj.insert("reasoning_effort".into(), json!("low"));
            obj.insert("include_reasoning".into(), json!(false));
        } else if model.starts_with("qwen/") {
            obj.insert("reasoning_format".into(), json!("hidden"));
        }
    }
    body
}

/// Post a chat request and return the reply's JSON.
pub(super) fn post_chat(access: &Access, body: Value, timeout_secs: u64) -> Result<Value, String> {
    let resp = send_chat(access, body, timeout_secs)?;
    let status = resp.status().as_u16();
    read_reply(access.provider, resp).map_err(|e| with_key_hints(access, status, e))
}

pub(super) fn send_chat(access: &Access, body: Value, timeout_secs: u64) -> Result<ureq::http::Response<ureq::Body>, String> {
    check_sendable(access)?;
    let provider = access.provider;
    let body = adapt_request(provider, body);
    agent(timeout_secs)
        .post(format!("{}/chat/completions", provider.api()))
        .header("Authorization", format!("Bearer {}", access.key))
        .send_json(&body)
        .map_err(network_error(provider))
}

/// The answer without the reasoning some models put before it in `<think>` tags.
pub(super) fn without_thinking(s: &str) -> &str {
    match s.rfind("</think>") {
        Some(i) => &s[i + "</think>".len()..],
        None => s,
    }
}

/// What to show of an answer still arriving: nothing while the model is
/// still thinking aloud in `<think>` tags.
pub fn visible_answer(raw: &str) -> &str {
    if !raw.contains("</think>") && raw.trim_start().starts_with("<think>") {
        return "";
    }
    without_thinking(raw).trim_start()
}
