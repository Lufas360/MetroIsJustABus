//! Identity contract v1 (AUTH-017): roles, session claims, device keys, errors and the
//! request and response bodies of the auth routes. Specified in
//! `specs/002-auth-roles-devices/contracts/`. No crypto lives here; signing and hashing are in
//! `platform` and `core-api`. Add fields as optional or bump [`AUTH_CONTRACT_VERSION`].

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Version of this contract, also carried in every session token as `ver`.
pub const AUTH_CONTRACT_VERSION: u16 = 1;

/// Scheme of the `Authorization` header carrying a session token.
pub const AUTHORIZATION_SCHEME: &str = "Bearer";
/// Header carrying a device key.
pub const DEVICE_KEY_HEADER: &str = "x-device-key";
/// Header carrying the internal service token.
pub const SERVICE_TOKEN_HEADER: &str = "x-service-token";
/// `iss` claim of every session token.
pub const SESSION_ISSUER: &str = "metro-core";
/// Lifetime of a session token.
pub const SESSION_LIFETIME_SECONDS: u64 = 3600;
/// How long a consumer may use the last `valid` outcome while the core is unreachable.
pub const DEVICE_KEY_CACHE_SECONDS: u64 = 120;

/// Error values of `ApiError::error` and their HTTP status.
pub mod error {
    pub const UNAUTHENTICATED: &str = "unauthenticated";
    pub const FORBIDDEN: &str = "forbidden";
    pub const INVALID_CREDENTIALS: &str = "invalid_credentials";
    pub const RATE_LIMITED: &str = "rate_limited";
    pub const EMAIL_TAKEN: &str = "email_taken";
    pub const DEVICE_EXISTS: &str = "device_exists";
    pub const WEAK_PASSWORD: &str = "weak_password";
    pub const INVALID_REQUEST: &str = "invalid_request";
    pub const LAST_ADMIN: &str = "last_admin";
    pub const NOT_FOUND: &str = "not_found";
    pub const DATABASE_UNAVAILABLE: &str = "database_unavailable";

    /// Every error value with its HTTP status.
    pub const ALL: [(&str, u16); 11] = [
        (UNAUTHENTICATED, 401),
        (FORBIDDEN, 403),
        (INVALID_CREDENTIALS, 401),
        (RATE_LIMITED, 429),
        (EMAIL_TAKEN, 409),
        (DEVICE_EXISTS, 409),
        (WEAK_PASSWORD, 422),
        (INVALID_REQUEST, 422),
        (LAST_ADMIN, 409),
        (NOT_FOUND, 404),
        (DATABASE_UNAVAILABLE, 503),
    ];
}

/// Role of an account. A device is not an account, so `device` is not a role.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Passenger,
    Operator,
    Admin,
}

/// Kind of a registered device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceType {
    Bus,
    Validator,
}

/// Claims of a session token (HS256, issuer [`SESSION_ISSUER`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionClaims {
    pub iss: String,
    /// Account id.
    pub sub: Uuid,
    pub role: Role,
    pub iat: u64,
    pub exp: u64,
    pub ver: u16,
}

/// Who a verified request is from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Principal {
    Anonymous,
    Account { id: Uuid, role: Role },
    Device { id: String, device_type: DeviceType },
}

/// Who may call a route. A route without a rule is not served.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Public,
    /// Any signed-in account.
    Account,
    Roles(&'static [Role]),
    Device(&'static [DeviceType]),
    /// Internal token (`X-Service-Token`).
    Service,
}

/// `POST /auth/register` and `POST /auth/login`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisterRequest {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginResponse {
    pub access_token: String,
    /// Always `Bearer`.
    pub token_type: String,
    pub expires_in: u64,
}

/// `GET /auth/me` and the `201` of `POST /auth/register`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeResponse {
    pub id: Uuid,
    pub email: String,
    pub role: Role,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangePasswordRequest {
    pub current_password: String,
    pub new_password: String,
}

/// `POST /admin/staff`; the role is `operator` or `admin`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateStaffRequest {
    pub email: String,
    pub role: Role,
    pub initial_password: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetStaffPasswordRequest {
    pub new_password: String,
}

/// `GET /admin/staff` item and the `201` of `POST /admin/staff`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaffItem {
    pub id: Uuid,
    pub email: String,
    pub role: Role,
    pub disabled: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisterDeviceRequest {
    pub id: String,
    pub name: String,
    pub device_type: DeviceType,
}

/// A key as listed for a device; never carries the key itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceKeyItem {
    pub key_id: Uuid,
    pub key_hint: String,
    pub created_at: DateTime<Utc>,
    pub revoked_at: Option<DateTime<Utc>>,
}

/// `GET /admin/devices` item and the `201` of `POST /admin/devices`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceItem {
    pub id: String,
    pub name: String,
    pub device_type: DeviceType,
    pub disabled: bool,
    pub keys: Vec<DeviceKeyItem>,
}

/// `201` of `POST /admin/devices/{id}/keys`: the only response that carries `key`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueKeyResponse {
    pub key_id: Uuid,
    pub key: String,
    pub key_hint: String,
}

/// `POST /internal/v1/device-keys/verify`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifyKeyRequest {
    pub key: String,
}

/// Outcome of a key verification. `revoked` is also returned for a disabled device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "lowercase")]
pub enum VerifyKeyResponse {
    Valid {
        device_id: String,
        device_type: DeviceType,
    },
    Invalid,
    Revoked {
        device_id: String,
        device_type: DeviceType,
    },
}

/// What happened, for the audit feature (013). Never carries a secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecurityEventKind {
    SignIn,
    SignInFailed,
    PasswordChanged,
    AccountCreated,
    AccountDisabled,
    StaffPasswordSet,
    DeviceRegistered,
    DeviceDisabled,
    DeviceKeyIssued,
    DeviceKeyRevoked,
}

/// `actor` and `subject` are ids (account uuid, device id, key uuid), or the attempted
/// email for a failed sign-in (persisted only by feature 013; logs hash or omit it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityEvent {
    pub occurred_at: DateTime<Utc>,
    pub kind: SecurityEventKind,
    pub actor: Option<String>,
    pub subject: Option<String>,
}
