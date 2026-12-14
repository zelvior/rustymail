//! Hand-rolled blocking SMTP over native-tls. `lettre`'s SMTP transport is
//! async-only (tokio/async-std), so a small line-based client is the least
//! code that runs on a Windows 7 32-bit target.
use native_tls::{TlsConnector, TlsStream};
use std::io::{Read, Write};
use std::net::TcpStream;

/// How to authenticate the SMTP session.
pub enum SmtpAuth {
    /// SMTP AUTH LOGIN with a username + password/app-password (generic IMAP/SMTP).
    Login { user: String, password: String },
    /// SMTP AUTH XOAUTH2 with a Google OAuth access token (Gmail sends).
    Xoauth { email: String, access_token: String },
}

/// Send one message over implicit TLS.
pub fn send_message(
    host: &str,
    port: u16,
    auth: &SmtpAuth,
    from: &str,
    to: &str,
    subject: &str,
    body: &str,
) -> Result<(), String> {
    let tls = TlsConnector::builder().build().map_err(|e| e.to_string())?;
    let tcp = TcpStream::connect((host, port)).map_err(|e| e.to_string())?;
    let mut stream =
        tls.connect(host, tcp).map_err(|e| format!("TLS handshake with {host}: {e}"))?;

    // Consume the server's 220 banner.
    step(&mut stream, "", &["2"])?;
    step(&mut stream, "EHLO rustymail\r\n", &["2"])?;

    match auth {
        SmtpAuth::Login { user, password } => {
            let clean = |s: &str| s.replace('\r', "").replace('\n', "");
            let u = base64::encode(clean(user));
            let p = base64::encode(clean(password));
            step(&mut stream, "AUTH LOGIN\r\n", &["3"])?;
            step(&mut stream, &format!("{u}\r\n"), &["3"])?;
            step(&mut stream, &format!("{p}\r\n"), &["2"])?;
        }
        SmtpAuth::Xoauth {
            email,
            access_token,
        } => {
            let blob = format!("user={email}\x01auth=Bearer {access_token}\x01\x01");
            let enc = base64::encode(blob);
            step(&mut stream, "AUTH XOAUTH2\r\n", &["3"])?;
            step(&mut stream, &format!("{enc}\r\n"), &["2"])?;
        }
    }

    step(&mut stream, &format!("MAIL FROM:<{from}>\r\n"), &["2"])?;
    step(&mut stream, &format!("RCPT TO:<{to}>\r\n"), &["2"])?;
    step(&mut stream, "DATA\r\n", &["3"])?;

    let body = dot_stuff(body);
    let data = format!(
        "From: {from}\r\nTo: {to}\r\nSubject: {subject}\r\nDate: {date}\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{body}\r\n.\r\n",
        date = rfc5322_now()
    );
    step(&mut stream, &data, &["2"])?;
    step(&mut stream, "QUIT\r\n", &["2", "5"])?;
    Ok(())
}

/// Send `cmd` (may be empty to just read), then require the response code to
/// start with one of `ok_prefixes`. Returns the raw response.
fn step(s: &mut TlsStream<TcpStream>, cmd: &str, ok_prefixes: &[&str]) -> Result<String, String> {
    if !cmd.is_empty() {
        s.write_all(cmd.as_bytes())
            .and_then(|_| s.flush())
            .map_err(|e| format!("writing {cmd:?}: {e}"))?;
    }
    let resp = read_response(s)?;
    let code: String = resp.chars().take(3).collect();
    if !ok_prefixes.iter().any(|p| code.starts_with(p)) {
        return Err(format!("SMTP rejected {cmd:?}: {resp}"));
    }
    Ok(resp)
}

/// Read a full SMTP response: `NNN-` continuation lines ending in a final
/// line `NNN SP *text CRLF` or the bare `NNN CRLF` terminator. We read to the
/// final line's CRLF so the stream is left clean for the next command.
/// Responses are tiny, so read byte-by-byte.
fn read_response<R: Read>(s: &mut R) -> Result<String, String> {
    let mut out = String::new();
    let mut b = [0u8; 1];
    loop {
        let n = s.read(&mut b).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        let c = b[0];
        out.push(char::from(c));
        if c != b'\n' {
            continue;
        }
        // The line that just finished. A line is final when its 3-digit code
        // is followed by a space (text may follow) or by CRLF (bare
        // terminator, e.g. `334\r\n` for an empty AUTH challenge); `NNN-`
        // lines continue the reply.
        let bs = out.as_bytes();
        let end = bs.len();
        let mut line_start = end - 1; // index of the \n just consumed
        while line_start > 0 && bs[line_start - 1] != b'\n' {
            line_start -= 1;
        }
        let line = &bs[line_start..end - 1];
        let is_code = line.len() >= 3
            && line[0].is_ascii_digit()
            && line[1].is_ascii_digit()
            && line[2].is_ascii_digit();
        // Final line: NNN + space, NNN + CRLF, or a bare NNN at end of input.
        // `NNN-` lines continue the reply.
        if is_code
            && (line.len() == 3 || line[3] == b' ' || line[3] == b'\r')
        {
            return Ok(out);
        }
    }
    Ok(out)
}

/// RFC 5321 §4.5.2 dot-stuffing: prefix lines starting with `.` so the message
/// body can't be confused with the `.` terminator.
fn dot_stuff(body: &str) -> String {
    body.lines()
        .map(|l| {
            if l.starts_with('.') {
                format!(".{l}")
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\r\n")
}

/// Best-effort UTC RFC 5322 Date header. Advisory only; the server stamps the
/// authoritative time. (Shortcut: no local-TZ offset.)
fn rfc5322_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86400) as i64;
    let s = secs % 86400;
    let h = s / 3600;
    let m = (s % 3600) / 60;
    let s2 = s % 60;
    let z = days + 719468;
    let era = z / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - 365 * yoe - yoe / 4 + yoe / 100;
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m2 = if mp < 10 { mp + 3 } else { mp - 9 };
    let y2 = if m2 <= 2 { y + 1 } else { y };
    format!(
        "{d:02} {mname:3} {y2:04} {h:02}:{m:02}:{s2:02} +0000",
        mname = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][
            m2 as usize - 1
        ]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bare_crlf_terminator() {
        // Gmail answers `AUTH XOAUTH2` with a bare `334\r\n` (no space or
        // text) — the old reader never terminated on this and hung the send.
        let mut wire: &[u8] = b"334\r\n";
        let out = read_response(&mut wire).unwrap();
        assert_eq!(out, "334\r\n");
    }

    #[test]
    fn multiline_continuation_ends_on_final_line() {
        // Continuation lines may contain `NNN ` in their text; only a line
        // that *starts* with `NNN SP` / `NNN CRLF` ends the reply.
        let mut wire: &[u8] = b"250-mail\r\n250-OK 250 2.1.0\r\n250 Done\r\n";
        let out = read_response(&mut wire).unwrap();
        assert!(out.ends_with("250 Done\r\n"), "{out:?}");
    }

    #[test]
    fn dot_stuff_prefixes_dot_lines() {
        assert_eq!(dot_stuff(".."), "...");
        assert_eq!(dot_stuff("a\n.b"), "a\r\n..b");
        assert_eq!(dot_stuff("x"), "x");
    }
}
