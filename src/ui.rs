use crate::account::{Job, MailAccount};
use crate::config::{self, Config, Provider, TotpEntry};
use crate::totp;
use crate::worker;
use eframe::egui;

#[derive(PartialEq, Eq, Clone, Copy)]
pub enum Tab {
    Mailbox,
    Compose,
    Rusticator,
    Accounts,
}

pub struct App {
    pub config: Config,
    pub account: MailAccount,
    pub tab: Tab,
    pub compose_to: String,
    pub compose_subject: String,
    pub compose_body: String,
    pub redirect_uri: String,
    pub error: Option<String>,
    pub status: Option<String>,
    pub new_totp: TotpEntry,
}

impl App {
    pub fn new(config: Config) -> Self {
        Self {
            config,
            account: MailAccount::new(),
            tab: Tab::Mailbox,
            compose_to: String::new(),
            compose_subject: String::new(),
            compose_body: String::new(),
            redirect_uri: "http://localhost:8080".into(),
            error: None,
            status: None,
            new_totp: TotpEntry::default(),
        }
    }

    /// An owned copy of the active account so worker calls don't hold a borrow
    /// of `self` across the mutable `self.*` updates that follow.
    fn active(&self) -> Option<config::AccountConfig> {
        self.config.accounts.get(self.account.current).cloned()
    }
}

pub fn install_fonts() {
    // egui ships with built-in fonts; nothing to install.
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Drain finished worker threads.
        if let Some(job_res) = self.account.pump() {
            self.account.busy = false;
            match job_res {
                Ok(Job::MailList(res)) => {
                    self.account.mail = res.headers;
                    if let Some(fresh) = res.oauth {
                        if let Some(acc) = self.config.accounts.get_mut(self.account.current) {
                            acc.oauth = Some(fresh);
                        }
                        config::save(&self.config);
                    }
                    self.status = Some("Mail updated.".into());
                }
                Ok(Job::MailBody(body)) => {
                    self.account.read_body = Some(body);
                }
                Ok(Job::Sent(res)) => {
                    if let Some(fresh) = res.oauth {
                        if let Some(acc) = self.config.accounts.get_mut(self.account.current) {
                            acc.oauth = Some(fresh);
                        }
                        config::save(&self.config);
                    }
                    self.compose_body.clear();
                    self.compose_subject.clear();
                    self.compose_to.clear();
                    self.status = Some("Message sent!".into());
                    self.tab = Tab::Mailbox;
                }
                Ok(Job::AuthDone(auth)) => {
                    if let Some(acc) = self.config.accounts.get_mut(self.account.current) {
                        if acc.email.is_empty() {
                            acc.email = auth.email.clone();
                        }
                        acc.oauth = Some(auth.oauth);
                    }
                    config::save(&self.config);
                    self.status = Some("Google sign-in complete!".into());
                }
                Err(e) => {
                    self.error = Some(e);
                }
            }
        }

        egui::TopBottomPanel::top("top_nav").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("RustyMail");
                ui.separator();
                ui.selectable_value(&mut self.tab, Tab::Mailbox, "📬 Inbox");
                ui.selectable_value(&mut self.tab, Tab::Compose, "✏️ Compose");
                ui.selectable_value(&mut self.tab, Tab::Rusticator, "🔐 Rusticator (2FA)");
                ui.selectable_value(&mut self.tab, Tab::Accounts, "⚙️ Accounts");

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.account.busy {
                        ui.spinner();
                    }
                    if let Some(acc) = self.active() {
                        let label = if acc.email.is_empty() { "(no account)" } else { &acc.email };
                        ui.label(format!("Active: {label}"));
                    }
                });
            });
        });

        egui::TopBottomPanel::bottom("status_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if let Some(err) = &self.error {
                    ui.colored_label(egui::Color32::RED, format!("Error: {err}"));
                } else if let Some(st) = &self.status {
                    ui.label(st);
                } else {
                    ui.label("Ready — Windows 7 (32-bit) and up · Linux · macOS");
                }
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| match self.tab {
            Tab::Mailbox => self.render_mailbox(ui),
            Tab::Compose => self.render_compose(ui),
            Tab::Rusticator => self.render_rusticator(ui),
            Tab::Accounts => self.render_accounts(ui),
        });

        // Keep the TOTP clock countdown ticking.
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
    }
}

