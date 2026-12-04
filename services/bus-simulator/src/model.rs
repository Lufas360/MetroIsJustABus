use chrono::{DateTime, Utc};
use contracts::{
    network::{StopTime, Trip, Variant},
    telemetry::TelemetryMessage,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Planned arrival instant at a stop, falling back to departure when 001 has no arrival (001b).
pub fn stop_arrival(stop: &StopTime) -> DateTime<Utc> {
    stop.arrival_at.unwrap_or(stop.expected_at)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Journey {
    pub trip: Trip,
    pub variant: Variant,
    pub distances: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum FaultRequest {
    Delay { duration_seconds: u32 },
    Breakdown { duration_seconds: u32 },
    Offline { duration_seconds: u32 },
    Duplicate {},
    Reset {},
}
impl FaultRequest {
    pub fn duration(&self) -> Option<u32> {
        match self {
            Self::Delay { duration_seconds }
            | Self::Breakdown { duration_seconds }
            | Self::Offline { duration_seconds } => Some(*duration_seconds),
            _ => None,
        }
    }
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Delay { .. } => "delay",
            Self::Breakdown { .. } => "breakdown",
            Self::Offline { .. } => "offline",
            Self::Duplicate {} => "duplicate",
            Self::Reset {} => "reset",
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Fault {
    pub id: Uuid,
    pub request: FaultRequest,
    pub started_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FaultResponse {
    pub fault_id: Uuid,
    pub vehicle_id: String,
    pub kind: String,
    pub expires_at: Option<DateTime<Utc>>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct VehicleState {
    pub sequence: i64,
    pub journey: Option<Journey>,
    pub next_stop: usize,
    #[serde(default)]
    pub arrived_at_next_stop: bool,
    pub onboard: u32,
    pub delay_ms: i64,
    pub fault: Option<Fault>,
    pub last_ack: Option<TelemetryMessage>,
    pub last_send_ok: bool,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub recorded_at: Option<DateTime<Utc>>,
}
impl VehicleState {
    pub fn active_fault(&self, now: DateTime<Utc>) -> Option<&Fault> {
        self.fault.as_ref().filter(|f| f.expires_at > now)
    }
}

pub fn set_sequence(message: &mut TelemetryMessage, sequence: u64) {
    match message {
        TelemetryMessage::Position(v) => v.sequence = sequence,
        TelemetryMessage::Stop(v) => v.sequence = sequence,
        TelemetryMessage::PassengerCount(v) => v.sequence = sequence,
        TelemetryMessage::Status(v) => v.sequence = sequence,
    }
}
pub fn is_position(message: &TelemetryMessage) -> bool {
    matches!(message, TelemetryMessage::Position(_))
}
