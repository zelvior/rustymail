//! Hand-rolled Google OAuth2 for a desktop app using **PKCE** (no client
//! secret to ship or steal) plus a one-shot local callback server.
//!
//! Why not the `oauth2` crate: it is reqwest/async-only, which would drag an
//! async runtime + hyper onto a Windows 7 32-bit target. The token exchange is
//! ~30 lines of blocking `ureq`, so the whole app stays async-free and
//! native-tls-only — exactly what legacy-OS support needs.
use rand::RngCore;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use url::form_urlencoded;

const AUTHORIZE: &str = "https://accounts.google.com/o/oauth2/auth";
const TOKEN: &str = "https://oauth2.googleapis.com/token";
const SCOPE: &str = "https://mail.google.com/.all";

pub struct Tokens {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: u64,
}

pub struct Pkce {
    pub verifier: String,
    pub state: String,
}

pub fn new_pkce() -> Pkce {
    let mut v = [0u8; 32];
    let mut s = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut v);
    rand::thread_rng().fill_bytes(&mut s);
    Pkce {
        verifier: base64::encode_config(v, base64::URL_SAFE_NO_PAD),
        state: base64::encode_config(s, base64::URL_SAFE_NO_PAD),
    }
}

fn code_challenge(pkce: &Pkce) -> String {
    let digest = Sha256::digest(pkce.verifier.as_bytes());
    base64::encode_config(digest, base64::URL_SAFE_NO_PAD)
}

/// Build the consent URL for the browser.
pub fn authorize_url(client_id: &str, redirect_uri: &str, pkce: &Pkce) -> String {
    let mut ser = form_urlencoded::Serializer::new(String::new());
    for (k, v) in [
        ("response_type", "code"),
        ("client_id", client_id),
        ("redirect_uri", redirect_uri),
        ("scope", SCOPE),
        ("state", pkce.state.as_str()),
        ("code_challenge", code_challenge(pkce).as_str()),
        ("code_challenge_method", "S256"),
        ("access_type", "offline"),
        ("prompt", "consent"),
    ] {
        ser.append_pair(k, v);
    }
    let base = url::Url::parse(AUTHORIZE).unwrap();
    format!("{base}?{}", ser.finish())
}

/// Open the browser on the consent screen, then block in this thread on a
/// one-shot local HTTP server that captures the redirect `?code=`.
///
/// `redirect_uri` must be a `localhost` port the user registered for their
/// OAuth client in the Google console.
pub fn authorize_and_capture(
    client_id: &str,
    redirect_uri: &str,
    pkce: &Pkce,
) -> Result<String, String> {
    let port = redirect_uri
        .rsplit(':')
        .next()
        .ok_or("redirect_uri must look like http://localhost:PORT")?;
    let addr = format!("127.0.0.1:{port}");
    let listener =
        TcpListener::bind(&addr).map_err(|e| format!("Could not bind callback {addr}: {e}"))?;
    // Accept with a timeout so a cancelled browser flow doesn't hang the UI forever.
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;

    let (tx, rx) = std::sync::mpsc::channel::<Result<String, String>>();
    std::thread::spawn(move || {
        let mut accept_error = None;
        for _ in 0..600 {
            // ~120s total (600 * 200ms)
            match listener.accept() {
                Ok((stream, _)) => {
                    handle_callback(stream, tx);
                    return;
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(200));
                }
                Err(e) => {
                    accept_error = Some(e);
                    break;
                }
            }
        }
        let _ = tx.send(Err(accept_error
            .map(|e| format!("Callback server error: {e}"))
            .unwrap_or_else(|| "Timed out waiting for browser callback (120s)".into())));
    });

    let _ = webbrowser::open(&authorize_url(client_id, redirect_uri, pkce));

    match rx.recv() {
        Ok(Ok(code)) => Ok(code),
        Ok(Err(e)) => Err(e),
        Err(_) => Err("Callback thread died without sending result".into()),
    }
}

