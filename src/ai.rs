//! AI help through one of two providers, both with an OpenAI-style chat API:
//! OpenRouter (<https://openrouter.ai>), one API in front of many models,
//! some of them free; or Groq (<https://groq.com>), fast open models with a
//! free plan and a cheap paid one. Nothing is sent until the user presses an
//! AI button; requests run on a background thread.

pub use crate::job::Job;
use crate::library::AiOverview;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;

pub const API: &str = "https://openrouter.ai/api/v1";
pub const KEYS_URL: &str = "https://openrouter.ai/settings/keys";
/// OpenRouter's router that picks any free model that is available.
pub const DEFAULT_MODEL: &str = "openrouter/free";
/// Used when no key is saved in the preferences.
pub const KEY_ENV: &str = "OPENROUTER_API_KEY";
/// OpenRouter's limits for `:free` models.
pub const FREE_PER_MINUTE: u32 = 20;
pub const FREE_PER_DAY: u32 = 50;
pub const FREE_PER_DAY_WITH_CREDITS: u32 = 1000;

pub const GROQ_API: &str = "https://api.groq.com/openai/v1";
pub const GROQ_KEYS_URL: &str = "https://console.groq.com/keys";
/// Where Groq shows an account's limits and usage (it doesn't report them to apps).
pub const GROQ_LIMITS_URL: &str = "https://console.groq.com/settings/limits";
/// A production model on Groq that writes well and doesn't reason aloud.
pub const GROQ_DEFAULT_MODEL: &str = "llama-3.3-70b-versatile";
pub const GROQ_KEY_ENV: &str = "GROQ_API_KEY";

/// Who answers the AI requests.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    #[default]
    OpenRouter,
    Groq,
}

impl Provider {
    pub const ALL: [Provider; 2] = [Provider::OpenRouter, Provider::Groq];

    pub fn name(self) -> &'static str {
        match self {
            Provider::OpenRouter => "OpenRouter",
            Provider::Groq => "Groq",
        }
    }

    pub fn api(self) -> &'static str {
        match self {
            Provider::OpenRouter => API,
            Provider::Groq => GROQ_API,
        }
    }

    pub fn keys_url(self) -> &'static str {
        match self {
            Provider::OpenRouter => KEYS_URL,
            Provider::Groq => GROQ_KEYS_URL,
        }
    }

    pub fn key_env(self) -> &'static str {
        match self {
            Provider::OpenRouter => KEY_ENV,
            Provider::Groq => GROQ_KEY_ENV,
        }
    }

    /// How the provider's keys start, as a hint in the key box.
    pub fn key_hint(self) -> &'static str {
        match self {
            Provider::OpenRouter => "sk-or-v1-…",
            Provider::Groq => "gsk_…",
        }
    }

    pub fn default_model(self) -> &'static str {
        match self {
            Provider::OpenRouter => DEFAULT_MODEL,
            Provider::Groq => GROQ_DEFAULT_MODEL,
        }
    }
}

/// AI preferences, shared by every thesis. Each provider keeps its own key
/// and model, so switching back and forth loses nothing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiSettings {
    pub provider: Provider,
    /// OpenRouter's key and model (the names predate Groq).
    pub api_key: String,
    pub model: String,
    pub groq_key: String,
    pub groq_model: String,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            provider: Provider::OpenRouter,
            api_key: String::new(),
            model: DEFAULT_MODEL.into(),
            groq_key: String::new(),
            groq_model: GROQ_DEFAULT_MODEL.into(),
        }
    }
}

/// What a request needs to reach the provider: who, and with which key.
#[derive(Debug, Clone, PartialEq)]
pub struct Access {
    pub provider: Provider,
    pub key: String,
}

impl AiSettings {
    /// The provider's saved key, else the one in the environment.
    pub fn key_for(&self, provider: Provider) -> Option<String> {
        let saved = match provider {
            Provider::OpenRouter => self.api_key.trim(),
            Provider::Groq => self.groq_key.trim(),
        };
        if !saved.is_empty() {
            return Some(saved.to_string());
        }
        std::env::var(provider.key_env()).ok().map(|k| k.trim().to_string()).filter(|k| !k.is_empty())
    }

    /// The chosen provider's key.
    pub fn key(&self) -> Option<String> {
        self.key_for(self.provider)
    }

