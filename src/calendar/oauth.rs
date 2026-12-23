//! Signing in to Google: the browser opens Google's page, which sends its
//! answer back to a port on this computer (OAuth 2.0 for desktop apps, with
//! PKCE). Spine never sees the Google password.

use super::http::{Auth, send};
use super::{Account, GoogleClient};
use base64::Engine;
use serde_json::Value;
use sha2::Digest;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SIGN_IN: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN: &str = "https://oauth2.googleapis.com/token";
const REVOKE: &str = "https://oauth2.googleapis.com/revoke";
/// Reading and writing events, and the list of calendars.
const SCOPE: &str = "https://www.googleapis.com/auth/calendar.events https://www.googleapis.com/auth/calendar.calendarlist.readonly";
const PATIENCE: Duration = Duration::from_secs(300);
pub const EXPIRED: &str = "Google's sign-in has expired or was withdrawn. Link the Google account again.";

pub fn random_text(bytes: usize) -> Result<String, String> {
    let mut b = vec![0; bytes];
    getrandom::fill(&mut b).map_err(|e| format!("No random numbers on this computer: {e}"))?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b))
}

fn form(fields: &[(&str, &str)]) -> String {
    url::form_urlencoded::Serializer::new(String::new()).extend_pairs(fields).finish()
}

/// A sign-in waiting for the browser.
pub struct SignIn {
    listener: TcpListener,
    redirect: String,
    state: String,
    verifier: String,
    client: GoogleClient,
    /// The page to open.
    pub address: String,
}

impl SignIn {
    pub fn start(client: GoogleClient) -> Result<SignIn, String> {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("Could not wait for Google's answer: {e}"))?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let redirect = format!("http://127.0.0.1:{}", listener.local_addr().map_err(|e| e.to_string())?.port());
        let (state, verifier) = (random_text(24)?, random_text(48)?);
        let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(verifier.as_bytes()));
        let query = form(&[
            ("client_id", &client.id),
            ("redirect_uri", &redirect),
            ("response_type", "code"),
            ("scope", SCOPE),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("state", &state),
            ("access_type", "offline"),
            ("prompt", "consent"),
        ]);
        Ok(SignIn { listener, redirect, state, verifier, client, address: format!("{SIGN_IN}?{query}") })
    }

    /// Wait for the browser to come back, then trade its code for a refresh
    /// token. `cancel` stops the wait.
    pub fn finish(self, cancel: &Arc<AtomicBool>) -> Result<String, String> {
        let code = self.wait_for_code(cancel)?;
        let v = token_request(
            TOKEN,
            &[
                ("client_id", &self.client.id),
                ("client_secret", &self.client.secret),
                ("code", &code),
                ("code_verifier", &self.verifier),
                ("grant_type", "authorization_code"),
                ("redirect_uri", &self.redirect),
            ],
        )?;
        v["refresh_token"].as_str().map(String::from).ok_or_else(|| "Google didn't give lasting access. Try again.".into())
    }

    pub(super) fn wait_for_code(&self, cancel: &Arc<AtomicBool>) -> Result<String, String> {
        let start = Instant::now();
        while start.elapsed() < PATIENCE {
            if cancel.load(Ordering::Relaxed) {
                return Err("Cancelled.".into());
            }
            match self.listener.accept() {
                Ok((stream, _)) => {
                    // Browsers also ask for /favicon.ico: keep waiting then.
                    if let Some(answer) = self.answer(stream) {
                        return answer;
                    }
                }
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        }
        Err("Google's page wasn't finished in time. Try again.".into())
    }

    fn answer(&self, mut stream: TcpStream) -> Option<Result<String, String>> {
        stream.set_nonblocking(false).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
        let mut buf = Vec::new();
        let mut piece = [0; 2048];
        while !buf.windows(4).any(|w| w == b"\r\n\r\n") && buf.len() < 32_768 {
            match stream.read(&mut piece) {
                Ok(n) if n > 0 => buf.extend_from_slice(&piece[..n]),
                _ => break,
            }
        }
        let head = String::from_utf8_lossy(&buf);
        let path = head.split_whitespace().nth(1).unwrap_or("");
        let query: HashMap<String, String> = url::Url::parse(&self.redirect).ok()?.join(path).ok()?.query_pairs().into_owned().collect();
        // Only the page this sign-in opened knows the state.
        let ours = query.get("state") == Some(&self.state);
        let result = match (query.get("code"), query.get("error")) {
            (Some(code), _) if ours => Some(Ok(code.clone())),
            (_, Some(e)) if ours => Some(Err(if e == "access_denied" { "Google's page was closed without giving access.".into() } else { format!("Google answered: {e}") })),
            _ => None,
        };
        let (status, text) = match &result {
            Some(Ok(_)) => ("200 OK", "Your Google Calendar is linked. You can close this page and go back to Spine."),
            Some(Err(_)) => ("200 OK", "Spine didn't get access. You can close this page."),
            None => ("404 Not Found", "Nothing here."),
        };
        let page = format!("<!doctype html><meta charset=utf-8><title>Spine</title><body style=\"font:18px system-ui;margin:20vh auto;max-width:28em;text-align:center\">{text}");
        let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len());
        result
    }
}

