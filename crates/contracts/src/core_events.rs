//! Domain events published by core-api through its outbox (NFR-09).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{Event, validation::JourneyKind};

/// What a disruption applies to (Brief p.7).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum DisruptionScope {
    Line(String),
    Stop(String),
    Trip(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisruptionKind {
    Delay,
    Cancellation,
    Diversion,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisruptionSource {
    /// Created automatically from telemetry (FR-14).
    Telemetry,
    /// Created or overridden by an operator; takes priority (FR-14).
    Operator,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisruptionStatus {
    Active,
    Closed,
    Dismissed,
}

/// A disruption was created or changed (FR-02, FR-14, FR-37).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DisruptionChanged {
    pub disruption_id: Uuid,
    pub scopes: Vec<DisruptionScope>,
    /// Exact service instance when known. The corresponding trip scope keeps its planned ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dated_trip_id: Option<String>,
    pub kind: DisruptionKind,
    pub status: DisruptionStatus,
    pub source: DisruptionSource,
    pub delay_minutes: Option<u32>,
    pub description: String,
    /// The disruption's period after the change (005 DIS-016). Added after version 1 shipped,
    /// so it is optional and the version stays 1: an older payload reads as `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starts_at: Option<DateTime<Utc>>,
    /// Absent while the period has no end; set on the closed event of an automatic disruption.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends_at: Option<DateTime<Utc>>,
}

impl Event for DisruptionChanged {
    const TYPE: &'static str = "core.disruption_changed";
    const VERSION: u16 = 1;
    fn subject(&self) -> String {
        "core.v1.disruption.changed".into()
    }
}

/// A paid order produced a ticket (FR-19).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TicketIssued {
    pub ticket_id: Uuid,
    pub account_id: Uuid,
    pub ticket_type: String,
}

impl Event for TicketIssued {
    const TYPE: &'static str = "core.ticket_issued";
    const VERSION: u16 = 1;
    fn subject(&self) -> String {
        "core.v1.ticket.issued".into()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenewalOutcome {
    Renewed,
    /// Payment failed; the pass stays valid during the grace period (FR-22).
    RetryScheduled,
    Expired,
}

/// Result of a monthly pass renewal attempt (FR-22, FR-34).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PassRenewal {
    pub ticket_id: Uuid,
    pub account_id: Uuid,
    pub attempt: u8,
    pub outcome: RenewalOutcome,
    /// UTC time of the next charge. Set only for `retry_scheduled` (011 research R11). Added
    /// after version 1 was drafted, so it is optional and the version stays 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_attempt_at: Option<DateTime<Utc>>,
}

/// Namespace of the deterministic `core.v1.pass.renewal` event ids. Never change it.
pub const PASS_EVENT_NAMESPACE: Uuid = Uuid::from_u128(0x6d65_7472_6f69_7361_6275_7300_0011_0001);

/// The event id of one renewal decision: the same pass, period, attempt and outcome always
/// give the same id, so a redelivered or repeated step is the same event (FR-35, PAS-009).
pub fn pass_event_id(
    ticket_id: Uuid,
    period_no: u32,
    attempt: u8,
    outcome: RenewalOutcome,
) -> Uuid {
    let mut name = Vec::with_capacity(16 + 4 + 1 + 16);
    name.extend_from_slice(ticket_id.as_bytes());
    name.extend_from_slice(&period_no.to_be_bytes());
    name.push(attempt);
    name.extend_from_slice(
        match outcome {
            RenewalOutcome::Renewed => "renewed",
            RenewalOutcome::RetryScheduled => "retry_scheduled",
            RenewalOutcome::Expired => "expired",
        }
        .as_bytes(),
    );
    Uuid::new_v5(&PASS_EVENT_NAMESPACE, &name)
}

impl Event for PassRenewal {
    const TYPE: &'static str = "core.pass_renewal";
    const VERSION: u16 = 1;
    fn subject(&self) -> String {
        "core.v1.pass.renewal".into()
    }
}

/// A ticket was validated as a journey: a `first` validation or a transfer (QRV-014). Not
/// written for rescans or rejections. Carries no account id and no token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TicketValidated {
    pub validation_id: i64,
    pub ticket_id: Uuid,
    pub kind: JourneyKind,
    pub bus_id: String,
    pub validated_at: DateTime<Utc>,
    pub valid_until: DateTime<Utc>,
}

impl Event for TicketValidated {
    const TYPE: &'static str = "core.ticket_validated";
    const VERSION: u16 = 1;
    fn subject(&self) -> String {
        "core.v1.ticket.validated".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn changed(starts_at: Option<&str>, ends_at: Option<&str>) -> DisruptionChanged {
        DisruptionChanged {
            disruption_id: Uuid::from_u128(1),
            dated_trip_id: None,
            scopes: vec![DisruptionScope::Trip("S1-out.wd.1".into())],
            kind: DisruptionKind::Delay,
            status: DisruptionStatus::Active,
            source: DisruptionSource::Telemetry,
            delay_minutes: Some(6),
            description: "Trip delayed by more than 5 minutes.".into(),
            starts_at: starts_at.map(|t| t.parse().unwrap()),
            ends_at: ends_at.map(|t| t.parse().unwrap()),
        }
    }

    #[test]
    fn the_period_round_trips_and_absent_fields_are_omitted() {
        for event in [
            changed(None, None),
            changed(Some("2026-12-01T08:21:40Z"), None),
            changed(Some("2026-12-01T08:21:40Z"), Some("2026-12-01T08:40:00Z")),
        ] {
            let value = serde_json::to_value(&event).unwrap();
            assert_eq!(value.get("starts_at").is_some(), event.starts_at.is_some());
            assert_eq!(value.get("ends_at").is_some(), event.ends_at.is_some());
            assert_eq!(
                serde_json::from_value::<DisruptionChanged>(value).unwrap(),
                event
            );
        }
    }

    #[test]
    fn a_version_1_payload_without_the_period_still_deserialises() {
        let old = json!({
            "disruption_id": "00000000-0000-0000-0000-000000000001",
            "scopes": [{ "kind": "trip", "id": "S1-out.wd.1" }],
            "kind": "delay",
            "status": "active",
            "source": "telemetry",
            "delay_minutes": 6,
            "description": "Trip delayed by more than 5 minutes."
        });
        let event: DisruptionChanged = serde_json::from_value(old).unwrap();
        assert_eq!(event, changed(None, None));
        assert_eq!(DisruptionChanged::VERSION, 1);
    }
}