    pub fn access(&self) -> Option<Access> {
        self.key().map(|key| Access { provider: self.provider, key })
    }

    /// The chosen provider's model.
    pub fn model(&self) -> &str {
        let model = match self.provider {
            Provider::OpenRouter => &self.model,
            Provider::Groq => &self.groq_model,
        };
        match model.trim() {
            "" => self.provider.default_model(),
            m => m,
        }
    }
}

// ---------------------------------------------------------------- HTTP

fn agent(timeout_secs: u64) -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        // Read error bodies: the providers explain what went wrong in them.
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(timeout_secs)))
        .build();
    ureq::Agent::new_with_config(config)
}

fn network_error(provider: Provider) -> impl Fn(ureq::Error) -> String {
    move |e| {
        log::warn!("{} request failed: {e}", provider.name());
        format!("Couldn't reach {}. Check the internet connection. ({e})", provider.name())
    }
}

/// The JSON of a reply, or the provider's error in plain words.
fn read_reply(provider: Provider, mut resp: ureq::http::Response<ureq::Body>) -> Result<Value, String> {
    let status = resp.status().as_u16();
    let body = resp.body_mut().read_to_string().map_err(network_error(provider))?;
    log::debug!("{} answered {status} ({} bytes)", provider.name(), body.len());
    parse_reply(provider, status, &body).inspect_err(|e| log::warn!("{} error (HTTP {status}): {e}", provider.name()))
}

fn parse_reply(provider: Provider, status: u16, body: &str) -> Result<Value, String> {
    let name = provider.name();
    let Ok(v) = serde_json::from_str::<Value>(body) else {
        return Err(if status >= 400 { format!("{name} answered with error {status}.") } else { format!("{name} sent a reply Spine couldn't read.") });
    };
    // Errors can also come with status 200, when the model's provider fails.
    if let Some(err) = v.get("error") {
        let code = err.get("code").and_then(Value::as_u64).map(|c| c as u16).unwrap_or(status);
        let message = err.get("message").and_then(Value::as_str).unwrap_or("").trim();
        return Err(explain_error(provider, code, message));
    }
    if status >= 400 {
        return Err(explain_error(provider, status, ""));
    }
    Ok(v)
}

fn explain_error(provider: Provider, code: u16, message: &str) -> String {
    let name = provider.name();
    let plain = match (provider, code) {
        (_, 401) => format!("{name} didn't accept the API key. Check it in Settings > AI."),
        (Provider::OpenRouter, 402) => "The OpenRouter account is out of credits. Free models (ending in :free) still work while the balance isn't negative.".to_string(),
        (Provider::OpenRouter, 403) => "OpenRouter refused the request (a spending limit or the model's moderation).".to_string(),
        (Provider::Groq, 403) => "Groq refused the request (the key's permissions or the organization's settings).".to_string(),
        (Provider::Groq, 404) => "Groq doesn't have this model (any more). Pick another one in Settings > AI.".to_string(),
        (_, 408) => "The model took too long to answer. Try again later.".to_string(),
        (Provider::Groq, 413) => "That's too much text for this model on Groq's plan. Send less (select a shorter passage) or pick another model.".to_string(),
        (Provider::OpenRouter, 429) => format!(
            "Rate limit reached. Free models allow {FREE_PER_MINUTE} requests a minute and {FREE_PER_DAY} a day ({FREE_PER_DAY_WITH_CREDITS} once you've bought 10 credits). Try again later."
        ),
        (Provider::Groq, 429) => "Rate limit reached. Groq limits requests and tokens a minute and a day for each model, lower on the free plan (see console.groq.com/settings/limits). Try again later, or pick another model.".to_string(),
        (_, 498 | 502 | 503) => "The model is unavailable right now. Try again later or pick another model in Settings > AI.".to_string(),
        _ => format!("{name} answered with error {code}."),
    };
    if message.is_empty() { plain } else { format!("{plain}\n{message}") }
}

