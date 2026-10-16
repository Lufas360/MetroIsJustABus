//! Domain events published by core-api through its outbox (NFR-09).

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::Event;

/// What a disruption applies to (Brief p.7).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    pub kind: DisruptionKind,
    pub status: DisruptionStatus,
    pub source: DisruptionSource,
    pub delay_minutes: Option<u32>,
    pub description: String,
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
}

impl Event for PassRenewal {
    const TYPE: &'static str = "core.pass_renewal";
    const VERSION: u16 = 1;
    fn subject(&self) -> String {
        "core.v1.pass.renewal".into()
    }
}
