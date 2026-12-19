//! AI help through OpenRouter (<https://openrouter.ai>): one API in front of
//! many models, some of them free. Nothing is sent until the user presses an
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

/// AI preferences, shared by every thesis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiSettings {
    pub api_key: String,
    pub model: String,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self { api_key: String::new(), model: DEFAULT_MODEL.into() }
    }
}

impl AiSettings {
    /// The saved key, else the one in the environment.
    pub fn key(&self) -> Option<String> {
        let saved = self.api_key.trim();
        if !saved.is_empty() {
            return Some(saved.to_string());
        }
        std::env::var(KEY_ENV).ok().map(|k| k.trim().to_string()).filter(|k| !k.is_empty())
    }

    pub fn model(&self) -> &str {
        match self.model.trim() {
            "" => DEFAULT_MODEL,
            m => m,
        }
    }
}

// ---------------------------------------------------------------- HTTP

fn agent(timeout_secs: u64) -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        // Read error bodies: OpenRouter explains what went wrong in them.
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(timeout_secs)))
        .build();
    ureq::Agent::new_with_config(config)
}

fn network_error(e: ureq::Error) -> String {
    log::warn!("OpenRouter request failed: {e}");
    format!("Couldn't reach OpenRouter. Check the internet connection. ({e})")
}

/// The JSON of a reply, or OpenRouter's error in plain words.
fn read_reply(mut resp: ureq::http::Response<ureq::Body>) -> Result<Value, String> {
    let status = resp.status().as_u16();
    let body = resp.body_mut().read_to_string().map_err(network_error)?;
    log::debug!("OpenRouter answered {status} ({} bytes)", body.len());
    parse_reply(status, &body).inspect_err(|e| log::warn!("OpenRouter error (HTTP {status}): {e}"))
}

fn parse_reply(status: u16, body: &str) -> Result<Value, String> {
    let Ok(v) = serde_json::from_str::<Value>(body) else {
        return Err(if status >= 400 { format!("OpenRouter answered with error {status}.") } else { "OpenRouter sent a reply Spine couldn't read.".into() });
    };
    // Errors can also come with status 200, when the model's provider fails.
    if let Some(err) = v.get("error") {
        let code = err.get("code").and_then(Value::as_u64).map(|c| c as u16).unwrap_or(status);
        let message = err.get("message").and_then(Value::as_str).unwrap_or("").trim();
        return Err(explain_error(code, message));
    }
    if status >= 400 {
        return Err(explain_error(status, ""));
    }
    Ok(v)
}

fn explain_error(code: u16, message: &str) -> String {
    let plain = match code {
        401 => "OpenRouter didn't accept the API key. Check it in Settings > AI.".to_string(),
        402 => "The OpenRouter account is out of credits. Free models (ending in :free) still work while the balance isn't negative.".to_string(),
        403 => "OpenRouter refused the request (a spending limit or the model's moderation).".to_string(),
        408 => "The model took too long to answer. Try again later.".to_string(),
        429 => format!(
            "Rate limit reached. Free models allow {FREE_PER_MINUTE} requests a minute and {FREE_PER_DAY} a day ({FREE_PER_DAY_WITH_CREDITS} once you've bought 10 credits). Try again later."
        ),
        502 | 503 => "The model is unavailable right now. Try again later or pick another model in Settings > AI.".to_string(),
        _ => format!("OpenRouter answered with error {code}."),
    };
    if message.is_empty() { plain } else { format!("{plain}\n{message}") }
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
    let resp = agent(20).get(format!("{API}/key")).header("Authorization", format!("Bearer {key}")).call().map_err(network_error)?;
    let v = read_reply(resp)?;
    parse_key_info(&v)
}

fn parse_key_info(v: &Value) -> Result<KeyInfo, String> {
    serde_json::from_value(v.get("data").cloned().unwrap_or(Value::Null)).map_err(|e| format!("OpenRouter's key details looked unfamiliar: {e}"))
}

