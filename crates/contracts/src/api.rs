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
    /// Coarse level of the trip's current vehicle; null when unknown. Added by 012
    /// (`specs/012-occupancy/contracts/http-api.md`); defaults to null when absent (OCC-015).
    #[serde(default)]
    pub occupancy_level: Option<OccupancyLevel>,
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

// Occupancy (feature 012, `specs/012-occupancy/contracts/http-api.md`). Passenger-facing bodies
// carry no count, capacity, seated places or anomaly flag (OCC-009).

/// `503` error value of the occupancy routes when the database cannot be read.
pub const OCCUPANCY_UNAVAILABLE: &str = "occupancy_unavailable";

/// Coarse level of a raw count against a capacity (OCC-008).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OccupancyLevel {
    Low,
    Medium,
    Full,
}

/// `GET /api/v1/trips/{id}/occupancy`, `{id}` a dated trip id (OCC-009).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TripOccupancy {
    pub dated_trip_id: String,
    /// Active in 004's sense (LIV-019).
    pub active: bool,
    /// Null when not active, or active with unknown occupancy.
    pub level: Option<OccupancyLevel>,
    /// `recorded_at` of the latest count of the current vehicle; null with `level`.
    pub as_of: Option<DateTime<Utc>>,
}

/// `GET /api/v1/admin/occupancy` item: an active trip's exact state (OCC-010).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaffTripOccupancy {
    pub dated_trip_id: String,
    pub line_id: String,
    /// The trip's current vehicle.
    pub vehicle_id: String,
    /// Null when unknown: the current vehicle has no count on the trip yet.
    pub raw_count: Option<i64>,
    /// Used by the trip (OCC-012); null with `raw_count`.
    pub capacity: Option<i32>,
    pub seated: Option<i32>,
    pub level: Option<OccupancyLevel>,
    /// `raw_count < 0` or `raw_count > capacity`.
    pub out_of_range: bool,
    /// Of the current vehicle on this trip.
    pub flagged_counts: i32,
    pub last_recorded_at: Option<DateTime<Utc>>,
}

/// `GET /api/v1/admin/occupancy/trips/{dated_trip_id}`: any trip with a stored count (OCC-011).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaffTripHistory {
    pub dated_trip_id: String,
    pub active: bool,
    /// Null when the trip never became active.
    pub current_vehicle_id: Option<String>,
    /// Ordered by `first_recorded_at`.
    pub buses: Vec<BusOnTrip>,
    pub unmatched: Vec<UnmatchedCount>,
}

/// One bus's counts on a trip, from zero (OCC-002).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BusOnTrip {
    pub vehicle_id: String,
    pub capacity: i32,
    pub seated: i32,
    pub first_recorded_at: DateTime<Utc>,
    pub raw_count: i64,
    pub level: OccupancyLevel,
    pub out_of_range: bool,
    pub flagged_counts: i32,
    /// Recorded order: `recorded_at`, then `sequence` (OCC-004).
    pub counts: Vec<CountRow>,
}

/// One matched count with the values derived from its recorded place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CountRow {
    pub stop_id: String,
    pub boarded: i64,
    pub alighted: i64,
    pub count_after: i64,
    pub flagged: bool,
    pub recorded_at: DateTime<Utc>,
    pub sequence: i64,
}

/// A stored count that matched no trip or stop (OCC-006).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnmatchedCount {
    pub vehicle_id: String,
    pub stop_id: String,
    pub boarded: i64,
    pub alighted: i64,
    pub recorded_at: DateTime<Utc>,
    pub sequence: i64,
    pub reason: String,
}

/// `GET` and `PUT /api/v1/admin/devices/{id}/capacity` (OCC-012, OCC-013).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BusCapacity {
    pub device_id: String,
    pub capacity: i32,
    pub seated: i32,
    /// True when no change was ever saved (136 / 54).
    pub default: bool,
    /// Newest first.
    pub changes: Vec<CapacityChange>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapacityChange {
    pub capacity: i32,
    pub seated: i32,
    pub effective_from: DateTime<Utc>,
    pub changed_by: Uuid,
}

/// `PUT /api/v1/admin/devices/{id}/capacity` body.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapacityInput {
    pub capacity: i32,
    pub seated: i32,
}

