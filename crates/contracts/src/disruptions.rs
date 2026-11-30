//! Disruptions HTTP API, version 1 (feature 005; FR-02, FR-14, FR-37). Specified in
//! `specs/005-disruptions/contracts/http-api.md`. Adding optional fields is compatible; removing or
//! renaming one is a breaking change.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub use crate::core_events::{DisruptionKind, DisruptionScope, DisruptionSource, DisruptionStatus};

/// At most this many scopes per disruption (DIS-008).
pub const MAX_SCOPES: usize = 20;
/// Longest description, in characters (DIS-008, DIS-025). Control characters other than a
/// newline are refused, so a description is at most 2000 bytes of JSON in an audit entry.
pub const MAX_DESCRIPTION_CHARS: usize = 500;
/// Longest scope id, in ASCII characters. With [`MAX_SCOPES`] and [`MAX_DESCRIPTION_CHARS`] this
/// keeps a disruption's audit values under the audit log's 4096-byte cap (research R8).
pub const MAX_SCOPE_ID_CHARS: usize = 64;
/// Default page size of the disruption lists.
pub const LIST_DEFAULT_LIMIT: u32 = 50;
/// Largest page size of the disruption lists.
pub const LIST_MAX_LIMIT: u32 = 100;
/// The fixed English description of an automatic disruption (ASM-07); 009 words it from the fields.
pub const AUTOMATIC_DESCRIPTION: &str = "Trip delayed by more than 5 minutes.";

/// Error codes this API adds to the shared `ApiError` body.
pub mod error {
    pub const INVALID_QUERY: &str = "invalid_query";
    pub const VERSION_CONFLICT: &str = "version_conflict";
    pub const DISMISSED_IS_FINAL: &str = "dismissed_is_final";
    pub const AUTOMATIC_ALREADY_OPEN: &str = "automatic_already_open";
    pub const ALREADY_EXISTS: &str = "already_exists";
    pub const IN_USE: &str = "in_use";
    pub const VALIDATION_FAILED: &str = "validation_failed";
}

/// Who opened a disruption; never changes (data-model `origin`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisruptionOrigin {
    Automatic,
    Operator,
}

/// Why a disruption was closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloseCause {
    HoldEnd,
    LastStop,
    Operator,
    PeriodEnd,
    ReplacedBy,
}

/// What caused one entry of a disruption's history.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeCause {
    Operator,
    DelayFeed,
    HoldEnd,
    PeriodStart,
    PeriodEnd,
    ReplacedBy,
}

/// A disruption as passengers see it. It never carries a delay figure (DIS-020).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Disruption {
    pub id: Uuid,
    pub kind: DisruptionKind,
    pub status: DisruptionStatus,
    pub origin: DisruptionOrigin,
    pub source: DisruptionSource,
    pub scopes: Vec<DisruptionScope>,
    /// Plain text; clients render it as text, never as markup (DIS-025).
    pub description: String,
    pub starts_at: DateTime<Utc>,
    /// RFC 3339 with the Europe/Lisbon offset (NFR-11).
    pub starts_local: String,
    pub ends_at: Option<DateTime<Utc>>,
    pub ends_local: Option<String>,
    /// The dated trip an automatic disruption belongs to, `{planned_trip_id}@{service_date}`
    /// (NET-021), so a client tells instances of one planned trip apart, including a trip past
    /// midnight; null for operator disruptions. The scope keeps the planned trip id (DIS-017).
    /// Added after André's review of #90 (2026-11-30).
    pub dated_trip_id: Option<String>,
}

/// `GET /api/v1/disruptions` (P).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DisruptionList {
    pub items: Vec<Disruption>,
    pub next_cursor: Option<String>,
    /// True while automatic disruption processing is behind or stopped (DIS-027).
    pub automatic_may_be_out_of_date: bool,
}

/// A disruption as staff see it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StaffDisruption {
    #[serde(flatten)]
    pub disruption: Disruption,
    pub version: i32,
    pub operator_controlled: bool,
    /// The latest delay the worker applied; live tracking (004) has the current one.
    pub delay_seconds: Option<i32>,
    pub close_pending_since: Option<DateTime<Utc>>,
    pub close_cause: Option<CloseCause>,
    pub replaced_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// State of automatic disruption processing, for staff (DIS-027).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Processing {
    pub may_be_out_of_date: bool,
    pub last_pass_at: Option<DateTime<Utc>>,
    pub last_entry_at: Option<DateTime<Utc>>,
    pub oldest_pending_at: Option<DateTime<Utc>>,
}

