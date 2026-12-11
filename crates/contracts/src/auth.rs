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
    /// The bus a validator is linked to (007, QRV-008). Only a validator may carry it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bus_id: Option<String>,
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
    /// The bus a validator is linked to; absent for buses and unlinked validators.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bus_id: Option<String>,
    /// On a bus: the passenger capacity in effect, 136 when never changed; absent for validators.
    /// Read-only here, changed by `PUT /api/v1/admin/devices/{id}/capacity` (feature 012).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capacity: Option<i32>,
    /// On a bus: the seated places in effect, 54 when never changed; absent for validators.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seated: Option<i32>,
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
    /// A sign-in refused by the rate limit before its password was checked (AUD-014).
    SignInThrottled,
    PasswordChanged,
    AccountCreated,
    AccountDisabled,
    StaffPasswordSet,
    DeviceRegistered,
    DeviceDisabled,
    DeviceKeyIssued,
    DeviceKeyRevoked,
    /// Staff changes to disruptions (feature 005, DIS-014).
    DisruptionCreated,
    DisruptionEdited,
    DisruptionClosed,
    DisruptionDismissed,
    /// Staff changes to the network (feature 005, NED-006). The full values are in
    /// `network_edits`; the entry carries a [`NetworkEditSummary`] pointing to them.
    NetworkItemCreated,
    NetworkItemEdited,
    NetworkItemRetired,
    /// An administrator changed a bus's passenger capacity (feature 012, OCC-014). Subject kind
    /// `device`; `before` and `after` are `{"capacity", "seated"}`.
    BusCapacityChanged,
    /// Staff changes to ticket types and prices, and voided tickets (feature 010, FR-38).
    TicketTypeCreated,
    TicketTypeEdited,
    TicketVoided,
}

/// The editable values of a disruption, the `before` and `after` of its audit entries (005 R8).
/// At most 20 scopes and 500 characters of description, so an entry stays under the audit log's
/// 4096-byte cap.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisruptionValues {
    pub kind: crate::core_events::DisruptionKind,
    pub status: crate::core_events::DisruptionStatus,
    pub scopes: Vec<crate::core_events::DisruptionScope>,
    pub starts_at: DateTime<Utc>,
    pub ends_at: Option<DateTime<Utc>>,
    pub description: String,
}

/// What kind of network item a network audit entry is about (005 NED-006).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NetworkItemKind {
    Line,
    Stop,
    Variant,
    Timetable,
    Trip,
}

impl NetworkItemKind {
    /// The `subject_kind` stored in `audit_log`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Line => "line",
            Self::Stop => "stop",
            Self::Variant => "variant",
            Self::Timetable => "timetable",
            Self::Trip => "trip",
        }
    }
}

/// The `after` of a network audit entry: which `network_edits` row holds the full values, which
/// fields changed, and a digest of the new values (005 research R8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkEditSummary {
    pub item_kind: NetworkItemKind,
    pub edit_id: i64,
    pub fields: Vec<String>,
    pub sha256: String,
}

/// `actor` and `subject` are ids (account uuid, device id, key uuid). For a failed or
/// throttled sign-in `actor` is a keyed fingerprint of the attempted email (`email#...`),
/// never the email as typed (AUD-013). No `actor` means the system itself acted.
///
/// Specified in `specs/013-audit-and-history/contracts/audit-events.md`. Outside this crate
/// an event can only be built with the constructors below, so `before` and `after` always
/// have one of the fixed shapes of that document and never hold a secret (AUD-006).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SecurityEvent {
    pub occurred_at: DateTime<Utc>,
    pub kind: SecurityEventKind,
    pub actor: Option<String>,
    pub subject: Option<String>,
    /// Role of the acting account, when the actor is an account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_role: Option<Role>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<serde_json::Value>,
    /// Network address of the request; only ever set for an operator or administrator actor
    /// (AUD-015), see [`SecurityEvent::with_address`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
}

/// Longest network address kept on an event.
pub const MAX_EVENT_ADDRESS_LENGTH: usize = 64;

impl SecurityEvent {
    fn new(kind: SecurityEventKind) -> Self {
        Self {
            occurred_at: Utc::now(),
            kind,
            actor: None,
            subject: None,
            actor_role: None,
            before: None,
            after: None,
            address: None,
        }
    }

    fn by_account(mut self, actor: Uuid, role: Role) -> Self {
        self.actor = Some(actor.to_string());
        self.actor_role = Some(role);
        self
    }

    fn about(mut self, subject: impl ToString) -> Self {
        self.subject = Some(subject.to_string());
        self
    }

    /// Replaces the time, for tests that need a known instant.
    pub fn at(mut self, occurred_at: DateTime<Utc>) -> Self {
        self.occurred_at = occurred_at;
        self
    }

