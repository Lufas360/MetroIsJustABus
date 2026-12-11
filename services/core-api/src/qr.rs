//! The signed QR token of a ticket (QRV-001, QRV-002, FR-23). Format and reasoning:
//! `specs/007-qr-validation/research.md` R2.
//!
//! `v1.<ticket id>.<issued at>.<signature>`: the lowercase hyphenated ticket uuid, the ticket's
//! issue time in whole Unix seconds, and the unpadded base64url of
//! `HMAC-SHA256(secret, "v1." + ticket id + "." + issued at)`. The token proves a ticket was
//! issued by this system; it says nothing about whether the ticket may be used now.
//!
//! Everything here is pure: no clock, no database. A rejected token reports no reason, so a
//! caller cannot tell which check failed (QRV-015).

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use contracts::validation::{TOKEN_MAX_BYTES, TOKEN_VERSION};
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

/// The token is not one this system signed. Carries no detail on purpose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidToken;

fn mac(secret: &[u8]) -> HmacSha256 {
    HmacSha256::new_from_slice(secret).expect("HMAC accepts any key length")
}

fn signed_part(ticket_id: Uuid, issued_at: i64) -> String {
    format!("{TOKEN_VERSION}.{}.{issued_at}", ticket_id.hyphenated())
}

/// Builds the token for a ticket. `issued_at` is Unix seconds.
pub fn sign(secret: &[u8], ticket_id: Uuid, issued_at: i64) -> String {
    let part = signed_part(ticket_id, issued_at);
    let mut mac = mac(secret);
    mac.update(part.as_bytes());
    let signature = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
    format!("{part}.{signature}")
}

/// Checks the shape and the signature and returns the ticket id and issue time it names.
/// The comparison is constant-time (`verify_slice`); an over-long token is refused before any
/// HMAC work.
pub fn parse_and_verify(secret: &[u8], token: &str) -> Result<(Uuid, i64), InvalidToken> {
    if token.len() > TOKEN_MAX_BYTES {
        return Err(InvalidToken);
    }
    let parts: Vec<&str> = token.split('.').collect();
    let [version, id, issued_at, signature] = parts.as_slice() else {
        return Err(InvalidToken);
    };
    if *version != TOKEN_VERSION {
        return Err(InvalidToken);
    }
    // Exactly one spelling of each field, so a token has one valid form.
    let ticket_id = Uuid::parse_str(id).map_err(|_| InvalidToken)?;
    if ticket_id.hyphenated().to_string() != *id {
        return Err(InvalidToken);
    }
    if issued_at.is_empty() || !issued_at.bytes().all(|b| b.is_ascii_digit()) {
        return Err(InvalidToken);
    }
    let issued_at_unix: i64 = issued_at.parse().map_err(|_| InvalidToken)?;
    if issued_at_unix.to_string() != *issued_at {
        return Err(InvalidToken);
    }
    let signature = URL_SAFE_NO_PAD
        .decode(signature)
        .map_err(|_| InvalidToken)?;
    let mut mac = mac(secret);
    mac.update(signed_part(ticket_id, issued_at_unix).as_bytes());
    mac.verify_slice(&signature).map_err(|_| InvalidToken)?;
    Ok((ticket_id, issued_at_unix))
}