/// Ids of the models that are free right now, the free router first.
pub fn fetch_free_models() -> Result<Vec<String>, String> {
    log::info!("fetching the list of free OpenRouter models");
    let resp = agent(20).get(format!("{API}/models")).call().map_err(network_error)?;
    Ok(free_models(&read_reply(resp)?))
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
        "You help a student keep literature notes for their thesis. You get the text of one academic paper, extracted automatically from its PDF: line breaks, headers and equations may be garbled, and a long paper has its middle left out. Write a short critical overview of it.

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
const TAIL_CHARS: usize = 12_000;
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
    let choice = v.get("choices").and_then(|c| c.get(0)).ok_or("OpenRouter sent no answer.")?;
    let content = choice.pointer("/message/content").and_then(Value::as_str).unwrap_or("");
    let text = clean(content);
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
pub fn write_overview(key: &str, model: &str, meta: &PaperMeta, pdf: &Path) -> Result<AiOverview, String> {
    let start = std::time::Instant::now();
    let text = prepare_text(&pdf_text(pdf).inspect_err(|e| log::warn!("no text from {}: {e}", pdf.display()))?);
    log::info!("AI overview: sending {} characters of {} to {model}", text.len(), pdf.display());
    let body = overview_request(model, meta, &text);
    let resp = agent(180)
        .post(format!("{API}/chat/completions"))
        .header("Authorization", format!("Bearer {key}"))
        .send_json(&body)
        .map_err(network_error)?;
    let (text, used) = parse_chat(&read_reply(resp)?, model, clean_overview)?;
    log::info!("AI overview: answer from {used} in {:.1}s", start.elapsed().as_secs_f32());
    Ok(AiOverview { text, model: used, created: crate::library::now_unix() })
}

/// Send a chat request (`body`, as the assistant builds it) and return the
/// answer, with its line breaks and code blocks, and the model that wrote it.
pub fn chat(key: &str, body: &Value) -> Result<(String, String), String> {
    let asked = body.get("model").and_then(Value::as_str).unwrap_or(DEFAULT_MODEL).to_string();
    let start = std::time::Instant::now();
    let resp = agent(120)
        .post(format!("{API}/chat/completions"))
        .header("Authorization", format!("Bearer {key}"))
        .send_json(body)
        .map_err(network_error)?;
    let (text, used) = parse_chat(&read_reply(resp)?, &asked, |s| s.trim().to_string())?;
    log::info!("AI assistant: answer from {used} in {:.1}s", start.elapsed().as_secs_f32());
    Ok((text, used))
}

/// Tidy extracted text and keep it to [`MAX_PAPER_CHARS`]: the reference list
/// goes, then the middle of the paper if it is still too long.
pub fn prepare_text(raw: &str) -> String {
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
    if text.chars().count() <= MAX_PAPER_CHARS {
        return text;
    }
    let head_end = text.char_indices().nth(MAX_PAPER_CHARS - TAIL_CHARS).map_or(text.len(), |(i, _)| i);
    let tail_start = text.char_indices().rev().nth(TAIL_CHARS - 1).map_or(0, |(i, _)| i);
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
}

impl AiUi {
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_default_to_the_free_router() {
        let s = AiSettings::default();
        assert_eq!(s.model(), DEFAULT_MODEL);
        let s = AiSettings { api_key: "  sk-or-v1-abc  ".into(), model: "  ".into() };
        assert_eq!(s.key().as_deref(), Some("sk-or-v1-abc"));
        assert_eq!(s.model(), DEFAULT_MODEL);
        // Old preference files without the section still load.
        let cfg: crate::config::AppConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(cfg.ai, AiSettings::default());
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
        assert!(parse_reply(401, r#"{"error":{"code":401,"message":"Invalid API key"}}"#).unwrap_err().starts_with("OpenRouter didn't accept the API key"));
        let limited = parse_reply(429, r#"{"error":{"code":429,"message":"Rate limit exceeded"}}"#).unwrap_err();
        assert!(limited.contains("20 requests a minute") && limited.contains("Rate limit exceeded"));
        assert!(parse_reply(200, r#"{"error":{"code":502,"message":"Provider down"}}"#).is_err(), "errors inside a 200 reply");
        assert!(parse_reply(500, "<html>").unwrap_err().contains("500"));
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
        assert_eq!(prepare_text(raw), "Intro\n\nThe example works.\n1 Body\nMore.");
        // A "References" heading early on (a table of contents) is kept.
        assert!(prepare_text("References\na\nb\nc").contains('c'));
        let long: String = "é".repeat(MAX_PAPER_CHARS + 5000);
        let cut = prepare_text(&long);
        assert!(cut.contains("middle of the paper is left out"));
        assert!(cut.chars().count() < MAX_PAPER_CHARS + 100);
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