    /// Keeps `address` only when the actor is an operator or administrator, and drops the
    /// placeholder `unknown`, empty text and anything longer than
    /// [`MAX_EVENT_ADDRESS_LENGTH`] (AUD-015). Passenger, fingerprint and system events never
    /// carry an address.
    pub fn with_address(mut self, address: &str) -> Self {
        let staff = matches!(self.actor_role, Some(Role::Operator | Role::Admin));
        let address = address.trim();
        let usable = !address.is_empty()
            && address != "unknown"
            && address.len() <= MAX_EVENT_ADDRESS_LENGTH;
        self.address = (staff && usable).then(|| address.to_owned());
        self
    }

    pub fn sign_in(account: Uuid, role: Role) -> Self {
        Self::new(SecurityEventKind::SignIn)
            .by_account(account, role)
            .about(account)
    }

    /// `fingerprint` is the keyed fingerprint of the attempted email; `account` is the
    /// account that email belongs to, when it has one.
    pub fn sign_in_failed(fingerprint: &str, account: Option<Uuid>) -> Self {
        Self::fingerprinted(SecurityEventKind::SignInFailed, fingerprint, account)
    }

    pub fn sign_in_throttled(fingerprint: &str, account: Option<Uuid>) -> Self {
        Self::fingerprinted(SecurityEventKind::SignInThrottled, fingerprint, account)
    }

    fn fingerprinted(kind: SecurityEventKind, fingerprint: &str, account: Option<Uuid>) -> Self {
        let mut event = Self::new(kind);
        event.actor = Some(fingerprint.to_owned());
        event.subject = account.map(|id| id.to_string());
        event
    }

    /// A password is a secret, so the event records that it changed and nothing more.
    pub fn password_changed(account: Uuid, role: Role) -> Self {
        Self::new(SecurityEventKind::PasswordChanged)
            .by_account(account, role)
            .about(account)
    }

    pub fn staff_password_set(admin: Uuid, target: Uuid) -> Self {
        Self::new(SecurityEventKind::StaffPasswordSet)
            .by_account(admin, Role::Admin)
            .about(target)
    }

    /// `actor` is the creator and its role; `None` means the system created the account
    /// (the first administrator). Self-registration passes the new account as its own actor.
    pub fn account_created(actor: Option<(Uuid, Role)>, account: Uuid, role: Role) -> Self {
        let event = Self::new(SecurityEventKind::AccountCreated).about(account);
        let mut event = match actor {
            Some((id, actor_role)) => event.by_account(id, actor_role),
            None => event,
        };
        event.after = Some(serde_json::json!({ "role": role }));
        event
    }

    pub fn account_disabled(admin: Uuid, target: Uuid) -> Self {
        let mut event = Self::new(SecurityEventKind::AccountDisabled)
            .by_account(admin, Role::Admin)
            .about(target);
        event.before = Some(serde_json::json!({ "disabled": false }));
        event.after = Some(serde_json::json!({ "disabled": true }));
        event
    }

    pub fn device_registered(
        admin: Uuid,
        device_id: &str,
        device_type: DeviceType,
        name: &str,
    ) -> Self {
        let mut event = Self::new(SecurityEventKind::DeviceRegistered)
            .by_account(admin, Role::Admin)
            .about(device_id);
        event.after = Some(serde_json::json!({ "device_type": device_type, "name": name }));
        event
    }

    pub fn device_disabled(admin: Uuid, device_id: &str) -> Self {
        let mut event = Self::new(SecurityEventKind::DeviceDisabled)
            .by_account(admin, Role::Admin)
            .about(device_id);
        event.before = Some(serde_json::json!({ "disabled": false }));
        event.after = Some(serde_json::json!({ "disabled": true }));
        event
    }

    /// `key_hint` is the non-secret display prefix, never the key.
    pub fn device_key_issued(admin: Uuid, device_id: &str, key_id: Uuid, key_hint: &str) -> Self {
        let mut event = Self::new(SecurityEventKind::DeviceKeyIssued)
            .by_account(admin, Role::Admin)
            .about(key_id);
        event.after = Some(serde_json::json!({ "device_id": device_id, "key_hint": key_hint }));
        event
    }

    fn staff_disruption(
        kind: SecurityEventKind,
        actor: Uuid,
        role: Role,
        disruption: Uuid,
        before: Option<&DisruptionValues>,
        after: Option<&DisruptionValues>,
    ) -> Self {
        let mut event = Self::new(kind).by_account(actor, role).about(disruption);
        let json = |values: &DisruptionValues| {
            serde_json::to_value(values).expect("disruption values serialise")
        };
        event.before = before.map(json);
        event.after = after.map(json);
        event
    }

    pub fn disruption_created(
        actor: Uuid,
        role: Role,
        disruption: Uuid,
        after: &DisruptionValues,
    ) -> Self {
        Self::staff_disruption(
            SecurityEventKind::DisruptionCreated,
            actor,
            role,
            disruption,
            None,
            Some(after),
        )
    }

