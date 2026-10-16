//! Bus -> telemetry-gateway HTTP body and the events it publishes (FR-09..13).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::Event;

/// Body of `POST /api/v1/telemetry` on the gateway. `sequence` increases per vehicle
/// across all message kinds; (vehicle_id, sequence) identifies a message (FR-12).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TelemetryMessage {
    Position(PositionReport),
    Stop(StopEvent),
    PassengerCount(PassengerCount),
    Status(VehicleStatusReport),
}

impl TelemetryMessage {
    pub fn vehicle_id(&self) -> &str {
        match self {
            Self::Position(m) => &m.vehicle_id,
            Self::Stop(m) => &m.vehicle_id,
            Self::PassengerCount(m) => &m.vehicle_id,
            Self::Status(m) => &m.vehicle_id,
        }
    }

    pub fn sequence(&self) -> u64 {
        match self {
            Self::Position(m) => m.sequence,
            Self::Stop(m) => m.sequence,
            Self::PassengerCount(m) => m.sequence,
            Self::Status(m) => m.sequence,
        }
    }

    pub fn recorded_at(&self) -> DateTime<Utc> {
        match self {
            Self::Position(m) => m.recorded_at,
            Self::Stop(m) => m.recorded_at,
            Self::PassengerCount(m) => m.recorded_at,
            Self::Status(m) => m.recorded_at,
        }
    }

    /// Deterministic event id, so a retried message is dropped by JetStream dedup.
    pub fn event_id(&self) -> Uuid {
        let key = format!("{}:{}", self.vehicle_id(), self.sequence());
        Uuid::new_v5(&Uuid::NAMESPACE_OID, key.as_bytes())
    }
}

/// Position ping, about every 5 s (FR-09).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PositionReport {
    pub vehicle_id: String,
    pub trip_id: Option<String>,
    pub lat: f64,
    pub lon: f64,
    pub recorded_at: DateTime<Utc>,
    pub sequence: u64,
}

impl Event for PositionReport {
    const TYPE: &'static str = "telemetry.position";
    const VERSION: u16 = 1;
    fn subject(&self) -> String {
        format!("telemetry.v1.position.{}", self.vehicle_id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopEventKind {
    Arrival,
    Departure,
}

/// Actual arrival/departure at a stop; core derives delay from it (FR-10).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StopEvent {
    pub vehicle_id: String,
    pub trip_id: String,
    pub stop_id: String,
    pub event: StopEventKind,
    pub recorded_at: DateTime<Utc>,
    pub sequence: u64,
}

impl Event for StopEvent {
    const TYPE: &'static str = "telemetry.stop";
    const VERSION: u16 = 1;
    fn subject(&self) -> String {
        format!("telemetry.v1.stop.{}", self.vehicle_id)
    }
}

/// Door-counter totals at a stop; occupancy is derived from these (FR-11).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PassengerCount {
    pub vehicle_id: String,
    pub trip_id: String,
    pub stop_id: String,
    pub boarded: u32,
    pub alighted: u32,
    pub recorded_at: DateTime<Utc>,
    pub sequence: u64,
}

impl Event for PassengerCount {
    const TYPE: &'static str = "telemetry.passenger_count";
    const VERSION: u16 = 1;
    fn subject(&self) -> String {
        format!("telemetry.v1.passenger_count.{}", self.vehicle_id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VehicleStatus {
    InService,
    Breakdown,
    OutOfService,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VehicleStatusReport {
    pub vehicle_id: String,
    pub status: VehicleStatus,
    pub recorded_at: DateTime<Utc>,
    pub sequence: u64,
}

impl Event for VehicleStatusReport {
    const TYPE: &'static str = "telemetry.status";
    const VERSION: u16 = 1;
    fn subject(&self) -> String {
        format!("telemetry.v1.status.{}", self.vehicle_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_is_tagged_by_kind_and_id_is_deterministic() {
        let json = r#"{"kind":"position","vehicle_id":"bus-01","trip_id":null,
            "lat":40.2,"lon":-8.4,"recorded_at":"2026-10-16T10:00:00Z","sequence":7}"#;
        let message: TelemetryMessage = serde_json::from_str(json).unwrap();
        assert_eq!(message.vehicle_id(), "bus-01");
        assert_eq!(message.sequence(), 7);
        assert_eq!(message.event_id(), message.clone().event_id());
    }
}