fn handle_callback(mut stream: std::net::TcpStream, tx: std::sync::mpsc::Sender<Result<String, String>>) {
    // A stray connection that opens the port and sends nothing (e.g. a
    // port-scan) must not hold the callback worker — and thus the UI's
    // `busy` flag — forever.
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let n = stream.read(&mut chunk).unwrap_or(0);
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() > 8192 {
            break;
        }
    }
    let request = String::from_utf8_lossy(&buf).to_string();
    let path = request
        .lines()
        .next()
        .unwrap_or("")
        .split_whitespace()
        .nth(1)
        .unwrap_or("/");

    let query = url::Url::parse(&format!("http://localhost{path}"))
        .ok()
        .and_then(|u| u.query().map(|s| s.to_string()))
        .unwrap_or_default();
    let mut code: Option<String> = None;
    for kv in query.split('&') {
        if kv.is_empty() {
            continue;
        }
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        if k == "code" {
            code = Some(v.to_string());
        }
    }

    let note = match &code {
        Some(_) => "Signed in. You can close this tab and return to RustyMail.",
        None => "Sign-in did not complete. Try again.",
    };
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\n<html><body><h3>{note}</h3></body></html>"
    );
    let _ = stream.write_all(reply.as_bytes());

    let _ = tx.send(match code {
        Some(c) => Ok(c),
        None => Err("The browser redirect had no ?code= (authorize step failed or was cancelled)"
            .into()),
    });
}

/// Exchange an authorization code for tokens (blocking).
pub fn exchange_code(
    client_id: &str,
    redirect_uri: &str,
    code: &str,
    pkce: &Pkce,
) -> Result<Tokens, String> {
    let mut ser = form_urlencoded::Serializer::new(String::new());
    for (k, v) in [
        ("code", code),
        ("client_id", client_id),
        ("code_verifier", pkce.verifier.as_str()),
        ("grant_type", "authorization_code"),
        ("redirect_uri", redirect_uri),
    ] {
        ser.append_pair(k, v);
    }
    let body = ser.finish();
    let resp = ureq::post(TOKEN)
        .set("Content-Type", "application/x-www-form-urlencoded")
        .set("User-Agent", "RustyMail")
        .send_string(&body)
        .map_err(|e| e.to_string())?;
    parse_tokens(resp)
}

/// Refresh a stored access token (blocking). Google returns a new refresh
/// token only sometimes; when it does we surface it so the caller can persist
/// it, otherwise we keep the existing one.
pub fn refresh_access(client_id: &str, refresh_token: &str) -> Result<Tokens, String> {
    let mut ser = form_urlencoded::Serializer::new(String::new());
    for (k, v) in [
        ("client_id", client_id),
        ("refresh_token", refresh_token),
        ("grant_type", "refresh_token"),
    ] {
        ser.append_pair(k, v);
    }
    let body = ser.finish();
    let resp = ureq::post(TOKEN)
        .set("Content-Type", "application/x-www-form-urlencoded")
        .set("User-Agent", "RustyMail")
        .send_string(&body)
        .map_err(|e| e.to_string())?;
    let tokens = parse_tokens(resp)?;
    Ok(Tokens {
        refresh_token: if tokens.refresh_token.is_empty() {
            refresh_token.to_string()
        } else {
            tokens.refresh_token
        },
        ..tokens
    })
}

fn parse_tokens(resp: ureq::Response) -> Result<Tokens, String> {
    let t: serde_json::Value = resp
        .into_json()
        .map_err(|e| format!("Bad JSON from token endpoint: {e}"))?;
    Ok(Tokens {
        access_token: t["access_token"]
            .as_str()
            .ok_or("no access_token in response")?
            .to_string(),
        refresh_token: t["refresh_token"].as_str().unwrap_or("").to_string(),
        expires_in: t["expires_in"].as_u64().unwrap_or(3600),
    })
}

/// A valid Google access token for `acc`, refreshing through the stored
/// refresh token when the current one is close to expiring. The second value,
/// when `Some`, is the *refreshed* credential set (rotated refresh token,
/// new expiry) that the caller must persist so the user never loses access.
pub fn ensure_google_oauth(
    acc: &crate::config::AccountConfig,
) -> Result<(String, Option<crate::config::OAuth>), String> {
    let o = acc
        .oauth
        .as_ref()
        .ok_or("This Google account isn't signed in. Open Accounts and sign in.")?;
    let now = now_plus(0);
    if o.expires_at > now + 30 {
        return Ok((o.access_token.clone(), None));
    }
    if o.refresh_token.is_empty() {
        return Err("Access token expired and no refresh token is stored. Sign in again.".into());
    }
    let t = refresh_access(&acc.google_client_id, &o.refresh_token)
        .map_err(|e| format!("Token refresh failed ({e}). Sign in again in Accounts."))?;
    let fresh = crate::config::OAuth {
        access_token: t.access_token.clone(),
        refresh_token: t.refresh_token.clone(),
        expires_at: now_plus(t.expires_in),
    };
    Ok((t.access_token, Some(fresh)))
}

pub fn now_plus(secs: u64) -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64 + secs as i64)
        .unwrap_or(0)
}
