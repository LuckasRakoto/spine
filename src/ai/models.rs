//! What a provider offers: an OpenRouter key's credits and free requests, and
//! the models to choose from.

use super::*;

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
    let access = Access { provider: or, key: key.to_string(), from_env: false };
    check_sendable(&access)?;
    let resp = agent(20).get(format!("{API}/key")).header("Authorization", format!("Bearer {key}")).call().map_err(network_error(or))?;
    let status = resp.status().as_u16();
    let v = read_reply(or, resp).map_err(|e| with_key_hints(&access, status, e))?;
    parse_key_info(&v)
}

pub(super) fn parse_key_info(v: &Value) -> Result<KeyInfo, String> {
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
    let access = Access { provider: groq, key: key.to_string(), from_env: false };
    check_sendable(&access)?;
    let resp = agent(20).get(format!("{GROQ_API}/models")).header("Authorization", format!("Bearer {key}")).call().map_err(network_error(groq))?;
    let status = resp.status().as_u16();
    Ok(groq_models(&read_reply(groq, resp).map_err(|e| with_key_hints(&access, status, e))?))
}

pub(super) fn groq_models(v: &Value) -> Vec<String> {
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

pub(super) fn free_models(v: &Value) -> Vec<String> {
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
