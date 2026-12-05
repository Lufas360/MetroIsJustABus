//! Devices and their keys (AUTH-011..015): registration, key issue (shown once), revocation,
//! the lookup the access layer uses to turn an `X-Device-Key` into a principal, and the
//! internal verify endpoint other services call.

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Utc};
use contracts::auth::{
    DeviceItem, DeviceKeyItem, DeviceType, IssueKeyResponse, Principal, RegisterDeviceRequest,
    SecurityEvent, VerifyKeyRequest, VerifyKeyResponse, error,
};
use platform::auth::{Caller, PrincipalExt, Unavailable};
use rand::{TryRng, rngs::SysRng};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    AppState,
    accounts::internal_error,
    http::{
        ApiJson, client_address, conflict, database_unavailable, invalid_request,
        is_unique_violation, no_content, not_found, unauthenticated,
    },
    occupancy::rules::DEFAULT_CAPACITY,
    security_events::emit_event,
};

/// Issued keys are `mk_` plus the base64url of 32 random bytes (43 characters).
pub const KEY_PREFIX: &str = "mk_";
/// The first characters of a key kept for display; not secret.
const HINT_LENGTH: usize = 8;
/// Longer presented keys cannot match anything, so they are not looked up.
const MAX_KEY_LENGTH: usize = 256;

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

fn device_type_name(device_type: DeviceType) -> &'static str {
    match device_type {
        DeviceType::Bus => "bus",
        DeviceType::Validator => "validator",
    }
}

/// `^[a-z0-9][a-z0-9-]{1,62}$`
pub fn valid_device_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    (2..=63).contains(&bytes.len())
        && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes[1..]
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.chars().count() <= 100 && !name.chars().any(char::is_control)
}

/// A new key from the operating system's random source.
pub fn generate_key() -> Result<String, rand::rngs::SysError> {
    let mut bytes = [0u8; 32];
    SysRng.try_fill_bytes(&mut bytes)?;
    Ok(format!("{KEY_PREFIX}{}", URL_SAFE_NO_PAD.encode(bytes)))
}

