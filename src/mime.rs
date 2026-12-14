//! Minimal RFC822 / MIME body extraction. No MIME tree library — just enough
//! to turn an `imap` `RFC822` fetch into readable text: find the body, and if
//! the part is base64 or quoted-printable encoded, decode it; strip html tags
//! when the part is text/html.
pub fn extract_body(raw: &[u8]) -> String {
    let text = String::from_utf8_lossy(raw);

    // Pick a part: prefer text/plain, then text/html, else the whole body.
    let (part, is_html, headers) = if let Some((p, h)) = find_part(&text, "text/plain") {
        (p, false, h)
    } else if let Some((p, h)) = find_part(&text, "text/html") {
        (p, true, h)
    } else {
        (strip_headers(&text), false, String::new())
    };

    let decoded = decode_transfer(&part, &headers);
    if is_html {
        strip_html(&decoded)
    } else {
        decoded
    }
}

/// Locate the body of the MIME part with the given content-type. Returns
/// (part body, headers string) or None.
fn find_part(message: &str, content_type: &str) -> Option<(String, String)> {
    let needle = format!("content-type: {content_type}");
    let lower = message.to_ascii_lowercase();
    let start = lower.find(&needle)?;
    let after = &message[start + needle.len()..];
    let headers_end = after.find("\r\n\r\n")?;
    let headers = &after[..headers_end];
    let body = &after[headers_end + 4..];
    // Cut at the next MIME boundary.
    let end = body.find("\n--").map(|p| p + 1).unwrap_or(body.len());
    Some((body[..end].to_string(), headers.to_string()))
}

fn decode_transfer(part: &str, headers: &str) -> String {
    let low = headers.to_ascii_lowercase();
    let part = part.trim();
    if low.contains("transfer-encoding: base64") {
        let cleaned = part
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '=' | '/'))
            .collect::<String>();
        return base64::decode(&cleaned)
            .ok()
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_else(|| part.to_string());
    }
    if low.contains("transfer-encoding: quoted-printable") {
        return quoted_printable(part);
    }
    part.to_string()
}

fn quoted_printable(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            // Hex escape: =XX
            0x3d if i + 2 < bytes.len() && is_hex(bytes[i + 1]) && is_hex(bytes[i + 2]) => {
                out.push(hex_val(bytes[i + 1]) * 16 + hex_val(bytes[i + 2]));
                i += 3;
            }
            // Soft line break: = at end of line (followed by CRLF or LF)
            0x3d if i + 1 < bytes.len() && (bytes[i + 1] == b'\r' || bytes[i + 1] == b'\n') => {
                // Skip the = and the following CRLF/LF
                i += 1;
                if i < bytes.len() && bytes[i] == b'\r' {
                    i += 1;
                    if i < bytes.len() && bytes[i] == b'\n' {
                        i += 1;
                    }
                } else if i < bytes.len() && bytes[i] == b'\n' {
                    i += 1;
                }
            }
            // Literal CR/LF (not part of a soft line break) -> drop
            0x0a | 0x0d => i += 1,
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Drop the leading RFC822 headers (the part before the first blank line).
fn strip_headers(message: &str) -> String {
    message
        .find("\r\n\r\n")
        .map(|p| message[p + 4..].to_string())
        .unwrap_or_else(|| message.to_string())
}

/// Small html -> text: drop tags, collapse whitespace. Not a renderer.
fn strip_html(input: &str) -> String {
    if !input.contains('<') {
        return input.trim().to_string();
    }
    let mut out = String::new();
    let mut in_tag = false;
    for c in input.chars() {
        match c {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_hex(b: u8) -> bool {
    matches!(b, b'0'..=b'9' | b'a'..=b'f' | b'A'..=b'F')
}

fn hex_val(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        _ => b - b'A' + 10,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_plain_body() {
        let raw = b"From: a@b\r\nTo: c@d\r\n\r\nHello world";
        assert_eq!(extract_body(raw), "Hello world");
    }

    #[test]
    fn decodes_base64_part() {
        // base64 of "Hi there"
        let raw =
            b"MIME-Version: 1.0\r\nContent-Type: text/plain\r\nTransfer-Encoding: base64\r\n\r\nSGkgdGhlcmU=";
        assert!(extract_body(raw).contains("Hi there"));
    }
}