/// A request written for OpenRouter, adjusted to `provider`'s API.
fn adapt_request(provider: Provider, mut body: Value) -> Value {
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
fn post_chat(access: &Access, body: Value, timeout_secs: u64) -> Result<Value, String> {
    let provider = access.provider;
    let body = adapt_request(provider, body);
    let resp = agent(timeout_secs)
        .post(format!("{}/chat/completions", provider.api()))
        .header("Authorization", format!("Bearer {}", access.key))
        .send_json(&body)
        .map_err(network_error(provider))?;
    read_reply(provider, resp)
}

/// The answer without the reasoning some models put before it in `<think>` tags.
fn without_thinking(s: &str) -> &str {
    match s.rfind("</think>") {
        Some(i) => &s[i + "</think>".len()..],
        None => s,
    }
}

// ---------------------------------------------------------------- key & limits

/// What OpenRouter reports about an API key (`GET /key`).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct KeyInfo {
    pub label: Option<String>,
    /// Spending cap of the key in USD; `None` means no cap.
    pub limit: Option<f64>,
    pub limit_remaining: Option<f64>,
    pub limit_reset: Option<String>,
    pub usage: Option<f64>,
    pub usage_daily: Option<f64>,
    pub usage_monthly: Option<f64>,
    /// True while no credits were ever bought.
    pub is_free_tier: Option<bool>,
    pub free_model_daily_requests: Option<FreeRequests>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct FreeRequests {
    pub used: Option<f64>,
    pub limit: Option<f64>,
    pub remaining: Option<f64>,
}

impl KeyInfo {
    /// Requests a day allowed on free models, as reported or as documented.
    pub fn free_daily_limit(&self) -> u32 {
        match self.free_model_daily_requests.as_ref().and_then(|f| f.limit) {
            Some(l) => l as u32,
            None if self.is_free_tier == Some(false) => FREE_PER_DAY_WITH_CREDITS,
            None => FREE_PER_DAY,
        }
    }
}

pub fn fetch_key_info(key: &str) -> Result<KeyInfo, String> {
    log::info!("checking the OpenRouter key");
    let or = Provider::OpenRouter;
    let resp = agent(20).get(format!("{API}/key")).header("Authorization", format!("Bearer {key}")).call().map_err(network_error(or))?;
    let v = read_reply(or, resp)?;
    parse_key_info(&v)
}

fn parse_key_info(v: &Value) -> Result<KeyInfo, String> {
    serde_json::from_value(v.get("data").cloned().unwrap_or(Value::Null)).map_err(|e| format!("OpenRouter's key details looked unfamiliar: {e}"))
}

/// Ids of the models that are free right now, the free router first.
pub fn fetch_free_models() -> Result<Vec<String>, String> {
    log::info!("fetching the list of free OpenRouter models");
    let or = Provider::OpenRouter;
    let resp = agent(20).get(format!("{API}/models")).call().map_err(network_error(or))?;
    Ok(free_models(&read_reply(or, resp)?))
}

/// Ids of the chat models the Groq key can use, the default first.
pub fn fetch_groq_models(key: &str) -> Result<Vec<String>, String> {
    log::info!("fetching the list of Groq models");
    let groq = Provider::Groq;
    let resp = agent(20).get(format!("{GROQ_API}/models")).header("Authorization", format!("Bearer {key}")).call().map_err(network_error(groq))?;
    Ok(groq_models(&read_reply(groq, resp)?))
}

fn groq_models(v: &Value) -> Vec<String> {
    // Speech, text-to-speech and moderation models can't chat.
    const NOT_CHAT: [&str; 6] = ["whisper", "tts", "guard", "playai", "orpheus", "distil"];
    let mut ids: Vec<String> = v
        .get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|m| m.get("active").and_then(Value::as_bool) != Some(false))
        .filter_map(|m| m.get("id").and_then(Value::as_str))
        .filter(|id| !NOT_CHAT.iter().any(|w| id.contains(w)))
        .map(str::to_string)
        .collect();
    ids.sort();
    if let Some(i) = ids.iter().position(|id| id == GROQ_DEFAULT_MODEL) {
        let d = ids.remove(i);
        ids.insert(0, d);
    }
    ids
}

fn free_models(v: &Value) -> Vec<String> {
    let mut ids: Vec<String> = v
        .get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| m.get("id").and_then(Value::as_str))
        .filter(|id| id.ends_with(":free") && !id.starts_with('~'))
        .map(str::to_string)
        .collect();
    ids.sort();
    ids.insert(0, DEFAULT_MODEL.into());
    ids.dedup();
    ids
}

