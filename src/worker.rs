//! Background threads for network I/O so the egui thread never blocks. Each
//! job connects over native-tls on its own thread — no async runtime.
use crate::account::{AuthDone, Job, MailAccount, MailListResult, SentResult};
use crate::config::{AccountConfig, OAuth, Provider};
use crate::imapx::{self, Auth};
use crate::oauth;
use crate::smtpx::{self, SmtpAuth};
use std::panic::UnwindSafe;
use std::sync::mpsc;

/// Google accounts only collect a client ID + redirect URI in the UI, so
/// their IMAP/SMTP hosts stay empty — fill the Gmail defaults when absent.
fn effective(acc: &AccountConfig) -> AccountConfig {
    let mut acc = acc.clone();
    if acc.provider == Provider::Google {
        if acc.imap_host.is_empty() {
            acc.imap_host = "imap.gmail.com".into();
        }
        if acc.smtp_host.is_empty() {
            acc.smtp_host = "smtp.gmail.com".into();
        }
    }
    acc
}

/// Run a worker job and deliver the result. A thread panic used to drop the
/// last mpsc sender and leave the UI's `busy` flag stuck forever.
fn run<F>(job: F, tx: &mpsc::Sender<Result<Job, String>>)
where
    F: FnOnce() -> Result<Job, String> + UnwindSafe,
{
    let result = std::panic::catch_unwind(job).unwrap_or_else(|_| {
        Err("A background thread panicked — try again".into())
    });
    let _ = tx.send(result);
}

fn imap_auth(acc: &AccountConfig) -> Result<(Auth, Option<OAuth>), String> {
    if acc.provider == Provider::Google {
        let (token, fresh) = oauth::ensure_google_oauth(acc)?;
        Ok((Auth::Xoauth { access_token: token }, fresh))
    } else {
        Ok((Auth::Basic { password: acc.password.clone() }, None))
    }
}

/// Fetch the newest messages in INBOX.
pub fn refresh_mail(acc: &AccountConfig, acct: &MailAccount) {
    let tx = acct.sender();
    let acc = effective(acc);
    std::thread::spawn(move || {
        run(|| refresh_mail_inner(&acc), &tx);
    });
}

fn refresh_mail_inner(acc: &AccountConfig) -> Result<Job, String> {
    let (auth, fresh) = imap_auth(acc)?;
    let headers = imapx::list_inbox(&acc.email, &auth, &acc.imap_host, acc.imap_port)?;
    Ok(Job::MailList(MailListResult { headers, oauth: fresh }))
}

/// Fetch and open a message body.
pub fn open_mail(acc: &AccountConfig, acct: &MailAccount, seq: u32) {
    let tx = acct.sender();
    let acc = effective(acc);
    std::thread::spawn(move || {
        run(
            || {
                let (auth, _fresh) = imap_auth(&acc)?;
                let body = imapx::read_body(&acc.email, &auth, &acc.imap_host, acc.imap_port, seq)?;
                Ok(Job::MailBody(body))
            },
            &tx,
        );
    });
}

/// Send a compose message via SMTP.
pub fn send_mail(
    acc: &AccountConfig,
    acct: &MailAccount,
    to: String,
    subject: String,
    body: String,
) {
    let tx = acct.sender();
    let acc = effective(acc);
    std::thread::spawn(move || {
        run(|| send_mail_inner(&acc, to, subject, body), &tx);
    });
}

fn send_mail_inner(
    acc: &AccountConfig,
    to: String,
    subject: String,
    body: String,
) -> Result<Job, String> {
    let (smtp_auth, fresh) = match acc.provider {
        Provider::Google => {
            let (token, fresh) = oauth::ensure_google_oauth(acc)?;
            (
                SmtpAuth::Xoauth {
                    email: acc.email.clone(),
                    access_token: token,
                },
                fresh,
            )
        }
        Provider::ImapSmtp => (
            SmtpAuth::Login {
                user: acc.email.clone(),
                password: acc.password.clone(),
            },
            None,
        ),
    };
    smtpx::send_message(
        &acc.smtp_host,
        acc.smtp_port,
        &smtp_auth,
        &acc.email,
        &to,
        &subject,
        &body,
    )?;
    Ok(Job::Sent(SentResult { oauth: fresh }))
}

/// Complete the Google OAuth2 dance for a fresh account.
pub fn sign_in_google(
    acc: &AccountConfig,
    acct: &MailAccount,
    redirect_uri: &str,
) {
    let tx = acct.sender();
    let acc = effective(acc);
    let redirect_uri = redirect_uri.to_string();
    std::thread::spawn(move || {
        run(
            || {
                let pkce = oauth::new_pkce();
                let code = oauth::authorize_and_capture(&acc.google_client_id, &redirect_uri, &pkce)?;
                let tokens = oauth::exchange_code(&acc.google_client_id, &redirect_uri, &code, &pkce)?;
                Ok(Job::AuthDone(AuthDone {
                    email: acc.email.clone(),
                    oauth: OAuth {
                        access_token: tokens.access_token,
                        refresh_token: tokens.refresh_token,
                        expires_at: oauth::now_plus(tokens.expires_in),
                    },
                }))
            },
            &tx,
        );
    });
}
