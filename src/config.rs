use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Provider {
    Google,
    ImapSmtp,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OAuth {
    pub access_token: String,
    pub refresh_token: String,
    /// Unix epoch seconds the access token expires at.
    pub expires_at: i64,
}

/// One TOTP account shown in 'Rusticator'. Persisted so the user keeps access
/// even if their phone is lost.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TotpEntry {
    pub issuer: String,
    pub account_name: String,
    /// base32 secret (RFC 4648, no padding needed).
    pub secret: String,
    pub period: u32,
    pub digits: u32,
}

impl Default for TotpEntry {
    fn default() -> Self {
        Self {
            issuer: String::new(),
            account_name: String::new(),
            secret: String::new(),
            period: 30,
            digits: 6,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct AccountConfig {
    pub id: u32,
    pub email: String,
    pub provider: Provider,
    /// Present for any account using XOAUTH2 (Google, or generic OAuth providers).
    pub oauth: Option<OAuth>,
    /// Basic-auth password for ImapSmtp providers that don't use OAuth.
    pub password: String,
    pub imap_host: String,
    pub imap_port: u16,
    pub smtp_host: String,
    pub smtp_port: u16,
    /// Google installed-app OAuth client id (from console.cloud.google.com).
    pub google_client_id: String,
    pub totp: Vec<TotpEntry>,
}

#[derive(Serialize, Deserialize)]
pub struct Config {
    pub accounts: Vec<AccountConfig>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            accounts: vec![AccountConfig {
                id: 1,
                email: String::new(),
                provider: Provider::Google,
                oauth: None,
                password: String::new(),
                imap_host: String::new(),
                imap_port: 993,
                smtp_host: String::new(),
                smtp_port: 465,
                google_client_id: String::new(),
                totp: Vec::new(),
            }],
        }
    }
}

pub fn path() -> Option<PathBuf> {
    dirs::config_dir().map(|p| p.join("rustymail").join("config.json"))
}

pub fn load() -> Config {
    match path().and_then(|p| fs::read_to_string(p).ok()) {
        Some(s) => serde_json::from_str(&s).unwrap_or_default(),
        None => Config::default(),
    }
}

pub fn save(cfg: &Config) {
    if let Some(p) = path() {
        if let Some(dir) = p.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(s) = serde_json::to_string_pretty(cfg) {
            let _ = fs::write(p, s);
        }
    }
}
