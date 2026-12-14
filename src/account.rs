use crate::config::OAuth;
use crate::imapx::MailHeader;
use std::sync::mpsc;

/// A finished (or failed) background job. The UI polls this each frame with
/// `try_recv`, so the egui thread never blocks on the network.
///
/// The `oauth` fields carry a *refreshed* Google token back to the UI so it can
/// be re-persisted. This is what keeps the user permanently connected to their
/// Google account: the refresh-token rotation is written back to disk, so they
/// never lose access just because a token aged out.
pub enum Job {
    MailList(MailListResult),
    MailBody(String),
    Sent(SentResult),
    AuthDone(AuthDone),
}

pub struct MailListResult {
    pub headers: Vec<MailHeader>,
    /// Set when the worker refreshed an expired Google token; the UI persists it.
    pub oauth: Option<OAuth>,
}

pub struct SentResult {
    /// Set when the worker refreshed an expired Google token before sending.
    pub oauth: Option<OAuth>,
}

pub struct AuthDone {
    pub email: String,
    pub oauth: OAuth,
}

pub struct MailAccount {
    /// Index into `config.accounts` of the active mailbox.
    pub current: usize,
    pub mail: Vec<MailHeader>,
    /// Index into `mail` of the opened message.
    pub selected: Option<usize>,
    pub read_body: Option<String>,
    /// True while a network job is in flight; disables Refresh/Send buttons.
    pub busy: bool,
    tx: mpsc::Sender<Result<Job, String>>,
    rx: mpsc::Receiver<Result<Job, String>>,
}

impl MailAccount {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            current: 0,
            mail: Vec::new(),
            selected: None,
            read_body: None,
            busy: false,
            tx,
            rx,
        }
    }

    pub fn sender(&self) -> mpsc::Sender<Result<Job, String>> {
        self.tx.clone()
    }

    /// Drain any finished jobs. Call once per egui frame.
    pub fn pump(&mut self) -> Option<Result<Job, String>> {
        let mut last = None;
        loop {
            match self.rx.try_recv() {
                Ok(item) => last = Some(item),
                Err(_) => break,
            }
        }
        last
    }
}