impl App {
    fn render_mailbox(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!self.account.busy, egui::Button::new("🔄 Refresh"))
                .clicked()
            {
                if let Some(acc) = self.active() {
                    self.error = None;
                    self.account.busy = true;
                    worker::refresh_mail(&acc, &self.account);
                }
            }
            ui.label(format!("{} messages", self.account.mail.len()));
        });
        ui.separator();

        egui::SidePanel::left("mail_list_panel")
            .resizable(true)
            .default_width(320.0)
            .show_inside(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let mut clicked: Option<usize> = None;
                    for (i, m) in self.account.mail.iter().enumerate() {
                        let is_sel = self.account.selected == Some(i);
                        let sub = if m.subject.is_empty() { "(no subject)" } else { &m.subject };
                        // Unread messages get a leading marker so they pop in the list.
                        let marker = if m.seen { "   " } else { "•  " };
                        let text = format!("{marker}{}\n{}", m.from, sub);
                        if ui.selectable_label(is_sel, text).clicked() {
                            clicked = Some(i);
                        }
                        ui.separator();
                    }
                    if let Some(i) = clicked {
                        let seq = self.account.mail[i].seq;
                        self.account.selected = Some(i);
                        self.account.read_body = None;
                        if let Some(acc) = self.active() {
                            self.account.busy = true;
                            worker::open_mail(&acc, &self.account, seq);
                        }
                    }
                });
            });

        egui::CentralPanel::default().show_inside(ui, |ui| {
            if let Some(sel) = self.account.selected {
                if let Some(m) = self.account.mail.get(sel) {
                    ui.heading(&m.subject);
                    ui.label(format!("From: {}", m.from));
                    ui.label(format!("Date: {}", m.date));
                    ui.separator();
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        if let Some(body) = &self.account.read_body {
                            ui.label(egui::RichText::new(body));
                        } else {
                            ui.spinner();
                            ui.label("Loading message body…");
                        }
                    });
                }
            } else {
                ui.centered_and_justified(|ui| {
                    ui.label("Select a message on the left to read it.");
                });
            }
        });
    }

    fn render_compose(&mut self, ui: &mut egui::Ui) {
        ui.heading("Compose Message");
        ui.separator();

        egui::Grid::new("compose_grid").num_columns(2).show(ui, |ui| {
            ui.label("To:");
            ui.text_edit_singleline(&mut self.compose_to);
            ui.end_row();
            ui.label("Subject:");
            ui.text_edit_singleline(&mut self.compose_subject);
            ui.end_row();
        });

        ui.add_space(8.0);
        ui.label("Body:");
        ui.text_edit_multiline(&mut self.compose_body);
        ui.add_space(8.0);

        if ui
            .add_enabled(
                !self.account.busy && !self.compose_to.trim().is_empty(),
                egui::Button::new("🚀 Send Message"),
            )
            .clicked()
        {
            if let Some(acc) = self.active() {
                self.error = None;
                self.account.busy = true;
                worker::send_mail(
                    &acc,
                    &self.account,
                    self.compose_to.trim().to_string(),
                    self.compose_subject.clone(),
                    self.compose_body.clone(),
                );
            }
        }
    }

    fn render_rusticator(&mut self, ui: &mut egui::Ui) {
        let idx = self.account.current;
        let entries: Vec<TotpEntry> = self
            .config
            .accounts
            .get(idx)
            .map(|a| a.totp.clone())
            .unwrap_or_default();

        ui.heading("🔐 Rusticator — Google Authenticator (TOTP)");
        ui.label(
            "Keep your 2FA codes on this machine so you never lose access to a 2FA-protected \
             account even if the phone holding them is lost, replaced, or offline."
        );
        ui.separator();

        if entries.is_empty() {
            ui.label("No 2FA accounts yet. Add one below.");
        } else {
            egui::ScrollArea::vertical().show(ui, |ui| {
                for (i, entry) in entries.iter().enumerate() {
                    let code = totp::totp(&entry.secret, entry.period, entry.digits)
                        .unwrap_or_else(|| "invalid secret".into());
                    let remaining = totp::seconds_remaining(entry.period);
                    let name = if entry.issuer.is_empty() {
                        entry.account_name.clone()
                    } else {
                        format!("{}: {}", entry.issuer, entry.account_name)
                    };

                    ui.group(|ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.heading(&name);
                                ui.monospace(format!("Code: {code}   (expires in {remaining}s)"));
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button("📋 Copy").clicked() {
                                    ui.output_mut(|o| o.copied_text = code.clone());
                                    self.status = Some("2FA code copied to clipboard!".into());
                                }
                                if ui.button("🗑 Delete").clicked() {
                                    if let Some(a) = self.config.accounts.get_mut(idx) {
                                        if i < a.totp.len() {
                                            a.totp.remove(i);
                                        }
                                    }
                                    config::save(&self.config);
                                }
                            });
                        });
                    });
                    ui.add_space(4.0);
                }
            });
        }

        ui.add_space(12.0);
        ui.separator();
        ui.heading("Add 2FA Account");
        egui::Grid::new("add_totp_grid").num_columns(2).show(ui, |ui| {
            ui.label("Issuer (e.g. Google):");
            ui.text_edit_singleline(&mut self.new_totp.issuer);
            ui.end_row();
            ui.label("Account (email / username):");
            ui.text_edit_singleline(&mut self.new_totp.account_name);
            ui.end_row();
            ui.label("Base32 secret (from the 2FA setup screen):");
            ui.text_edit_singleline(&mut self.new_totp.secret);
            ui.end_row();
        });

        if ui
            .add_enabled(
                !self.new_totp.secret.trim().is_empty(),
                egui::Button::new("➕ Save 2FA Account"),
            )
            .clicked()
        {
            let entry = self.new_totp.clone();
            if let Some(a) = self.config.accounts.get_mut(idx) {
                a.totp.push(entry);
            }
            config::save(&self.config);
            self.new_totp = TotpEntry::default();
            self.status = Some("2FA account saved to Rusticator!".into());
        }
    }

    fn render_accounts(&mut self, ui: &mut egui::Ui) {
        let idx = self.account.current;
        let mut acc = self.config.accounts.get(idx).cloned().unwrap_or_else(|| {
            crate::config::AccountConfig {
                id: idx as u32 + 1,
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
            }
        });

        // Local buffers so the user can retype ports.
        let mut imap_port = acc.imap_port.to_string();
        let mut smtp_port = acc.smtp_port.to_string();

        ui.heading("⚙️ Account Settings");
        ui.label(
            "Configure your Google (OAuth2) or generic IMAP/SMTP account. Google sign-in opens \
             your browser, completes consent, and saves the refresh token so you stay connected."
        );
        ui.separator();

        egui::Grid::new("account_edit_grid").num_columns(2).show(ui, |ui| {
            ui.label("Email address:");
            ui.text_edit_singleline(&mut acc.email);
            ui.end_row();

            ui.label("Provider type:");
            ui.horizontal(|ui| {
                ui.selectable_value(&mut acc.provider, Provider::Google, "Google OAuth2");
                ui.selectable_value(&mut acc.provider, Provider::ImapSmtp, "Generic IMAP/SMTP");
            });
            ui.end_row();

            if acc.provider == Provider::Google {
                ui.label("Google OAuth Client ID:");
                ui.text_edit_singleline(&mut acc.google_client_id);
                ui.end_row();
                ui.label("Callback URI (default):");
                ui.text_edit_singleline(&mut self.redirect_uri);
                ui.end_row();
            } else {
                ui.label("IMAP host:");
                ui.text_edit_singleline(&mut acc.imap_host);
                ui.end_row();
                ui.label("IMAP port:");
                ui.text_edit_singleline(&mut imap_port);
                ui.end_row();
                ui.label("SMTP host:");
                ui.text_edit_singleline(&mut acc.smtp_host);
                ui.end_row();
                ui.label("SMTP port:");
                ui.text_edit_singleline(&mut smtp_port);
                ui.end_row();
                ui.label("Password / app password:");
                ui.text_edit_singleline(&mut acc.password);
                ui.end_row();
            }
        });

        // Commit the edited clone back and persist.
        acc.imap_port = imap_port.parse().unwrap_or(acc.imap_port);
        acc.smtp_port = smtp_port.parse().unwrap_or(acc.smtp_port);
        if idx < self.config.accounts.len() {
            self.config.accounts[idx] = acc.clone();
        } else {
            self.config.accounts.push(acc.clone());
            self.account.current = idx;
        }
        config::save(&self.config);

        // Google sign-in button (uses the committed `acc`, no live `self` borrow).
        if acc.provider == Provider::Google {
            ui.add_space(8.0);
            if let Some(o) = &acc.oauth {
                let secs = (o.expires_at - crate::oauth::now_plus(0)).max(0);
                ui.colored_label(egui::Color32::GREEN, format!("✓ Connected (token valid {secs}s)"));
            } else {
                ui.colored_label(egui::Color32::YELLOW, "Not connected to Google yet.");
            }
            if ui
                .add_enabled(
                    !self.account.busy && !acc.google_client_id.is_empty(),
                    egui::Button::new("🌐 Sign In with Google (browser)"),
                )
                .clicked()
            {
                self.error = None;
                self.account.busy = true;
                worker::sign_in_google(&acc, &self.account, &self.redirect_uri);
            }
        }
    }
}
