//! Requests to calendar servers. Addresses are never logged: an iCal link
//! is a secret by itself.

use base64::Engine;
use std::time::Duration;

pub enum Auth<'a> {
    None,
    Basic(&'a str, &'a str),
    Bearer(&'a str),
}

#[derive(Debug)]
pub struct Reply {
    pub status: u16,
    pub body: String,
    /// Where the reply came from, after redirects.
    pub url: String,
}

const MAX_REDIRECTS: usize = 5;
const MAX_BODY: u64 = 32 * 1024 * 1024;

/// Send a request (WebDAV's methods too) and read the reply, whatever its
/// status. Redirects are followed with the same method, and the sign-in goes
/// along only to the same site.
pub fn send(method: &str, address: &str, auth: &Auth, headers: &[(&str, &str)], body: &str) -> Result<Reply, String> {
    let config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .allow_non_standard_methods(true)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .timeout_global(Some(Duration::from_secs(40)))
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let mut address = address.to_string();
    let mut with_auth = true;
    for _ in 0..=MAX_REDIRECTS {
        let mut req = ureq::http::Request::builder().method(method).uri(&address);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        match auth {
            Auth::Basic(user, pass) if with_auth => {
                let pair = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"));
                req = req.header("Authorization", format!("Basic {pair}"));
            }
            Auth::Bearer(token) if with_auth => req = req.header("Authorization", format!("Bearer {token}")),
            _ => {}
        }
        let bad = |_| "The address or sign-in has characters that can't be sent. Paste it again.".to_string();
        let result = if body.is_empty() {
            agent.run(req.body(()).map_err(bad)?)
        } else {
            agent.run(req.body(body.to_string()).map_err(bad)?)
        };
        let mut resp = result.map_err(|e| explain(&address, &e))?;
        let status = resp.status().as_u16();
        if (300..400).contains(&status)
            && let Some(to) = resp.headers().get("location").and_then(|l| l.to_str().ok())
        {
            let next = join(&address, to)?;
            with_auth &= same_site(&address, &next);
            address = next;
            continue;
        }
        let body = resp.body_mut().with_config().limit(MAX_BODY).read_to_string().map_err(|e| explain(&address, &e))?;
        log::debug!("calendar: {method} to {} answered {status} ({} bytes)", host(&address), body.len());
        return Ok(Reply { status, body, url: address });
    }
    Err("The server keeps sending Spine to another address.".into())
}

fn host(address: &str) -> String {
    url::Url::parse(address).ok().and_then(|u| u.host_str().map(String::from)).unwrap_or_else(|| "the server".into())
}

fn explain(address: &str, e: &ureq::Error) -> String {
    log::warn!("calendar: request to {} failed: {e}", host(address));
    match e {
        ureq::Error::Timeout(_) => format!("{} took too long to answer.", host(address)),
        _ => format!("Couldn't reach {}. Check the internet connection.", host(address)),
    }
}

/// `to` (an address or a path) as seen from `from`.
pub fn join(from: &str, to: &str) -> Result<String, String> {
    url::Url::parse(from).and_then(|u| u.join(to)).map(String::from).map_err(|_| "The server sent an address Spine couldn't read.".into())
}

/// Whether a password for `a` may be sent to `b`: the same server, or
/// another of the same domain over https (iCloud's calendars are on
/// p42-caldav.icloud.com and the like).
pub fn same_site(a: &str, b: &str) -> bool {
    let (Ok(a), Ok(b)) = (url::Url::parse(a), url::Url::parse(b)) else { return false };
    if a.origin() == b.origin() {
        return true;
    }
    let icloud = |u: &url::Url| u.scheme() == "https" && u.host_str().is_some_and(|h| h == "icloud.com" || h.ends_with(".icloud.com"));
    icloud(&a) && icloud(&b)
}