fn key_hint(key: &str) -> String {
    key.chars().take(HINT_LENGTH).collect()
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

fn admin_id(caller: &Caller) -> Option<Uuid> {
    caller.0.account_id()
}

/// The bus a validator was to be linked to is not a registered, enabled bus.
struct BusLinkRefused;

/// `POST /api/v1/admin/devices`
pub async fn register_device(
    State(state): State<AppState>,
    headers: HeaderMap,
    caller: Caller,
    ApiJson(body): ApiJson<RegisterDeviceRequest>,
) -> Response {
    let Some(admin) = admin_id(&caller) else {
        return unauthenticated();
    };
    let name = body.name.trim();
    if !valid_device_id(&body.id) {
        return invalid_request("device id must match ^[a-z0-9][a-z0-9-]{1,62}$");
    }
    if !valid_name(name) {
        return invalid_request("device name must be 1 to 100 characters");
    }
    // QRV-008: only a validator is linked to a bus, and the bus is named by a valid device id.
    if let Some(bus_id) = body.bus_id.as_deref() {
        if body.device_type != DeviceType::Validator {
            return invalid_request("bus_id is only for a validator");
        }
        if !valid_device_id(bus_id) {
            return invalid_request("bus_id must be the id of a registered, enabled bus");
        }
    }
    let result = async {
        let mut tx = state.db.begin().await?;
        if let Some(bus_id) = body.bus_id.as_deref() {
            // The bus row is locked for the transaction, so it cannot be disabled between this
            // check and the insert (research R10).
            let usable: Option<i32> = sqlx::query_scalar(
                "SELECT 1 FROM devices
                 WHERE id = $1 AND device_type = 'bus' AND disabled_at IS NULL FOR SHARE",
            )
            .bind(bus_id)
            .fetch_optional(&mut *tx)
            .await?;
            if usable.is_none() {
                return Ok(Err(BusLinkRefused));
            }
        }
        sqlx::query(
            "INSERT INTO devices (id, device_type, name, created_by, bus_device_id)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(&body.id)
        .bind(device_type_name(body.device_type))
        .bind(name)
        .bind(admin)
        .bind(body.bus_id.as_deref())
        .execute(&mut *tx)
        .await?;
        let event = SecurityEvent::device_registered(admin, &body.id, body.device_type, name)
            .with_address(&client_address(&headers));
        emit_event(state.events.as_ref(), &mut tx, event).await?;
        tx.commit().await?;
        Ok::<_, sqlx::Error>(Ok(()))
    }
    .await;
    match result {
        Ok(Err(BusLinkRefused)) => {
            invalid_request("bus_id must be the id of a registered, enabled bus")
        }
        Ok(Ok(())) => (
            StatusCode::CREATED,
            Json(DeviceItem {
                id: body.id,
                name: name.to_owned(),
                // 012 (T045): a new bus has no capacity change yet, so the default is in effect.
                capacity: (body.device_type == DeviceType::Bus).then_some(DEFAULT_CAPACITY.0),
                seated: (body.device_type == DeviceType::Bus).then_some(DEFAULT_CAPACITY.1),
                device_type: body.device_type,
                disabled: false,
                keys: Vec::new(),
                bus_id: body.bus_id,
            }),
        )
            .into_response(),
        Err(cause) if is_unique_violation(&cause) => {
            conflict(error::DEVICE_EXISTS, "a device with this id already exists")
        }
        Err(cause) => database_unavailable(&cause),
    }
}

/// `(id, name, device_type, disabled_at, bus_device_id, capacity, seated)` of a device.
type DeviceRow = (
    String,
    String,
    String,
    Option<DateTime<Utc>>,
    Option<String>,
    Option<i32>,
    Option<i32>,
);

/// `GET /api/v1/admin/devices`: devices with their keys' hints and states, never a key.
pub async fn list_devices(State(state): State<AppState>) -> Response {
    // 012 (T045): the newest capacity change of each device, if any, in the same statement.
    let devices = sqlx::query_as::<_, DeviceRow>(
        "SELECT d.id, d.name, d.device_type, d.disabled_at, d.bus_device_id, c.capacity, c.seated
         FROM devices d
         LEFT JOIN LATERAL (
             SELECT capacity, seated FROM bus_capacity_changes
             WHERE device_id = d.id ORDER BY effective_from DESC, id DESC LIMIT 1
         ) c ON true
         ORDER BY d.id",
    )
    .fetch_all(&state.db)
    .await;
    let keys = sqlx::query_as::<_, (String, Uuid, String, DateTime<Utc>, Option<DateTime<Utc>>)>(
        "SELECT device_id, id, key_hint, created_at, revoked_at FROM device_keys
         ORDER BY created_at, id",
    )
    .fetch_all(&state.db)
    .await;
    let (devices, keys) = match (devices, keys) {
        (Ok(devices), Ok(keys)) => (devices, keys),
        (Err(cause), _) | (_, Err(cause)) => return database_unavailable(&cause),
    };
    let items: Vec<DeviceItem> = devices
        .into_iter()
        .filter_map(
            |(id, name, device_type, disabled_at, bus_id, capacity, seated)| {
                let device_type = parse_device_type(&device_type)?;
                // On a bus, the values in effect (OCC-012); never on a validator.
                let (capacity, seated) = match device_type {
                    DeviceType::Bus => (
                        Some(capacity.unwrap_or(DEFAULT_CAPACITY.0)),
                        Some(seated.unwrap_or(DEFAULT_CAPACITY.1)),
                    ),
                    DeviceType::Validator => (None, None),
                };
                Some(DeviceItem {
                    bus_id,
                    capacity,
                    seated,
                    keys: keys
                        .iter()
                        .filter(|(device_id, ..)| *device_id == id)
                        .map(
                            |(_, key_id, key_hint, created_at, revoked_at)| DeviceKeyItem {
                                key_id: *key_id,
                                key_hint: key_hint.clone(),
                                created_at: *created_at,
                                revoked_at: *revoked_at,
                            },
                        )
                        .collect(),
                    device_type,
                    disabled: disabled_at.is_some(),
                    id,
                    name,
                })
            },
        )
        .collect();
    Json(items).into_response()
}

/// `POST /api/v1/admin/devices/{id}/disable`: repeating it is `204`.
pub async fn disable_device(
    State(state): State<AppState>,
    headers: HeaderMap,
    caller: Caller,
    Path(id): Path<String>,
) -> Response {
    let Some(admin) = admin_id(&caller) else {
        return unauthenticated();
    };
    let result = async {
        let mut tx = state.db.begin().await?;
        let changed = sqlx::query(
            "UPDATE devices SET disabled_at = now() WHERE id = $1 AND disabled_at IS NULL",
        )
        .bind(&id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        let found = if changed == 1 {
            let event =
                SecurityEvent::device_disabled(admin, &id).with_address(&client_address(&headers));
            emit_event(state.events.as_ref(), &mut tx, event).await?;
            true
        } else {
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM devices WHERE id = $1")
                .bind(&id)
                .fetch_one(&mut *tx)
                .await?
                == 1
        };
        tx.commit().await?;
        Ok::<_, sqlx::Error>(found)
    }
    .await;
    match result {
        Ok(true) => no_content(),
        Ok(false) => not_found("no such device"),
        Err(cause) => database_unavailable(&cause),
    }
}

/// `POST /api/v1/admin/devices/{id}/keys`: not idempotent; the key is returned only here.
pub async fn issue_key(
    State(state): State<AppState>,
    headers: HeaderMap,
    caller: Caller,
    Path(device_id): Path<String>,
) -> Response {
    let Some(admin) = admin_id(&caller) else {
        return unauthenticated();
    };
    let Ok(key) = generate_key() else {
        return internal_error();
    };
    let key_id = Uuid::new_v4();
    let hint = key_hint(&key);
    let result = async {
        let mut tx = state.db.begin().await?;
        let exists = sqlx::query_scalar::<_, i64>("SELECT count(*) FROM devices WHERE id = $1")
            .bind(&device_id)
            .fetch_one(&mut *tx)
            .await?
            == 1;
        if !exists {
            return Ok(false);
        }
        sqlx::query(
            "INSERT INTO device_keys (id, device_id, key_hash, key_hint, created_by)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(key_id)
        .bind(&device_id)
        .bind(key_hash(&key))
        .bind(&hint)
        .bind(admin)
        .execute(&mut *tx)
        .await?;
        let event = SecurityEvent::device_key_issued(admin, &device_id, key_id, &hint)
            .with_address(&client_address(&headers));
        emit_event(state.events.as_ref(), &mut tx, event).await?;
        tx.commit().await?;
        Ok::<_, sqlx::Error>(true)
    }
    .await;
    match result {
        Ok(true) => {
            let mut response = (
                StatusCode::CREATED,
                Json(IssueKeyResponse {
                    key_id,
                    key,
                    key_hint: hint,
                }),
            )
                .into_response();
            response
                .headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            response
        }
        Ok(false) => not_found("no such device"),
        Err(cause) => database_unavailable(&cause),
    }
}

/// `POST /api/v1/admin/device-keys/{key_id}/revoke`: one statement, idempotent.
pub async fn revoke_key(
    State(state): State<AppState>,
    headers: HeaderMap,
    caller: Caller,
    Path(key_id): Path<String>,
) -> Response {
    let Some(admin) = admin_id(&caller) else {
        return unauthenticated();
    };
    let Ok(key_id) = Uuid::parse_str(&key_id) else {
        return not_found("no such key");
    };
    let result = async {
        let mut tx = state.db.begin().await?;
        let changed = sqlx::query(
            "UPDATE device_keys SET revoked_at = now(), revoked_by = $2
             WHERE id = $1 AND revoked_at IS NULL",
        )
        .bind(key_id)
        .bind(admin)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        let found = if changed == 1 {
            let event = SecurityEvent::device_key_revoked(admin, key_id)
                .with_address(&client_address(&headers));
            emit_event(state.events.as_ref(), &mut tx, event).await?;
            true
        } else {
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM device_keys WHERE id = $1")
                .bind(key_id)
                .fetch_one(&mut *tx)
                .await?
                == 1
        };
        tx.commit().await?;
        Ok::<_, sqlx::Error>(found)
    }
    .await;
    match result {
        Ok(true) => no_content(),
        Ok(false) => not_found("no such key"),
        Err(cause) => database_unavailable(&cause),
    }
}

/// `POST /internal/v1/device-keys/verify`: one read decides `valid`, `invalid` or `revoked`.
/// There is no per-address limit: other services call it for every device request.
pub async fn verify_key(
    State(state): State<AppState>,
    ApiJson(body): ApiJson<VerifyKeyRequest>,
) -> Response {
    if body.key.is_empty() || body.key.len() > MAX_KEY_LENGTH {
        return Json(VerifyKeyResponse::Invalid).into_response();
    }
    let row = sqlx::query_as::<_, (String, String, Option<DateTime<Utc>>, Option<DateTime<Utc>>)>(
        "SELECT d.id, d.device_type, k.revoked_at, d.disabled_at
         FROM device_keys k JOIN devices d ON d.id = k.device_id
         WHERE k.key_hash = $1",
    )
    .bind(key_hash(&body.key))
    .fetch_optional(&state.db)
    .await;
    let outcome = match row {
        Ok(None) => VerifyKeyResponse::Invalid,
        Ok(Some((device_id, device_type, revoked_at, disabled_at))) => {
            let Some(device_type) = parse_device_type(&device_type) else {
                return internal_error();
            };
            if revoked_at.is_some() || disabled_at.is_some() {
                VerifyKeyResponse::Revoked {
                    device_id,
                    device_type,
                }
            } else {
                VerifyKeyResponse::Valid {
                    device_id,
                    device_type,
                }
            }
        }
        Err(cause) => return database_unavailable(&cause),
    };
    Json(outcome).into_response()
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

    #[test]
    fn device_ids_follow_the_documented_pattern() {
        for ok in [
            "bus-01",
            "ab",
            "0x",
            "validator-01",
            &format!("a{}", "b".repeat(62)),
        ] {
            assert!(valid_device_id(ok), "{ok}");
        }
        for bad in [
            "",
            "a",
            "-bus",
            "Bus-01",
            "bus_01",
            "bus 01",
            "bus-01\n",
            "bús-01",
            "../x",
            &format!("a{}", "b".repeat(63)),
        ] {
            assert!(!valid_device_id(bad), "{bad:?}");
        }
    }

    #[test]
    fn generated_keys_are_mk_plus_43_url_safe_characters_and_never_repeat() {
        let a = generate_key().unwrap();
        let b = generate_key().unwrap();
        assert_ne!(a, b);
        for key in [a, b] {
            let body = key.strip_prefix("mk_").expect("prefix");
            assert_eq!(body.len(), 43);
            assert!(
                body.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
            );
        }
    }

    #[test]
    fn hints_are_the_first_eight_characters() {
        assert_eq!(key_hint("mk_abcdefghijkl"), "mk_abcde");
        assert_eq!(key_hint("short"), "short");
    }

    #[test]
    fn device_names_are_bounded_and_printable() {
        assert!(valid_name("Bus 09"));
        assert!(!valid_name(""));
        assert!(!valid_name(&"x".repeat(101)));
        assert!(!valid_name("bad\nname"));
    }
}
