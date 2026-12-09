//! Ticket QR and validation API v1 (QRV-001 to QRV-014): the QR token response, the validation
//! request and answer, the staff history and its statistics. Specified in
//! `specs/007-qr-validation/contracts/validation-api.md`. Add fields as optional.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// First part of every token. A different version is an invalid token (research R2).
pub const TOKEN_VERSION: &str = "v1";
/// A token longer than this is `invalid` without any lookup (QRV-002).
pub const TOKEN_MAX_BYTES: usize = 256;
/// A single ride is valid this long from its first validation (FR-18, QRV-004).
pub const VALIDITY_MINUTES: i64 = 60;
/// A rescan on the same bus less than this long after the last journey is the same validation
/// (FR-26, QRV-010).
pub const RESCAN_SECONDS: i64 = 120;
/// Page size when `limit` is not given.
pub const VALIDATION_PAGE_DEFAULT_LIMIT: u32 = 50;
/// Largest accepted `limit`.
pub const VALIDATION_PAGE_MAX_LIMIT: u32 = 200;
/// Longest period the statistics route accepts.
pub const STATS_MAX_DAYS: i64 = 31;
/// Longest accepted `bus_id` filter.
pub const VALIDATION_FILTER_MAX_LENGTH: usize = 64;
/// `403` error value: the validator has no linked bus (QRV-008).
pub const VALIDATOR_NOT_LINKED: &str = "validator_not_linked";

/// `GET /api/v1/tickets/{id}/qr` (QRV-001).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QrResponse {
    pub ticket_id: Uuid,
    pub token: String,
    pub issued_at: DateTime<Utc>,
}

/// Body of `POST /api/v1/validations`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationRequest {
    pub token: String,
}

/// How an accepted validation relates to the ticket's earlier ones (QRV-009, QRV-010).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AcceptedKind {
    /// The first validation; it starts the 60 minute window.
    First,
    /// A later scan inside the window on a different bus (or on the same bus after the rescan
    /// interval); the window does not move.
    Transfer,
    /// The same ticket on the same bus within the rescan interval: the same validation.
    Rescan,
}

/// Why a validation was rejected (QRV-006, FR-28).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RejectionReason {
    Expired,
    /// The ticket was voided by staff (feature 010).
    Used,
    Invalid,
    Unknown,
}

/// The answer of `POST /api/v1/validations`, selected by `result`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum ValidationResponse {
    Accepted {
        kind: AcceptedKind,
        /// For a rescan, the validation it repeats.
        validation_id: i64,
        ticket_id: Uuid,
        validated_at: DateTime<Utc>,
        valid_until: DateTime<Utc>,
        bus_id: String,
    },
    Rejected {
        reason: RejectionReason,
        /// Absent for `invalid` and `unknown` (QRV-015: nothing about the token is echoed).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ticket_id: Option<Uuid>,
        validation_id: i64,
    },
}

/// Kind of a stored validation row (data-model.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValidationKind {
    First,
    Transfer,
    Rescan,
    Rejected,
}

/// Outcome of a stored validation row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Accepted,
    Rejected,
}

/// The kinds that count as journeys; the only kinds the `TicketValidated` event carries.
///
/// For a pass (feature 011, PAS-012) `First` is the first accepted journey and `Transfer`
/// means a later journey on any bus: a pass is never consumed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JourneyKind {
    First,
    Transfer,
}

/// `GET /api/v1/admin/validations` item (QRV-013).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationItem {
    pub id: i64,
    pub occurred_at: DateTime<Utc>,
    /// RFC 3339 with the Europe/Lisbon offset in force at that instant (NFR-11).
    pub occurred_at_local: String,
    pub kind: ValidationKind,
    pub outcome: Outcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<RejectionReason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticket_id: Option<Uuid>,
    pub validator_id: String,
    pub bus_id: String,
    /// Present on a rescan: the validation it repeats.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of_validation_id: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationPage {
    pub items: Vec<ValidationItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

/// `GET /api/v1/tickets/{id}/validations` item (QRV-018, FR-46): one validation of a ticket the
/// caller owns. It leaves out the ticket id (the caller named it), the validator, the repeated
/// validation id and every account or token detail.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnValidationItem {
    pub id: i64,
    pub occurred_at: DateTime<Utc>,
    /// RFC 3339 with the Europe/Lisbon offset in force at that instant (NFR-11).
    pub occurred_at_local: String,
    pub kind: ValidationKind,
    pub outcome: Outcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<RejectionReason>,
    pub bus_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnValidationPage {
    pub items: Vec<OwnValidationItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

/// Counts of rejections by reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RejectedCounts {
    pub expired: u64,
    pub used: u64,
    pub invalid: u64,
    pub unknown: u64,
}

/// `GET /api/v1/admin/validations/stats`. `journeys` is `first + transfer`; rescans are
/// counted apart and are not journeys (research R7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationStats {
    pub from: DateTime<Utc>,
    pub to: DateTime<Utc>,
    pub journeys: u64,
    pub first: u64,
    pub transfer: u64,
    pub rescan: u64,
    pub rejected: RejectedCounts,
}
