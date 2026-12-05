//! HTTP DTOs shared between services and mirrored in `web/src/api/types.ts`.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::telemetry::{StopEventKind, VehicleStatus};

/// Error body returned by every service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiError {
    pub error: String,
    pub message: String,
    /// Requirement the endpoint belongs to, for scaffolded `501` routes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requirement: Option<String>,
}

/// `GET /api/v1/lines` item (FR-01).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineSummary {
    pub id: String,
    pub code: String,
    pub name: String,
    pub color: String,
}

/// `GET /api/v1/vehicles` item: latest known position (FR-13, FR-15). The last three fields were
/// added by feature 004 and default when absent, so the original shape still deserialises.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VehicleSnapshot {
    pub vehicle_id: String,
    pub trip_id: Option<String>,
    /// Last known position. When `stale` is true it is not current (LIV-002).
    pub lat: f64,
    pub lon: f64,
    /// When the position was recorded; with `stale`, when the vehicle was last seen.
    pub recorded_at: DateTime<Utc>,
    /// No report for more than 30 s: show "position unknown" (FR-13).
    pub stale: bool,
    /// Latest reported status; null until the vehicle reports one (LIV-010).
    #[serde(default)]
    pub status: Option<VehicleStatus>,
    /// False when `trip_id` does not match the active timetable.
    #[serde(default = "default_true")]
    pub trip_known: bool,
    /// Current delay of the active trip this vehicle names, in seconds, negative when early;
    /// null when unknown or when there is no such active trip (LIV-005, LIV-018).
    #[serde(default)]
    pub delay_seconds: Option<i64>,
}

fn default_true() -> bool {
    true
}

/// `GET /api/v1/live/trips` item and the SSE `trip` event: an active dated trip (LIV-013).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveTrip {
    pub dated_trip_id: String,
    pub line_id: String,
    pub vehicle_id: String,
    /// Signed; null while no matched stop event exists (LIV-005).
    pub delay_seconds: Option<i64>,
    /// `recorded_at` of the stop event the delay came from.
    pub delay_recorded_at: Option<DateTime<Utc>>,
    pub activated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveTripState {
    Active,
    Ended,
}

/// Why a dated trip stopped being active (LIV-019).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TripEndReason {
    LastStop,
    VehicleMovedOn,
    Silence,
}

impl TripEndReason {
    /// The value stored in `live_trips.ended_reason` and `trip_delay_log.ended_reason`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LastStop => "last_stop",
            Self::VehicleMovedOn => "vehicle_moved_on",
            Self::Silence => "silence",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "last_stop" => Some(Self::LastStop),
            "vehicle_moved_on" => Some(Self::VehicleMovedOn),
            "silence" => Some(Self::Silence),
            _ => None,
        }
    }
}

/// An arrival or departure compared with its schedule (FR-10, FR-44).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ObservedStopEvent {
    pub stop_id: String,
    pub stop_position: i32,
    pub kind: StopEventKind,
    pub recorded_at: DateTime<Utc>,
    /// The scheduled time it was compared with when processed; never recalculated.
    pub scheduled_at: DateTime<Utc>,
    pub delay_seconds: i64,
}

/// `GET /api/v1/live/trips/{dated_trip_id}`: one trip, active or ended (LIV-013).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveTripDetail {
    pub trip: LiveTrip,
    pub state: LiveTripState,
    pub ended_reason: Option<TripEndReason>,
    /// Matched events only, ordered by `stop_position`, then arrival before departure.
    pub stop_events: Vec<ObservedStopEvent>,
}

/// SSE `snapshot` event: the whole current state (LIV-011).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveSnapshot {
    pub vehicles: Vec<VehicleSnapshot>,
    pub trips: Vec<LiveTrip>,
}