    pub fn disruption_edited(
        actor: Uuid,
        role: Role,
        disruption: Uuid,
        before: &DisruptionValues,
        after: &DisruptionValues,
    ) -> Self {
        Self::staff_disruption(
            SecurityEventKind::DisruptionEdited,
            actor,
            role,
            disruption,
            Some(before),
            Some(after),
        )
    }

    pub fn disruption_closed(
        actor: Uuid,
        role: Role,
        disruption: Uuid,
        before: &DisruptionValues,
        after: &DisruptionValues,
    ) -> Self {
        Self::staff_disruption(
            SecurityEventKind::DisruptionClosed,
            actor,
            role,
            disruption,
            Some(before),
            Some(after),
        )
    }

    pub fn disruption_dismissed(
        actor: Uuid,
        role: Role,
        disruption: Uuid,
        before: &DisruptionValues,
        after: &DisruptionValues,
    ) -> Self {
        Self::staff_disruption(
            SecurityEventKind::DisruptionDismissed,
            actor,
            role,
            disruption,
            Some(before),
            Some(after),
        )
    }

    fn staff_network(
        kind: SecurityEventKind,
        actor: Uuid,
        role: Role,
        item_id: &str,
        summary: &NetworkEditSummary,
    ) -> Self {
        let mut event = Self::new(kind).by_account(actor, role).about(item_id);
        event.after = Some(serde_json::to_value(summary).expect("a summary serialises"));
        event
    }

    pub fn network_item_created(
        actor: Uuid,
        role: Role,
        item_id: &str,
        summary: &NetworkEditSummary,
    ) -> Self {
        Self::staff_network(
            SecurityEventKind::NetworkItemCreated,
            actor,
            role,
            item_id,
            summary,
        )
    }

    pub fn network_item_edited(
        actor: Uuid,
        role: Role,
        item_id: &str,
        summary: &NetworkEditSummary,
    ) -> Self {
        Self::staff_network(
            SecurityEventKind::NetworkItemEdited,
            actor,
            role,
            item_id,
            summary,
        )
    }

    pub fn network_item_retired(
        actor: Uuid,
        role: Role,
        item_id: &str,
        summary: &NetworkEditSummary,
    ) -> Self {
        Self::staff_network(
            SecurityEventKind::NetworkItemRetired,
            actor,
            role,
            item_id,
            summary,
        )
    }

    /// `before` and `after` are the `(capacity, seated)` in effect before and after the change
    /// (012 research R10). The subject is the bus's device id.
    pub fn bus_capacity_changed(
        admin: Uuid,
        device_id: &str,
        before: (i32, i32),
        after: (i32, i32),
    ) -> Self {
        let values = |(capacity, seated): (i32, i32)| serde_json::json!({ "capacity": capacity, "seated": seated });
        let mut event = Self::new(SecurityEventKind::BusCapacityChanged)
            .by_account(admin, Role::Admin)
            .about(device_id);
        event.before = Some(values(before));
        event.after = Some(values(after));
        event
    }

    /// `after` is the new type's values (010f). The subject is the ticket type id.
    pub fn ticket_type_created(
        actor: Uuid,
        role: Role,
        ticket_type: &crate::api::StaffTicketType,
    ) -> Self {
        let mut event = Self::new(SecurityEventKind::TicketTypeCreated)
            .by_account(actor, role)
            .about(&ticket_type.id);
        event.after = Some(ticket_type.audit_values());
        event
    }

    pub fn ticket_type_edited(
        actor: Uuid,
        role: Role,
        before: &crate::api::StaffTicketType,
        after: &crate::api::StaffTicketType,
    ) -> Self {
        let mut event = Self::new(SecurityEventKind::TicketTypeEdited)
            .by_account(actor, role)
            .about(&after.id);
        event.before = Some(before.audit_values());
        event.after = Some(after.audit_values());
        event
    }

    /// Nothing about the passenger: the subject is the ticket id.
    pub fn ticket_voided(actor: Uuid, role: Role, ticket_id: Uuid) -> Self {
        let mut event = Self::new(SecurityEventKind::TicketVoided)
            .by_account(actor, role)
            .about(ticket_id);
        event.before = Some(serde_json::json!({ "voided": false }));
        event.after = Some(serde_json::json!({ "voided": true }));
        event
    }

    pub fn device_key_revoked(admin: Uuid, key_id: Uuid) -> Self {
        let mut event = Self::new(SecurityEventKind::DeviceKeyRevoked)
            .by_account(admin, Role::Admin)
            .about(key_id);
        event.before = Some(serde_json::json!({ "revoked": false }));
        event.after = Some(serde_json::json!({ "revoked": true }));
        event
    }
}