// ---------------------------------------------------------------- overview

/// What the bibliography entry says about the paper.
#[derive(Debug, Clone, Default)]
pub struct PaperMeta {
    pub title: String,
    pub authors: String,
    pub year: String,
    pub abstract_: String,
}

pub const OVERVIEW_MAX_WORDS: usize = 180;

fn overview_system() -> String {
    format!(
        "You help a student keep literature notes for their project. You get the text of one academic paper, extracted automatically from its PDF: line breaks, headers and equations may be garbled, and a long paper has its middle left out. Write a short critical overview of it.

Answer with exactly these five lines and nothing else:
Gist: <one sentence on what the paper is about>
Contribution: <what is new>
Method: <how they did it: data, setup, approach>
Findings: <main results, with key numbers when the text gives them>
Limitations: <weaknesses, caveats or open questions>

Rules:
- At most {OVERVIEW_MAX_WORDS} words in total: one or two short sentences per line.
- Plain text. No Markdown, bullet points, headings, introduction or closing remarks.
- Use only what the text says. If something isn't there, write \"Not stated.\" Never invent numbers, names or references.
- Write in the language of the paper."
    )
}

/// Characters of paper text sent at most: the beginning and the end.
pub const MAX_PAPER_CHARS: usize = 48_000;
/// Less for Groq, whose plans limit the tokens a minute (8K–12K on the free plan).
pub const GROQ_MAX_PAPER_CHARS: usize = 24_000;

impl Provider {
    /// Characters of paper text an overview sends at most.
    pub fn max_paper_chars(self) -> usize {
        match self {
            Provider::OpenRouter => MAX_PAPER_CHARS,
            Provider::Groq => GROQ_MAX_PAPER_CHARS,
        }
    }
}
/// Room for the answer, plus a little thinking on models that reason.
const MAX_ANSWER_TOKENS: u32 = 1200;

/// The chat request for an overview.
pub fn overview_request(model: &str, meta: &PaperMeta, text: &str) -> Value {
    let mut user = String::new();
    for (label, value) in [("Title", &meta.title), ("Authors", &meta.authors), ("Year", &meta.year), ("Abstract (from the bibliography)", &meta.abstract_)] {
        if !value.trim().is_empty() {
            user.push_str(&format!("{label}: {}\n", value.trim()));
        }
    }
    user.push_str("\nPaper text:\n<<<\n");
    user.push_str(text);
    user.push_str("\n>>>");
    json!({
        "model": model,
        "messages": [
            { "role": "system", "content": overview_system() },
            { "role": "user", "content": user },
        ],
        "max_tokens": MAX_ANSWER_TOKENS,
        "temperature": 0.2,
        "reasoning": { "effort": "low", "exclude": true },
    })
}