/// `HMAC-SHA256(secret, token)`: stored instead of the token to detect an idempotency key reused
/// with another token (research R6). Never reveals the token.
pub fn fingerprint(secret: &[u8], token: &str) -> [u8; 32] {
    let mut mac = mac(secret);
    mac.update(token.as_bytes());
    mac.finalize().into_bytes().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &[u8] = b"a-test-qr-signing-secret-of-32-bytes!!";
    const OTHER: &[u8] = b"another-qr-signing-secret-of-32-bytes!";

    fn ticket() -> Uuid {
        Uuid::parse_str("0b6f6a52-27c1-4d5b-9a8e-0b6a0e7b5f11").unwrap()
    }

    #[test]
    fn a_signed_token_round_trips() {
        let token = sign(SECRET, ticket(), 1_763_284_800);
        assert!(token.starts_with("v1.0b6f6a52-27c1-4d5b-9a8e-0b6a0e7b5f11.1763284800."));
        assert!(token.len() <= TOKEN_MAX_BYTES);
        assert_eq!(
            parse_and_verify(SECRET, &token),
            Ok((ticket(), 1_763_284_800))
        );
    }

    #[test]
    fn the_same_inputs_give_the_same_token() {
        assert_eq!(sign(SECRET, ticket(), 5), sign(SECRET, ticket(), 5));
        assert_ne!(sign(SECRET, ticket(), 5), sign(SECRET, ticket(), 6));
        assert_ne!(sign(SECRET, ticket(), 5), sign(OTHER, ticket(), 5));
    }

    #[test]
    fn the_token_names_only_the_ticket_the_time_and_the_signature() {
        let token = sign(SECRET, ticket(), 1_763_284_800);
        let parts: Vec<&str> = token.split('.').collect();
        assert_eq!(parts.len(), 4);
        assert_eq!(parts[0], "v1");
        assert_eq!(parts[1], ticket().to_string());
        assert_eq!(parts[2], "1763284800");
        assert_eq!(parts[3].len(), 43, "unpadded base64url of 32 bytes");
    }

    #[test]
    fn a_wrong_secret_is_invalid() {
        let token = sign(SECRET, ticket(), 1_763_284_800);
        assert_eq!(parse_and_verify(OTHER, &token), Err(InvalidToken));
    }

    #[test]
    fn an_altered_id_time_version_or_signature_is_invalid() {
        let token = sign(SECRET, ticket(), 1_763_284_800);
        let other_id = Uuid::parse_str("0b6f6a52-27c1-4d5b-9a8e-0b6a0e7b5f12").unwrap();
        let altered = [
            token.replacen(
                "0b6f6a52-27c1-4d5b-9a8e-0b6a0e7b5f11",
                &other_id.to_string(),
                1,
            ),
            token.replacen(".1763284800.", ".1763284801.", 1),
            token.replacen("v1.", "v2.", 1),
            {
                let mut chars: Vec<char> = token.chars().collect();
                let last = chars.len() - 1;
                chars[last] = if chars[last] == 'A' { 'B' } else { 'A' };
                chars.into_iter().collect()
            },
        ];
        for token in altered {
            assert_eq!(
                parse_and_verify(SECRET, &token),
                Err(InvalidToken),
                "{token}"
            );
        }
    }

    #[test]
    fn every_single_character_mutation_of_a_token_is_invalid() {
        // SC-004: at least 20 variants, here every position with every other character of the
        // base64url alphabet plus the separator, so a mutation that touches only unused
        // trailing bits of the signature is caught too.
        let token = sign(SECRET, ticket(), 1_763_284_800);
        let alphabet: Vec<char> =
            "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_."
                .chars()
                .collect();
        let mut tried = 0;
        for index in 0..token.len() {
            let original = token.as_bytes()[index] as char;
            for &candidate in &alphabet {
                if candidate == original {
                    continue;
                }
                let mut mutated: Vec<char> = token.chars().collect();
                mutated[index] = candidate;
                let mutated: String = mutated.into_iter().collect();
                assert_eq!(
                    parse_and_verify(SECRET, &mutated),
                    Err(InvalidToken),
                    "position {index} changed to {candidate}: {mutated}"
                );
                tried += 1;
            }
        }
        assert!(tried > 20);
    }

    #[test]
    fn malformed_tokens_are_invalid() {
        let good = sign(SECRET, ticket(), 1_763_284_800);
        let signature = good.rsplit('.').next().unwrap();
        let over_long = format!("{good}{}", "A".repeat(TOKEN_MAX_BYTES));
        let cases = [
            String::new(),
            "not-a-token".into(),
            "v1".into(),
            "v1..".into(),
            "v1...".into(),
            format!("v1.{}.1763284800", ticket()),
            format!("v1.{}.1763284800.{signature}.extra", ticket()),
            format!("v1.not-a-uuid.1763284800.{signature}"),
            // uppercase and simple forms of the same uuid are a different spelling
            format!(
                "v1.{}.1763284800.{signature}",
                ticket().to_string().to_uppercase()
            ),
            format!("v1.{}.1763284800.{signature}", ticket().simple()),
            format!("v1.{}.abc.{signature}", ticket()),
            format!("v1.{}.-5.{signature}", ticket()),
            format!("v1.{}.+5.{signature}", ticket()),
            format!("v1.{}.01763284800.{signature}", ticket()),
            format!("v1.{}.99999999999999999999.{signature}", ticket()),
            format!("v1.{}.1763284800.", ticket()),
            format!("v1.{}.1763284800.***", ticket()),
            format!("v1.{}.1763284800.{signature}=", ticket()),
            over_long,
            "\u{fffd}\u{fffd}.\u{fffd}.\u{fffd}.\u{fffd}".into(),
        ];
        for case in cases {
            assert_eq!(
                parse_and_verify(SECRET, &case),
                Err(InvalidToken),
                "{:?}",
                &case[..case.len().min(80)]
            );
        }
    }

    #[test]
    fn a_token_over_the_limit_is_invalid() {
        // No token made by `sign` can be over the limit, so this is not observable as a different
        // answer: the length check only avoids splitting and hashing hostile input, and a test
        // cannot tell it apart from the later checks (a removed check survives a mutation run).
        let padded = format!(
            "v1.{}.{}.{}",
            ticket(),
            "1".repeat(TOKEN_MAX_BYTES),
            "A".repeat(43)
        );
        assert!(padded.len() > TOKEN_MAX_BYTES);
        assert_eq!(parse_and_verify(SECRET, &padded), Err(InvalidToken));
    }

    #[test]
    fn the_fingerprint_depends_on_the_token_and_the_secret_and_hides_the_token() {
        let a = fingerprint(SECRET, "token-a");
        assert_eq!(a, fingerprint(SECRET, "token-a"));
        assert_ne!(a, fingerprint(SECRET, "token-b"));
        assert_ne!(a, fingerprint(OTHER, "token-a"));
        assert!(!a.windows(7).any(|window| window == b"token-a"));
    }
}