/// `GET /api/v1/admin/occupancy/report` (OCC-018, stretch).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OccupancyReport {
    pub service_date: chrono::NaiveDate,
    pub line_id: Option<String>,
    pub trips: Vec<ReportTrip>,
    pub unattributed: Vec<UnattributedBus>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportTrip {
    pub dated_trip_id: String,
    pub line_id: String,
    pub boardings: i64,
    pub validated_journeys: i64,
    /// `boardings - validated_journeys`.
    pub difference: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnattributedBus {
    pub bus_id: String,
    pub validations: i64,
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
            occupancy_level: None,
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
                    "activated_at": "2026-11-16T08:00:00Z", "occupancy_level": null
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

    // Feature 012 (T004): the occupancy bodies of `specs/012-occupancy/contracts/http-api.md`.

    /// Keys no passenger-facing body or live event may contain (OCC-009, SC-003).
    const FORBIDDEN_KEYS: [&str; 6] = [
        "raw_count",
        "capacity",
        "seated",
        "out_of_range",
        "flagged",
        "flagged_counts",
    ];

    fn keys_of(value: &Value, found: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                for (key, inner) in map {
                    found.push(key.clone());
                    keys_of(inner, found);
                }
            }
            Value::Array(items) => items.iter().for_each(|item| keys_of(item, found)),
            _ => {}
        }
    }

    fn assert_no_forbidden_key(value: &Value) {
        let mut keys = Vec::new();
        keys_of(value, &mut keys);
        for key in FORBIDDEN_KEYS {
            assert!(!keys.iter().any(|k| k == key), "{key} in {value}");
        }
    }

    fn round_trip<T>(value: &T, expected: Value)
    where
        T: Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
    {
        assert_eq!(serde_json::to_value(value).unwrap(), expected);
        assert_eq!(&serde_json::from_value::<T>(expected).unwrap(), value);
    }

    fn time(text: &str) -> DateTime<Utc> {
        text.parse().unwrap()
    }

    #[test]
    fn occupancy_levels_are_snake_case() {
        for (level, name) in [
            (OccupancyLevel::Low, "low"),
            (OccupancyLevel::Medium, "medium"),
            (OccupancyLevel::Full, "full"),
        ] {
            round_trip(&level, json!(name));
        }
        assert!(serde_json::from_value::<OccupancyLevel>(json!("empty")).is_err());
        assert_eq!(OCCUPANCY_UNAVAILABLE, "occupancy_unavailable");
    }

    #[test]
    fn passenger_and_staff_occupancy_bodies_round_trip() {
        round_trip(
            &TripOccupancy {
                dated_trip_id: "S1-out.wd.1@2026-11-16".into(),
                active: true,
                level: Some(OccupancyLevel::Medium),
                as_of: Some(time("2026-11-16T08:05:00Z")),
            },
            json!({
                "dated_trip_id": "S1-out.wd.1@2026-11-16", "active": true, "level": "medium",
                "as_of": "2026-11-16T08:05:00Z"
            }),
        );
        round_trip(
            &TripOccupancy {
                dated_trip_id: "S1-out.wd.1@2026-11-16".into(),
                active: false,
                level: None,
                as_of: None,
            },
            json!({
                "dated_trip_id": "S1-out.wd.1@2026-11-16", "active": false, "level": null,
                "as_of": null
            }),
        );
        round_trip(
            &StaffTripOccupancy {
                dated_trip_id: "S1-out.wd.1@2026-11-16".into(),
                line_id: "S1".into(),
                vehicle_id: "bus-01".into(),
                raw_count: Some(140),
                capacity: Some(136),
                seated: Some(54),
                level: Some(OccupancyLevel::Full),
                out_of_range: true,
                flagged_counts: 1,
                last_recorded_at: Some(time("2026-11-16T08:05:00Z")),
            },
            json!({
                "dated_trip_id": "S1-out.wd.1@2026-11-16", "line_id": "S1", "vehicle_id": "bus-01",
                "raw_count": 140, "capacity": 136, "seated": 54, "level": "full",
                "out_of_range": true, "flagged_counts": 1,
                "last_recorded_at": "2026-11-16T08:05:00Z"
            }),
        );
        round_trip(
            &StaffTripOccupancy {
                dated_trip_id: "S1-out.wd.1@2026-11-16".into(),
                line_id: "S1".into(),
                vehicle_id: "bus-01".into(),
                raw_count: None,
                capacity: None,
                seated: None,
                level: None,
                out_of_range: false,
                flagged_counts: 0,
                last_recorded_at: None,
            },
            json!({
                "dated_trip_id": "S1-out.wd.1@2026-11-16", "line_id": "S1", "vehicle_id": "bus-01",
                "raw_count": null, "capacity": null, "seated": null, "level": null,
                "out_of_range": false, "flagged_counts": 0, "last_recorded_at": null
            }),
        );
    }

    #[test]
    fn the_trip_history_round_trips() {
        round_trip(
            &StaffTripHistory {
                dated_trip_id: "S1-out.wd.1@2026-11-16".into(),
                active: false,
                current_vehicle_id: Some("bus-01".into()),
                buses: vec![BusOnTrip {
                    vehicle_id: "bus-01".into(),
                    capacity: 136,
                    seated: 54,
                    first_recorded_at: time("2026-11-16T08:00:00Z"),
                    raw_count: -2,
                    level: OccupancyLevel::Low,
                    out_of_range: true,
                    flagged_counts: 1,
                    counts: vec![CountRow {
                        stop_id: "s1-a".into(),
                        boarded: 0,
                        alighted: 2,
                        count_after: -2,
                        flagged: true,
                        recorded_at: time("2026-11-16T08:00:00Z"),
                        sequence: 7,
                    }],
                }],
                unmatched: vec![UnmatchedCount {
                    vehicle_id: "bus-01".into(),
                    stop_id: "nowhere".into(),
                    boarded: 3,
                    alighted: 0,
                    recorded_at: time("2026-11-16T08:01:00Z"),
                    sequence: 8,
                    reason: "unknown_stop".into(),
                }],
            },
            json!({
                "dated_trip_id": "S1-out.wd.1@2026-11-16", "active": false,
                "current_vehicle_id": "bus-01",
                "buses": [{
                    "vehicle_id": "bus-01", "capacity": 136, "seated": 54,
                    "first_recorded_at": "2026-11-16T08:00:00Z", "raw_count": -2, "level": "low",
                    "out_of_range": true, "flagged_counts": 1,
                    "counts": [{
                        "stop_id": "s1-a", "boarded": 0, "alighted": 2, "count_after": -2,
                        "flagged": true, "recorded_at": "2026-11-16T08:00:00Z", "sequence": 7
                    }]
                }],
                "unmatched": [{
                    "vehicle_id": "bus-01", "stop_id": "nowhere", "boarded": 3, "alighted": 0,
                    "recorded_at": "2026-11-16T08:01:00Z", "sequence": 8, "reason": "unknown_stop"
                }]
            }),
        );
    }

    #[test]
    fn capacity_and_report_bodies_round_trip() {
        let admin = Uuid::from_u128(1);
        round_trip(
            &BusCapacity {
                device_id: "bus-01".into(),
                capacity: 100,
                seated: 40,
                default: false,
                changes: vec![CapacityChange {
                    capacity: 100,
                    seated: 40,
                    effective_from: time("2026-11-16T07:00:00Z"),
                    changed_by: admin,
                }],
            },
            json!({
                "device_id": "bus-01", "capacity": 100, "seated": 40, "default": false,
                "changes": [{
                    "capacity": 100, "seated": 40, "effective_from": "2026-11-16T07:00:00Z",
                    "changed_by": admin.to_string()
                }]
            }),
        );
        round_trip(
            &CapacityInput {
                capacity: 100,
                seated: 40,
            },
            json!({"capacity": 100, "seated": 40}),
        );
        assert!(serde_json::from_value::<CapacityInput>(json!({"capacity": 100})).is_err());
        assert!(
            serde_json::from_value::<CapacityInput>(json!({"capacity": 1.5, "seated": 0})).is_err()
        );
        round_trip(
            &OccupancyReport {
                service_date: "2026-11-16".parse().unwrap(),
                line_id: None,
                trips: vec![ReportTrip {
                    dated_trip_id: "S1-out.wd.1@2026-11-16".into(),
                    line_id: "S1".into(),
                    boardings: 15,
                    validated_journeys: 12,
                    difference: 3,
                }],
                unattributed: vec![UnattributedBus {
                    bus_id: "bus-01".into(),
                    validations: 2,
                }],
            },
            json!({
                "service_date": "2026-11-16", "line_id": null,
                "trips": [{
                    "dated_trip_id": "S1-out.wd.1@2026-11-16", "line_id": "S1", "boardings": 15,
                    "validated_journeys": 12, "difference": 3
                }],
                "unattributed": [{"bus_id": "bus-01", "validations": 2}]
            }),
        );
    }

    #[test]
    fn a_live_trip_from_004_without_the_level_still_deserialises() {
        let trip: LiveTrip = serde_json::from_value(json!({
            "dated_trip_id": "S1-out.wd.1@2026-11-16", "line_id": "S1", "vehicle_id": "bus-01",
            "delay_seconds": null, "delay_recorded_at": null,
            "activated_at": "2026-11-16T08:00:00Z"
        }))
        .unwrap();
        assert_eq!(trip.occupancy_level, None);
        let with_level = LiveTrip {
            occupancy_level: Some(OccupancyLevel::Full),
            ..trip
        };
        assert_eq!(
            serde_json::to_value(&with_level).unwrap()["occupancy_level"],
            "full"
        );
    }

    #[test]
    fn passenger_bodies_and_live_trips_carry_no_count_or_flag() {
        let trip = LiveTrip {
            dated_trip_id: "S1-out.wd.1@2026-11-16".into(),
            line_id: "S1".into(),
            vehicle_id: "bus-01".into(),
            delay_seconds: Some(30),
            delay_recorded_at: Some(time("2026-11-16T08:05:00Z")),
            activated_at: time("2026-11-16T08:00:00Z"),
            occupancy_level: Some(OccupancyLevel::Full),
        };
        assert_no_forbidden_key(&serde_json::to_value(&trip).unwrap());
        assert_no_forbidden_key(
            &serde_json::to_value(LiveSnapshot {
                vehicles: vec![],
                trips: vec![trip],
            })
            .unwrap(),
        );
        assert_no_forbidden_key(
            &serde_json::to_value(TripOccupancy {
                dated_trip_id: "S1-out.wd.1@2026-11-16".into(),
                active: true,
                level: Some(OccupancyLevel::Low),
                as_of: Some(time("2026-11-16T08:05:00Z")),
            })
            .unwrap(),
        );
        // The scan itself finds a forbidden key when one is there.
        let staff = serde_json::to_value(StaffTripOccupancy {
            dated_trip_id: "x".into(),
            line_id: "S1".into(),
            vehicle_id: "bus-01".into(),
            raw_count: Some(1),
            capacity: Some(136),
            seated: Some(54),
            level: Some(OccupancyLevel::Low),
            out_of_range: false,
            flagged_counts: 0,
            last_recorded_at: None,
        })
        .unwrap();
        assert!(std::panic::catch_unwind(|| assert_no_forbidden_key(&staff)).is_err());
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

/// A ticket type as staff see it, active or not (FR-38,
/// `specs/010f-admin-tickets/contracts/http-api.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaffTicketType {
    pub id: String,
    pub name: String,
    pub price_cents: i32,
    pub currency: String,
    pub kind: TicketKind,
    /// Days of a `pass_days` type; `None` for every other kind.
    pub period_days: Option<i32>,
    /// Only active types are on sale.
    pub active: bool,
}