/// The answer's text, tidied by `clean`, and the model that wrote it.
fn parse_chat(v: &Value, asked: &str, clean: fn(&str) -> String) -> Result<(String, String), String> {
    let choice = v.get("choices").and_then(|c| c.get(0)).ok_or("No answer came back.")?;
    let content = choice.pointer("/message/content").and_then(Value::as_str).unwrap_or("");
    let text = clean(without_thinking(content));
    if text.is_empty() {
        let why = match choice.get("finish_reason").and_then(Value::as_str) {
            Some("length") => "The model used up its room before answering. Try again, or pick another model in Settings > AI.",
            Some("content_filter") => "The model's provider refused to answer.",
            _ => "The model sent an empty answer. Try again, or pick another model in Settings > AI.",
        };
        return Err(why.into());
    }
    let model = v.get("model").and_then(Value::as_str).filter(|m| !m.is_empty()).unwrap_or(asked);
    Ok((text, model.to_string()))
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
pub fn chat(access: &Access, body: &Value) -> Result<(String, String), String> {
    let asked = body.get("model").and_then(Value::as_str).unwrap_or(access.provider.default_model()).to_string();
    let start = std::time::Instant::now();
    let reply = post_chat(access, body.clone(), 120)?;
    let (text, used) = parse_chat(&reply, &asked, |s| s.trim().to_string())?;
    log::info!("AI assistant: answer from {used} on {} in {:.1}s", access.provider.name(), start.elapsed().as_secs_f32());
    Ok((text, used))
}

/// Tidy extracted text and keep it to `max` characters: the reference list
/// goes, then the middle of the paper if it is still too long (the last
/// quarter is kept).
pub fn prepare_text_within(raw: &str, max: usize) -> String {
    let mut lines: Vec<&str> = Vec::new();
    for l in raw.lines().map(str::trim) {
        if l.is_empty() && lines.last().is_none_or(|p| p.is_empty()) {
            continue;
        }
        lines.push(l);
    }
    // Drop the references: the last heading named so, in the second half.
    let half = lines.len() / 2;
    if let Some(i) = lines.iter().rposition(|l| is_references_heading(l))
        && i >= half
    {
        lines.truncate(i);
    }
    // Re-join words hyphenated across lines.
    let mut text = String::new();
    for l in lines {
        if text.ends_with('-') && l.starts_with(|c: char| c.is_lowercase()) {
            text.pop();
        } else if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(l);
    }
    let text = text.trim().to_string();
    if text.chars().count() <= max {
        return text;
    }
    let tail = (max / 4).max(1);
    let head_end = text.char_indices().nth(max - tail).map_or(text.len(), |(i, _)| i);
    let tail_start = text.char_indices().rev().nth(tail - 1).map_or(0, |(i, _)| i);
    format!("{}\n\n[… the middle of the paper is left out …]\n\n{}", &text[..head_end], &text[tail_start..])
}

fn is_references_heading(line: &str) -> bool {
    let words = line.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c.is_whitespace()).trim().to_lowercase();
    matches!(words.as_str(), "references" | "bibliography" | "literature cited" | "works cited" | "références" | "bibliographie" | "literatur")
}

// ---------------------------------------------------------------- PDF text

/// The text of a PDF, page by page, as it appears in the content streams.
pub fn pdf_text(path: &Path) -> Result<String, String> {
    use hayro::hayro_interpret::{Context, InterpreterCache, InterpreterSettings, TransformExt, interpret_page};
    use hayro::hayro_syntax::Pdf;
    use hayro::kurbo::Rect;

    let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let pdf = Pdf::new(data).map_err(|e| format!("Couldn't read the PDF: {e:?}"))?;
    let cache = InterpreterCache::new();
    let mut out = String::new();
    for page in pdf.pages().iter() {
        let (w, h) = page.render_dimensions();
        let mut ctx = Context::new(page.initial_transform(true).to_kurbo(), Rect::new(0.0, 0.0, w as f64, h as f64), &cache, page.xref(), InterpreterSettings::default());
        let mut sink = TextSink::default();
        interpret_page(page, &mut ctx, &mut sink);
        out.push_str(sink.text.trim());
        out.push_str("\n\n");
        // Far more than is ever sent.
        if out.len() > 8 * MAX_PAPER_CHARS {
            break;
        }
    }
    if out.split_whitespace().count() < 50 {
        return Err("The PDF has almost no text to read: it may be a scan. Run it through OCR, then attach it again.".into());
    }
    Ok(out)
}

/// A drawing device that keeps only the text, guessing spaces and line
/// breaks from where glyphs land.
#[derive(Default)]
struct TextSink {
    text: String,
    /// Right edge and baseline of the previous glyph, and its font size.
    last: Option<(f64, f64, f64)>,
}

impl TextSink {
    fn push_glyph(&mut self, s: &str, x0: f64, x1: f64, y: f64, em: f64) {
        if s.chars().all(char::is_whitespace) {
            if !self.text.ends_with([' ', '\n']) && !self.text.is_empty() {
                self.text.push(' ');
            }
            self.last = Some((x1, y, em));
            return;
        }
        if let Some((last_x, last_y, last_em)) = self.last {
            let size = em.max(last_em);
            let gap = x0 - last_x;
            if (y - last_y).abs() > 0.5 * size || gap < -2.0 * size {
                self.text.push('\n');
            } else if gap > 0.15 * size && !self.text.ends_with([' ', '\n']) {
                self.text.push(' ');
            }
        }
        self.text.extend(s.chars().filter(|c| !c.is_control()));
        self.last = Some((x1, y, em));
    }
}

