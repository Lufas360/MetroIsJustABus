//! Cross-service contracts (NFR-02). Changing a type here changes a public interface:
//! add fields as optional, and bump `Event::VERSION` for breaking changes.

pub mod api;
pub mod audit;
pub mod auth;
pub mod core_events;
pub mod disruptions;
pub mod network;
pub mod network_edit;
pub mod payment;
pub mod telemetry;
pub mod validation;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use uuid::Uuid;

/// JetStream stream holding bus telemetry (`telemetry.v1.>`).
pub const TELEMETRY_STREAM: &str = "TELEMETRY";
/// JetStream stream holding core domain events (`core.v1.>`).
pub const CORE_STREAM: &str = "CORE";

/// A payload published on NATS.
pub trait Event: Serialize + DeserializeOwned {
    /// Stable type name, e.g. `telemetry.position`.
    const TYPE: &'static str;
    /// Schema version; bump on breaking changes.
    const VERSION: u16;
    /// NATS subject this event is published on.
    fn subject(&self) -> String;
}

/// Wrapper for every published event. `event_id` is also sent as the `Nats-Msg-Id`
/// header so JetStream drops duplicates; consumers keep their own processed-id inbox.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Envelope<T> {
    pub event_id: Uuid,
    pub event_type: String,
    pub schema_version: u16,
    pub occurred_at: DateTime<Utc>,
    pub data: T,
}

impl<T: Event> Envelope<T> {
    /// Wraps an event with a fresh random id.
    pub fn new(data: T) -> Self {
        Self::with_id(Uuid::new_v4(), data)
    }

    /// Wraps an event with a caller-chosen id, for deterministic deduplication.
    pub fn with_id(event_id: Uuid, data: T) -> Self {
        Self {
            event_id,
            event_type: T::TYPE.to_owned(),
            schema_version: T::VERSION,
            occurred_at: Utc::now(),
            data,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry::PositionReport;

    #[test]
    fn envelope_carries_type_and_version() {
        let report = PositionReport {
            vehicle_id: "bus-01".into(),
            trip_id: None,
            lat: 40.2,
            lon: -8.4,
            recorded_at: Utc::now(),
            sequence: 1,
        };
        let envelope = Envelope::new(report);
        assert_eq!(envelope.event_type, "telemetry.position");
        assert_eq!(envelope.schema_version, 1);
        assert_eq!(envelope.data.subject(), "telemetry.v1.position.bus-01");
        let json = serde_json::to_string(&envelope).unwrap();
        let back: Envelope<PositionReport> = serde_json::from_str(&json).unwrap();
        assert_eq!(back, envelope);
    }
}
