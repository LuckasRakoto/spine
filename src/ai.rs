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

mod chat;
mod http;
mod models;
mod pdf_text;

use http::{agent, network_error, with_key_hints, check_sendable, read_reply, error_of, post_chat, send_chat, without_thinking};

pub(crate) use chat::{write_overview, chat, test_key};
pub(crate) use http::{key_problem, visible_answer};
pub(crate) use models::{KeyInfo, fetch_key_info, fetch_free_models, fetch_groq_models};
pub(crate) use pdf_text::pdf_text;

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

    /// What every key of the provider starts with.
    pub fn key_prefix(self) -> &'static str {
        match self {
            Provider::OpenRouter => "sk-or-",
            Provider::Groq => "gsk_",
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
    /// The key came from the environment variable, not Settings > AI.
    pub from_env: bool,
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
        let saved = match self.provider {
            Provider::OpenRouter => self.api_key.trim(),
            Provider::Groq => self.groq_key.trim(),
        };
        let from_env = saved.is_empty();
        self.key().map(|key| Access { provider: self.provider, key, from_env })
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

// ---------------------------------------------------------------- key & limits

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
/// How much one chat request can hold, in tokens (about 4 characters of
/// English each), before it is likely to be refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// Above this, warn: some models or plans won't take it.
    pub warn: usize,
    /// Above this, it will most likely be refused.
    pub max: usize,
}

impl Provider {
    pub fn budget(self) -> Budget {
        match self {
            // Groq's free plan allows 6,000–12,000 tokens a minute per model,
            // question and answer together.
            Provider::Groq => Budget { warn: 4_000, max: 6_000 },
            // Free models on OpenRouter read 32K tokens or more; some less.
            Provider::OpenRouter => Budget { warn: 16_000, max: 32_000 },
        }
    }

    /// What `budget().max` stands for, in a sentence.
    pub fn budget_reason(self) -> &'static str {
        match self {
            Provider::Groq => "Groq's free plan takes about 6,000 tokens a minute for most models, question and answer together.",
            Provider::OpenRouter => "Many free models on OpenRouter read at most about 32,000 tokens at a time.",
        }
    }
}

/// Tokens in `chars` characters of text, roughly (LaTeX and non-English
/// text use a few more).
pub fn estimate_tokens(chars: usize) -> usize {
    chars.div_ceil(4)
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
    /// Why the Groq key couldn't list the models (a refused key, often).
    pub groq_error: Option<String>,
    /// "Test key": the request on its way, and what came back.
    pub test_job: Option<Job<String>>,
    pub test_result: Option<Result<String, String>>,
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

    /// Send a tiny question with the key and model.
    pub fn test(&mut self, ctx: &egui::Context, access: Access, model: String) {
        self.test_result = None;
        self.test_job = Some(Job::spawn(ctx, move || test_key(&access, &model)));
    }

    pub fn poll(&mut self) {
        if let Some(r) = self.test_job.as_ref().and_then(Job::poll) {
            self.test_result = Some(r);
            self.test_job = None;
        }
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
            self.groq_error = r.as_ref().err().cloned();
            self.groq_models = r.unwrap_or_default();
            self.groq_models_job = None;
        }
    }
}

#[cfg(test)]
mod tests;
