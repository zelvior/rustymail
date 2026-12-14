use hmac::{Hmac, Mac};
use sha1::Sha1;
use std::time::{SystemTime, UNIX_EPOCH};

/// 'Rusticator' — a TOTP (RFC 6238) code generator compatible with Google
/// Authenticator. Lets the user hold their 2FA codes on the legacy machine so
/// they never lose access to a 2FA-protected account even if the phone that
/// holds them is lost, upgraded, or offline.
///
/// Shortcut (not a gap): no QR scanning — that needs an image dep + camera,
/// heavy on Win7 32-bit. The user types the base32 secret by hand; the app
/// then mirrors exactly what a scanner would give.
pub fn totp(secret: &str, period: u32, digits: u32) -> Option<String> {
    let period = period.max(1);
    let digits = digits.clamp(4, 8);
    let secret = secret.trim().to_ascii_uppercase();
    let key = base32::decode(base32::Alphabet::RFC4648 { padding: false }, &secret)?;
    if key.is_empty() {
        return None;
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    let counter = now / period as u64;

    let mut mac = Hmac::<Sha1>::new_from_slice(&key).ok()?;
    let mut buf = [0u8; 8];
    buf.copy_from_slice(&counter.to_be_bytes());
    mac.update(&buf);
    let out = mac.finalize().into_bytes();

    // Dynamic truncation (RFC 4226 §5.4).
    let offset = (out[out.len() - 1] & 0x0f) as usize;
    let bin = ((out[offset] & 0x7f) as u32) << 24
        | ((out[(offset + 1) % 20] & 0xff) as u32) << 16
        | ((out[(offset + 2) % 20] & 0xff) as u32) << 8
        | ((out[(offset + 3) % 20] & 0xff) as u32);
    let value = bin % 10u32.pow(digits);
    Some(format!("{value:0>width$}", width = digits as usize))
}

/// Seconds until the current TOTP window rolls over. For the UI countdown.
pub fn seconds_remaining(period: u32) -> u32 {
    let period = period.max(1) as u64;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        % period;
    (period - now) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yields_expected_length() {
        let code = totp("JBSWY3DPEHPK3PXP", 30, 6).unwrap();
        assert_eq!(code.len(), 6);
        assert!(code.chars().all(|c| c.is_ascii_digit()));
    }

    #[test]
    fn rejects_bad_base32() {
        assert!(totp("!!!not-base32!!!", 30, 6).is_none());
    }
}
