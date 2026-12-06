use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use uuid::Uuid;

#[derive(Deserialize, Serialize)]
struct Cursor {
    account_id: Uuid,
    sequence: i64,
}

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidCursor;

pub fn derive_key(session_secret: &[u8]) -> [u8; 32] {
    let mut mac =
        HmacSha256::new_from_slice(session_secret).expect("HMAC accepts keys of any length");
    mac.update(b"MetroIsJustABus:notifications:inbox-cursor:v1");
    mac.finalize().into_bytes().into()
}

pub fn encode(account_id: Uuid, sequence: i64, secret: &[u8]) -> String {
    let payload = serde_json::to_vec(&Cursor {
        account_id,
        sequence,
    })
    .expect("cursor serialization cannot fail");
    let encoded = URL_SAFE_NO_PAD.encode(payload);
    let mut mac = HmacSha256::new_from_slice(secret).expect("HMAC accepts keys of any length");
    mac.update(encoded.as_bytes());
    format!(
        "{encoded}.{}",
        URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
    )
}

pub fn decode(value: &str, account_id: Uuid, secret: &[u8]) -> Result<i64, InvalidCursor> {
    let (payload, signature) = value.split_once('.').ok_or(InvalidCursor)?;
    let signature = URL_SAFE_NO_PAD
        .decode(signature)
        .map_err(|_| InvalidCursor)?;
    let mut mac = HmacSha256::new_from_slice(secret).map_err(|_| InvalidCursor)?;
    mac.update(payload.as_bytes());
    mac.verify_slice(&signature).map_err(|_| InvalidCursor)?;
    let decoded = URL_SAFE_NO_PAD.decode(payload).map_err(|_| InvalidCursor)?;
    let cursor: Cursor = serde_json::from_slice(&decoded).map_err(|_| InvalidCursor)?;
    if cursor.account_id != account_id || cursor.sequence <= 0 {
        return Err(InvalidCursor);
    }
    Ok(cursor.sequence)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_is_account_bound_and_authenticated() {
        let account = Uuid::new_v4();
        let token = encode(account, 17, b"test-secret");
        assert_eq!(decode(&token, account, b"test-secret"), Ok(17));
        assert!(decode(&token, Uuid::new_v4(), b"test-secret").is_err());
        assert!(decode(&token, account, b"different-secret").is_err());
        assert!(decode(&format!("{token}x"), account, b"test-secret").is_err());
    }

    #[test]
    fn cursor_key_is_domain_separated_from_the_session_secret() {
        let session_secret = b"test-secret";
        let key = derive_key(session_secret);
        let account = Uuid::new_v4();
        let token = encode(account, 17, &key);

        assert_eq!(decode(&token, account, &key), Ok(17));
        assert!(decode(&token, account, session_secret).is_err());
        assert_ne!(key.as_slice(), session_secret);
    }
}