/// `GET /api/v1/admin/disruptions` (Op).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StaffList {
    pub items: Vec<StaffDisruption>,
    pub next_cursor: Option<String>,
    pub processing: Processing,
}

/// One entry of a disruption's history.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub occurred_at: DateTime<Utc>,
    pub cause: ChangeCause,
    pub actor_id: Option<Uuid>,
    pub before: Option<serde_json::Value>,
    pub after: Option<serde_json::Value>,
    pub published: bool,
}

/// `GET /api/v1/admin/disruptions/{id}` (Op).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StaffDetail {
    #[serde(flatten)]
    pub disruption: StaffDisruption,
    pub history: Vec<Change>,
}

/// Body of `POST /api/v1/admin/disruptions`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DisruptionInput {
    pub kind: DisruptionKind,
    pub scopes: Vec<DisruptionScope>,
    pub description: String,
    pub starts_at: DateTime<Utc>,
    #[serde(default)]
    pub ends_at: Option<DateTime<Utc>>,
}

/// Body of `PUT /api/v1/admin/disruptions/{id}`. `status: "active"` reactivates a closed one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditInput {
    #[serde(flatten)]
    pub input: DisruptionInput,
    pub expected_version: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<DisruptionStatus>,
}

/// Body of `POST /api/v1/admin/disruptions/{id}/close` and `/dismiss`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VersionInput {
    pub expected_version: i32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn passenger() -> Disruption {
        Disruption {
            id: Uuid::from_u128(7),
            kind: DisruptionKind::Delay,
            status: DisruptionStatus::Active,
            origin: DisruptionOrigin::Automatic,
            source: DisruptionSource::Telemetry,
            scopes: vec![DisruptionScope::Trip("S1-out.wd.1".into())],
            description: AUTOMATIC_DESCRIPTION.into(),
            starts_at: "2026-12-01T08:21:40Z".parse().unwrap(),
            starts_local: "2026-12-01T08:21:40Z".into(),
            ends_at: None,
            ends_local: None,
            dated_trip_id: Some("S1-out.wd.1@2026-12-01".into()),
        }
    }

    #[test]
    fn the_passenger_body_has_exactly_the_contract_fields_and_no_delay() {
        let value = serde_json::to_value(passenger()).unwrap();
        let mut keys: Vec<_> = value.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(
            keys,
            [
                "dated_trip_id",
                "description",
                "ends_at",
                "ends_local",
                "id",
                "kind",
                "origin",
                "scopes",
                "source",
                "starts_at",
                "starts_local",
                "status"
            ]
        );
        assert_eq!(
            value["scopes"],
            json!([{ "kind": "trip", "id": "S1-out.wd.1" }])
        );
    }

    #[test]
    fn the_staff_body_flattens_the_passenger_fields() {
        let staff = StaffDisruption {
            disruption: passenger(),
            version: 3,
            operator_controlled: false,
            delay_seconds: Some(301),
            close_pending_since: None,
            close_cause: Some(CloseCause::HoldEnd),
            replaced_by: None,
            created_at: "2026-12-01T08:21:40Z".parse().unwrap(),
            updated_at: "2026-12-01T08:21:40Z".parse().unwrap(),
        };
        let value = serde_json::to_value(&staff).unwrap();
        assert_eq!(value["kind"], "delay");
        assert_eq!(value["close_cause"], "hold_end");
        assert_eq!(
            serde_json::from_value::<StaffDisruption>(value).unwrap(),
            staff
        );
    }

    #[test]
    fn edit_input_reads_the_create_fields_the_version_and_an_optional_status() {
        let edit: EditInput = serde_json::from_value(json!({
            "kind": "cancellation",
            "scopes": [{ "kind": "line", "id": "U1" }],
            "description": "No service",
            "starts_at": "2026-12-01T08:00:00Z",
            "expected_version": 2,
            "status": "active"
        }))
        .unwrap();
        assert_eq!(edit.expected_version, 2);
        assert_eq!(edit.status, Some(DisruptionStatus::Active));
        assert_eq!(edit.input.ends_at, None);
        assert_eq!(edit.input.kind, DisruptionKind::Cancellation);
    }

    #[test]
    fn causes_are_snake_case() {
        assert_eq!(json!(CloseCause::ReplacedBy), json!("replaced_by"));
        assert_eq!(json!(ChangeCause::DelayFeed), json!("delay_feed"));
        assert_eq!(json!(ChangeCause::PeriodStart), json!("period_start"));
        assert_eq!(json!(DisruptionOrigin::Automatic), json!("automatic"));
    }
}