impl StaffTicketType {
    /// The fixed shape of `before` and `after` in an audit entry.
    pub(crate) fn audit_values(&self) -> serde_json::Value {
        serde_json::json!({
            "name": self.name,
            "price_cents": self.price_cents,
            "kind": self.kind,
            "period_days": self.period_days,
            "active": self.active,
        })
    }
}

/// `POST /api/v1/admin/ticket-types`. The currency is always EUR (D-17).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateTicketType {
    pub id: String,
    pub name: String,
    pub price_cents: i32,
    pub kind: TicketKind,
    #[serde(default)]
    pub period_days: Option<i32>,
}

/// `PUT /api/v1/admin/ticket-types/{id}`. What a type is (kind, days) never changes, because
/// tickets already sold were issued under it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditTicketType {
    pub name: String,
    pub price_cents: i32,
    pub active: bool,
}

/// `POST /api/v1/admin/tickets/search`: exactly one field. A body, not a query string, so that
/// a passenger's email never reaches an access log or the browser history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TicketSearch {
    #[serde(default)]
    pub ticket_id: Option<Uuid>,
    #[serde(default)]
    pub email: Option<String>,
}

/// A ticket as staff see it. No email, card or QR token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaffTicket {
    pub ticket_id: Uuid,
    pub order_id: Uuid,
    pub account_id: Uuid,
    pub ticket_type_id: String,
    pub issued_at: DateTime<Utc>,
    /// End of a pass; `None` for a single ride.
    pub valid_until: Option<DateTime<Utc>>,
    pub first_validated_at: Option<DateTime<Utc>>,
    pub voided_at: Option<DateTime<Utc>>,
    /// True while a monthly pass will be charged again.
    pub renewing: bool,
}

/// Newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaffTicketList {
    pub items: Vec<StaffTicket>,
    /// The account has older tickets than the ones listed.
    pub more: bool,
}