/// SSE `trip_ended` event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TripEnded {
    pub dated_trip_id: String,
    pub ended_reason: TripEndReason,
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// The fields `web/src/api/types.ts` declares today, copied into a fixture so this test
    /// does not read the web directory.
    const WEB_SHAPE: &str = include_str!("fixtures/vehicle_snapshot_web.json");

    fn json_kind(value: &Value) -> &'static str {
        match value {
            Value::Null => "null",
            Value::Bool(_) => "bool",
            Value::Number(_) => "number",
            Value::String(_) => "string",
            Value::Array(_) => "array",
            Value::Object(_) => "object",
        }
    }

    #[test]
    fn the_original_vehicle_shape_still_deserialises_with_defaults() {
        let vehicle: VehicleSnapshot = serde_json::from_str(WEB_SHAPE).unwrap();
        assert_eq!(vehicle.vehicle_id, "bus-01");
        assert!(vehicle.trip_known);
        assert_eq!(vehicle.status, None);
        assert_eq!(vehicle.delay_seconds, None);
    }

    #[test]
    fn a_new_vehicle_keeps_every_field_the_web_reads_with_the_same_json_type() {
        let web: Value = serde_json::from_str(WEB_SHAPE).unwrap();
        let vehicle = VehicleSnapshot {
            status: Some(VehicleStatus::Breakdown),
            trip_known: false,
            delay_seconds: Some(-90),
            ..serde_json::from_value(web.clone()).unwrap()
        };
        let new = serde_json::to_value(&vehicle).unwrap();
        for (field, value) in web.as_object().unwrap() {
            assert_eq!(
                json_kind(&new[field]),
                json_kind(value),
                "field {field} changed type"
            );
        }
        assert_eq!(new["status"], "breakdown");
        assert_eq!(new["trip_known"], false);
        assert_eq!(new["delay_seconds"], -90);
        let null_trip = VehicleSnapshot {
            trip_id: None,
            ..vehicle
        };
        assert_eq!(
            serde_json::to_value(&null_trip).unwrap()["trip_id"],
            Value::Null
        );
    }

    #[test]
    fn live_types_use_the_contract_names() {
        let trip = LiveTrip {
            dated_trip_id: "S1-out.wd.1@2026-11-16".into(),
            line_id: "S1".into(),
            vehicle_id: "bus-01".into(),
            delay_seconds: None,
            delay_recorded_at: None,
            activated_at: "2026-11-16T08:00:00Z".parse().unwrap(),
        };
        let detail = LiveTripDetail {
            trip: trip.clone(),
            state: LiveTripState::Ended,
            ended_reason: Some(TripEndReason::VehicleMovedOn),
            stop_events: vec![ObservedStopEvent {
                stop_id: "hub".into(),
                stop_position: 2,
                kind: StopEventKind::Departure,
                recorded_at: "2026-11-16T08:08:20Z".parse().unwrap(),
                scheduled_at: "2026-11-16T08:05:00Z".parse().unwrap(),
                delay_seconds: 200,
            }],
        };
        assert_eq!(
            serde_json::to_value(&detail).unwrap(),
            json!({
                "trip": {
                    "dated_trip_id": "S1-out.wd.1@2026-11-16", "line_id": "S1",
                    "vehicle_id": "bus-01", "delay_seconds": null, "delay_recorded_at": null,
                    "activated_at": "2026-11-16T08:00:00Z"
                },
                "state": "ended",
                "ended_reason": "vehicle_moved_on",
                "stop_events": [{
                    "stop_id": "hub", "stop_position": 2, "kind": "departure",
                    "recorded_at": "2026-11-16T08:08:20Z",
                    "scheduled_at": "2026-11-16T08:05:00Z", "delay_seconds": 200
                }]
            })
        );
        let ended = TripEnded {
            dated_trip_id: trip.dated_trip_id,
            ended_reason: TripEndReason::Silence,
        };
        assert_eq!(
            serde_json::to_value(ended).unwrap()["ended_reason"],
            "silence"
        );
        for reason in [
            TripEndReason::LastStop,
            TripEndReason::VehicleMovedOn,
            TripEndReason::Silence,
        ] {
            assert_eq!(TripEndReason::parse(reason.as_str()), Some(reason));
        }
    }
}

