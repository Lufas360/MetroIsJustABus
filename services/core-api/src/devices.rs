//! Devices and their keys (AUTH-011..015). This module holds the lookup the access layer uses
//! to turn an `X-Device-Key` into a principal.

use contracts::auth::{DeviceType, Principal};
use platform::auth::Unavailable;
use sha2::{Digest, Sha256};
use sqlx::PgPool;

pub fn key_hash(key: &str) -> Vec<u8> {
    Sha256::digest(key.as_bytes()).to_vec()
}

pub fn parse_device_type(text: &str) -> Option<DeviceType> {
    match text {
        "bus" => Some(DeviceType::Bus),
        "validator" => Some(DeviceType::Validator),
        _ => None,
    }
}

/// An active key on an active device, found by the hash of the presented key.
pub async fn resolve_device(db: &PgPool, key: &str) -> Result<Option<Principal>, Unavailable> {
    let row = sqlx::query_as::<_, (String, String)>(
        "SELECT d.id, d.device_type
         FROM device_keys k JOIN devices d ON d.id = k.device_id
         WHERE k.key_hash = $1 AND k.revoked_at IS NULL AND d.disabled_at IS NULL",
    )
    .bind(key_hash(key))
    .fetch_optional(db)
    .await
    .map_err(|cause| {
        tracing::warn!(error = %cause, "cannot read device key");
        Unavailable
    })?;
    Ok(row.and_then(|(id, device_type)| {
        parse_device_type(&device_type).map(|device_type| Principal::Device { id, device_type })
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_hashes_are_sha256() {
        // SHA-256("abc"), the standard test vector.
        let expected = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let hex: String = key_hash("abc").iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, expected);
    }

    #[test]
    fn device_types_parse_from_their_database_names() {
        assert_eq!(parse_device_type("bus"), Some(DeviceType::Bus));
        assert_eq!(parse_device_type("validator"), Some(DeviceType::Validator));
        assert_eq!(parse_device_type("device"), None);
    }
}