fn token_request(address: &str, fields: &[(&str, &str)]) -> Result<Value, String> {
    let fields: Vec<(&str, &str)> = fields.iter().copied().filter(|(_, v)| !v.is_empty()).collect();
    let r = send("POST", address, &Auth::None, &[("Content-Type", "application/x-www-form-urlencoded")], &form(&fields))?;
    let v: Value = serde_json::from_str(&r.body).unwrap_or_default();
    if r.status < 400 {
        return Ok(v);
    }
    let code = v["error"].as_str().unwrap_or("");
    log::warn!("Google sign-in: error {} {code}", r.status);
    Err(match code {
        "invalid_grant" => EXPIRED.into(),
        "invalid_client" | "unauthorized_client" => "Google doesn't know this client ID or secret. Check both.".into(),
        _ => format!("Google's sign-in answered with error {} {}", r.status, v["error_description"].as_str().unwrap_or(code)),
    })
}

/// An access token for `a`, renewed when the last one is about to expire.
pub fn access_token(client: Option<&GoogleClient>, a: &Account) -> Result<String, String> {
    static TOKENS: Mutex<Option<HashMap<String, (String, Instant)>>> = Mutex::new(None);
    // Held during the request, so calendars read together ask only once.
    let mut tokens = TOKENS.lock().unwrap_or_else(|e| e.into_inner());
    let tokens = tokens.get_or_insert_default();
    if let Some((t, until)) = tokens.get(&a.secret)
        && Instant::now() < *until
    {
        return Ok(t.clone());
    }
    let client = client.ok_or("Google's client ID is missing. Link the Google account again.")?;
    let address = if a.server.is_empty() { TOKEN.to_string() } else { format!("{}/token", a.server) };
    let v = token_request(&address, &[("client_id", &client.id), ("client_secret", &client.secret), ("grant_type", "refresh_token"), ("refresh_token", &a.secret)])?;
    let token = v["access_token"].as_str().ok_or("Google sent a reply Spine couldn't read.")?.to_string();
    let secs = v["expires_in"].as_u64().unwrap_or(3600).saturating_sub(120);
    tokens.insert(a.secret.clone(), (token.clone(), Instant::now() + Duration::from_secs(secs)));
    Ok(token)
}

/// Give the access back, when the account is unlinked.
pub fn revoke(refresh_token: String) {
    std::thread::spawn(move || {
        let r = send("POST", REVOKE, &Auth::None, &[("Content-Type", "application/x-www-form-urlencoded")], &form(&[("token", &refresh_token)]));
        log::info!("Google access given back: {}", r.is_ok_and(|r| r.status == 200));
    });
}
