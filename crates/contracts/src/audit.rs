//! Audit log read API v1 (AUD-007, AUD-008, AUD-009): the response of
//! `GET /api/v1/admin/audit`. Specified in
//! `specs/013-audit-and-history/contracts/audit-api.md`. Add fields as optional.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::auth::{Role, SecurityEventKind};

/// Page size when `limit` is not given.
pub const AUDIT_PAGE_DEFAULT_LIMIT: u32 = 50;
/// Largest accepted `limit`.
pub const AUDIT_PAGE_MAX_LIMIT: u32 = 200;
/// Longest accepted `actor` or `subject` filter.
pub const AUDIT_FILTER_MAX_LENGTH: usize = 64;

/// Who did it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditActor {
    /// `account`, `device`, `email_fingerprint` or `system`.
    pub kind: String,
    /// Account uuid, device id or `email#...` fingerprint; absent for `system`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Role of the account when the entry was made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
    /// The email of a staff account or the name of a device. Never set for passengers,
    /// fingerprints or the system.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// What it was done to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditSubject {
    /// `account`, `device` or `device_key`; since 005 also `disruption`, `line`, `stop`, `variant`,
    /// `timetable` and `trip`. 012's `bus_capacity_changed` uses `device`.
    pub kind: String,
    pub id: String,
    /// Same rule as [`AuditActor::label`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditEntryItem {
    pub id: i64,
    pub occurred_at: DateTime<Utc>,
    /// RFC 3339 with the Europe/Lisbon offset in force at that instant (NFR-11).
    pub occurred_at_local: String,
    pub kind: SecurityEventKind,
    pub actor: AuditActor,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<AuditSubject>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<serde_json::Value>,
    /// Only on entries made by staff accounts (AUD-015).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
}

/// One page, newest first. `next_cursor` is absent on the last page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditPage {
    pub items: Vec<AuditEntryItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}
