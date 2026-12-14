//! Blocking IMAP over a fresh connection per operation. For a lightweight
//! client that's the simplest correct thing: no idle/push, no held socket to
//! keep alive — connect, do the op, drop. (Shortcut: we reconnect per op; a
//! power user hammering "refresh" could reuse one session. Not worth it yet.)
use imap::types::Flag;
use imap::{Authenticator, Client, Session};
use native_tls::{TlsConnector, TlsStream};
use std::net::TcpStream;

type TlsSession = Session<TlsStream<TcpStream>>;

#[derive(Clone)]
pub enum Auth {
    Xoauth { access_token: String },
    Basic { password: String },
}

/// One row in the message list.
pub struct MailHeader {
    pub seq: u32,
    pub subject: String,
    pub from: String,
    pub date: String,
    pub seen: bool,
}

struct XoauthAuthenticator {
    email: String,
    access_token: String,
}

impl Authenticator for XoauthAuthenticator {
    type Response = String;
    fn process(&self, _challenge: &[u8]) -> String {
        format!("user={}\x01auth=Bearer {}\x01\x01", self.email, self.access_token)
    }
}

fn connect_session(host: &str, port: u16, email: &str, auth: &Auth) -> Result<TlsSession, String> {
    let tls = TlsConnector::builder().build().map_err(|e| e.to_string())?;
    let client: Client<TlsStream<TcpStream>> =
        imap::connect((host, port), host, &tls).map_err(|e| e.to_string())?;
    let session = match auth {
        Auth::Xoauth { access_token } => {
            let a = XoauthAuthenticator {
                email: email.to_string(),
                access_token: access_token.clone(),
            };
            client.authenticate("XOAUTH2", &a).map_err(|(e, _)| e.to_string())?
        }
        Auth::Basic { password } => client.login(email, password).map_err(|(e, _)| e.to_string())?,
    };
    Ok(session)
}

/// Fetch the most recent messages in INBOX, newest first.
pub fn list_inbox(
    email: &str,
    auth: &Auth,
    host: &str,
    port: u16,
) -> Result<Vec<MailHeader>, String> {
    let mut session = connect_session(host, port, email, auth)?;
    let mailbox = session.select("INBOX").map_err(|e| e.to_string())?;
    let total = mailbox.exists;
    if total == 0 {
        return Ok(Vec::new());
    }
    let n = 50u32.min(total);
    let start = total - n + 1;
    let set = format!("{start}-{total}");
    let fetches = session
        .fetch(&set, "(FLAGS ENVELOPE UID)")
        .map_err(|e| e.to_string())?;
    let mut out: Vec<MailHeader> = fetches
        .into_iter()
        .map(|f| {
            let seen = f.flags().iter().any(|fl| matches!(fl, Flag::Seen));
            let subject = f
                .envelope()
                .and_then(|e| e.subject)
                .map(|b| String::from_utf8_lossy(b).into_owned())
                .unwrap_or_default();
            // `from` is Option<Vec<Address>>; each Address has mailbox/host as
            // Option<&[u8]>. Inlined so we never have to name the `Address` type.
            let from = f
                .envelope()
                .and_then(|e| e.from.as_ref())
                .and_then(|addrs| addrs.first())
                .map(|a| {
                    let mailbox = a
                        .mailbox
                        .map(|b| String::from_utf8_lossy(b).into_owned())
                        .unwrap_or_default();
                    let host = a
                        .host
                        .map(|b| String::from_utf8_lossy(b).into_owned())
                        .unwrap_or_default();
                    if host.is_empty() {
                        mailbox
                    } else {
                        format!("{mailbox}@{host}")
                    }
                })
                .unwrap_or_default();
            let date = f
                .envelope()
                .and_then(|e| e.date)
                .map(|b| String::from_utf8_lossy(b).into_owned())
                .unwrap_or_default();
            MailHeader {
                seq: f.message,
                subject,
                from,
                date,
                seen,
            }
        })
        .collect();
    out.reverse(); // newest last -> first
    Ok(out)
}

/// Fetch one message's body and return extracted plain text.
pub fn read_body(
    email: &str,
    auth: &Auth,
    host: &str,
    port: u16,
    seq: u32,
) -> Result<String, String> {
    let mut session = connect_session(host, port, email, auth)?;
    session.select("INBOX").map_err(|e| e.to_string())?;
    let s = seq.to_string();
    let fetches = session
        .fetch(&s, "BODY.PEEK[]")
        .map_err(|e| e.to_string())?;
    let raw = fetches
        .into_iter()
        .next()
        .and_then(|f| f.body())
        .map(|b| b.to_vec())
        .unwrap_or_default();
    Ok(crate::mime::extract_body(&raw))
}
