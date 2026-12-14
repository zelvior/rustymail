# RustyMail

A lightweight, native GUI IMAP/SMTP mail client for **Windows 7 (32-bit) and
newer**, **Linux**, and **macOS**, written in pure Rust. It behaves like a
minimal Gmail: read your inbox, read messages, compose and send, plus a built‑in
TOTP authenticator (**Rusticator**) so you keep your 2FA codes on the legacy
machine.

## Features

- **Google OAuth2 (PKCE, no secret)** — sign in to Gmail through your browser.
  The refresh token is stored locally so you stay connected; tokens are
  auto‑refreshed on use, so you never lose access.
- **Any IMAP/SMTP provider** — configure a generic account with host/port and
  a password or app‑password.
- **Inbox, read, compose & send** — over blocking TLS (native‑tls), no async
  runtime, which is what makes Windows 7 (32‑bit) support possible.
- **Rusticator (Google Authenticator)** — TOTP (RFC 6238, HMAC‑SHA1) codes from
  a base32 secret, stored in your local config. Copy codes to the clipboard.
  Your 2FA survives a lost phone.

## Building

```sh
cargo build --release
```

On Windows you need the GNU toolchain for the 32‑bit target:

```sh
rustup target add i686-pc-windows-gnu
cargo build --release --target i686-pc-windows-gnu
```

## Config location

- Windows: `%APPDATA%/rustymail/config.json`
- Linux:   `~/.config/rustyMail/config.json` (`dirs::config_dir()`)
- macOS:   `~/Library/Application Support/rustyMail/config.json`

Accounts, OAuth refresh tokens, and TOTP secrets are all persisted there.

## Google OAuth2 setup

1. Create an **OAuth 2.0 Client ID** (type: *Installed application*) in
   [Google Cloud Console](https://console.cloud.google.com/apis/credentials).
2. Add a **loopback redirect URI** such as `http://localhost:8080` (match the
   app's default, or change the port in the Accounts tab).
3. Paste the client ID into RustyMail → **Accounts** → *Sign In with Google*.
4. Authorize the `https://mail.google.com` scope in the browser.

For a non‑Google provider, pick *Generic IMAP/SMTP* and enter your
IMAP/SMTP host, port, and password/app‑password.

## CI

`.github/workflows/build.yml` compiles on Windows, macOS, and Linux
(ubuntu + alpine for 32‑bit), runs the test suite, and uploads per‑platform
installers:

- **Windows 32‑bit** → Inno Setup `RustyMail-Setup-i686.exe` (Win7‑compatible)
- **Windows 64‑bit** → `RustyMail-x86_64.exe`
- **macOS** → `RustyMail-*.dmg`
- **Linux x86_64 / i686** → `RustyMail-<arch>.tar.gz`

The release step creates a git tag + GitHub release and attaches the installers.

## Tests

```sh
cargo test
```