impl<'a> hayro::hayro_interpret::Device<'a> for TextSink {
    fn draw_glyph_run(&mut self, run: &hayro::hayro_interpret::font::GlyphRun<'_, 'a>, props: hayro::hayro_interpret::DrawProps<'a>, _: &hayro::hayro_interpret::DrawMode) {
        use hayro::hayro_interpret::font::Glyph;
        use hayro::hayro_interpret::hayro_cmap::BfString;
        use hayro::kurbo::{Point, Shape};
        for g in run.glyphs() {
            let Some(u) = g.as_unicode() else { continue };
            let s = match u {
                BfString::Char(c) => c.to_string(),
                BfString::String(s) => s,
            };
            let m = props.transform * g.transform();
            let [a, b, c, d, _, _] = m.as_coeffs();
            // Glyph space is 1000 units per em.
            let em = (a * d - b * c).abs().sqrt() * 1000.0;
            if em < 1e-3 {
                continue;
            }
            let (gx0, gx1) = match &**g {
                Glyph::Outline(o) => {
                    let bb = o.outline().bounding_box();
                    if bb.width() > 0.0 { (bb.x0, bb.x1) } else { (0.0, 500.0) }
                }
                Glyph::Type3(t) => (0.0, t.advance_width().map_or(500.0, f64::from)),
            };
            let p0 = m * Point::new(gx0, 0.0);
            let p1 = m * Point::new(gx1, 0.0);
            self.push_glyph(&s, p0.x.min(p1.x), p0.x.max(p1.x), p0.y, em);
        }
    }

    fn draw_path(&mut self, _: &hayro::kurbo::BezPath, _: hayro::hayro_interpret::DrawProps<'a>, _: &hayro::hayro_interpret::DrawMode) {}
    fn push_clip_path(&mut self, _: &hayro::hayro_interpret::ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<hayro::hayro_interpret::SoftMask<'a>>, _: hayro::hayro_interpret::BlendMode, _: bool, _: bool) {}
    fn draw_image(&mut self, _: hayro::hayro_interpret::Image<'a, '_>, _: hayro::hayro_interpret::ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

// ---------------------------------------------------------------- settings UI state

/// State of the AI settings section.
#[derive(Default)]
pub struct AiUi {
    pub show_key: bool,
    pub account: Option<Result<KeyInfo, String>>,
    pub account_job: Option<Job<KeyInfo>>,
    pub free_models: Vec<String>,
    pub models_job: Option<Job<Vec<String>>>,
    /// The key the account details were last fetched for.
    pub checked_key: Option<String>,
    /// The models the Groq key can use, and the key they were fetched for.
    pub groq_models: Vec<String>,
    pub groq_models_job: Option<Job<Vec<String>>>,
    pub groq_checked_key: Option<String>,
}

impl AiUi {
    /// Fetch the models the Groq key can use.
    pub fn refresh_groq(&mut self, ctx: &egui::Context, key: String) {
        self.groq_checked_key = Some(key.clone());
        if self.groq_models_job.is_none() {
            self.groq_models_job = Some(Job::spawn(ctx, move || fetch_groq_models(&key)));
        }
    }

    pub fn refresh(&mut self, ctx: &egui::Context, key: String) {
        self.checked_key = Some(key.clone());
        if self.account_job.is_none() {
            self.account_job = Some(Job::spawn(ctx, move || fetch_key_info(&key)));
        }
        if self.models_job.is_none() && self.free_models.is_empty() {
            self.models_job = Some(Job::spawn(ctx, fetch_free_models));
        }
    }

    pub fn poll(&mut self) {
        if let Some(r) = self.account_job.as_ref().and_then(Job::poll) {
            self.account = Some(r);
            self.account_job = None;
        }
        if let Some(r) = self.models_job.as_ref().and_then(Job::poll) {
            // A failed list just leaves the model box to type in.
            self.free_models = r.unwrap_or_default();
            self.models_job = None;
        }
        if let Some(r) = self.groq_models_job.as_ref().and_then(Job::poll) {
            self.groq_models = r.unwrap_or_default();
            self.groq_models_job = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(s.access(), Some(Access { provider: Provider::Groq, key: "gsk_123".into() }));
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
        assert!(parse_reply(g, 500, "<html>").unwrap_err().starts_with("Groq answered with error 500"));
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
}