/// Header carrying the purchase idempotency key (a UUID). The key is the order id and the
/// payment charge key (FR-19).
pub const IDEMPOTENCY_KEY_HEADER: &str = "idempotency-key";
/// `409` error value: the key was used with different content or belongs to another account.
pub const IDEMPOTENCY_CONFLICT: &str = "idempotency_conflict";

/// Order state (FR-19). `issued` and `failed` are final for the order's key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderState {
    Pending,
    Paid,
    Issued,
    Failed,
}

/// Why an order is `failed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureReason {
    CardDeclined,
    /// No charge was recorded by the provider after the pending limit (FR-21).
    PaymentNotRecorded,
}

/// `POST /api/v1/orders` body. There is no price: it comes from the ticket type. The card
/// number goes to the payment provider and is never stored or logged.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrderRequest {
    pub ticket_type_id: String,
    pub card_number: String,
}

// Not derived: keeps the card number out of any `{:?}` output.
impl std::fmt::Debug for OrderRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OrderRequest")
            .field("ticket_type_id", &self.ticket_type_id)
            .field("card_number", &"<redacted>")
            .finish()
    }
}

/// An order as returned by `POST /api/v1/orders` and `GET /api/v1/orders/{id}` (FR-19).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderResponse {
    /// The idempotency key.
    pub order_id: Uuid,
    pub state: OrderState,
    pub ticket_type_id: String,
    pub amount_cents: i64,
    pub currency: String,
    /// Set only when `state` is `issued`.
    pub ticket_id: Option<Uuid>,
    /// Set only when `state` is `failed`.
    pub failure_reason: Option<FailureReason>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// `GET /api/v1/tickets` item (FR-03). Use state of a single ride belongs to feature 007; the
/// two optional fields are the pass fields of feature 011 (PAS-011), omitted for a single ride.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TicketResponse {
    pub ticket_id: Uuid,
    pub order_id: Uuid,
    pub ticket_type_id: String,
    pub issued_at: DateTime<Utc>,
    /// UTC end of a pass's current validity: the paid period end, or the grace end while a
    /// failed renewal is retried. Clients show Europe/Lisbon time (NFR-11).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_until: Option<DateTime<Utc>>,
    /// Present only for a monthly pass.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub renewal: Option<RenewalView>,
}

/// What a ticket type is (FR-18, 011 research R1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TicketKind {
    /// One journey, valid 60 minutes from its first validation (007).
    #[default]
    SingleRide,
    /// A pass with a fixed number of days from its issue.
    PassDays,
    /// An auto-renewing pass of one calendar month.
    PassMonthly,
}

/// Where a monthly pass is in its renewal (011 data model).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenewalStatus {
    Active,
    Grace,
    Expired,
}

/// Why the last charge of the current period did not extend the pass (PAS-015): a distinct,
/// non-sensitive reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenewalFailure {
    /// The card was declined, or no charge was ever recorded for the attempt.
    Declined,
    /// The outcome of a charge is not known yet; nothing has been granted.
    Unknown,
}

/// The renewal state of a monthly pass. Never carries a card, a charge id or an attempt key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenewalView {
    /// False once the passenger cancelled; never true again.
    pub enabled: bool,
    pub status: RenewalStatus,
    /// The last attempt number in the current period, 0 to 4.
    pub attempt: u8,
    /// When the next step is due; `None` once expired.
    pub next_attempt_at: Option<DateTime<Utc>>,
    /// Set only while `status` is `grace`.
    pub grace_ends_at: Option<DateTime<Utc>>,
    /// Present only after a charge of the current period failed or is still unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_failure: Option<RenewalFailure>,
}

/// `GET /api/v1/ticket-types` item (FR-18). Prices are in cents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TicketTypeResponse {
    pub id: String,
    pub name: String,
    pub price_cents: i64,
    pub currency: String,
    /// Added by feature 011; an older payload without it reads as a single ride.
    #[serde(default)]
    pub kind: TicketKind,
}
