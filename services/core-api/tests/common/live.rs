//! Helpers for the live-tracking tests (004 tasks T011): the 001 test network, telemetry
//! envelopes built from the shared contract types, and schedule edits made directly in SQL.

use chrono::{DateTime, Utc};
use contracts::{
    Envelope, Event,
    telemetry::{
        PassengerCount, PositionReport, StopEvent, StopEventKind, TelemetryMessage, VehicleStatus,
        VehicleStatusReport,
    },
};
use core_api::network::load::load;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use super::network::{bytes, mini_snapshot};

/// A Monday: the working-day timetable of the mini network runs.
pub const MONDAY: &str = "2026-11-16";
/// First outbound S1 trip of the mini network: stops `s1-a`, `hub`, `s1-b` at 08:00, 08:05 and
/// 08:10 Lisbon time (UTC in November).
pub const S1_TRIP: &str = "S1-out.wd.1@2026-11-16";

pub async fn load_network(pool: &PgPool) {
    load(pool, &bytes(&mini_snapshot()))
        .await
        .expect("the mini snapshot loads");
}

pub fn at(text: &str) -> DateTime<Utc> {
    text.parse().unwrap()
}

/// The envelope the gateway publishes: deterministic id and `occurred_at = recorded_at`.
fn envelope<T: Event>(message: &TelemetryMessage, data: T) -> Vec<u8> {
    let mut envelope = Envelope::with_id(message.event_id(), data);
    envelope.occurred_at = message.recorded_at();
    serde_json::to_vec(&envelope).unwrap()
}

pub fn position_report(
    vehicle: &str,
    sequence: u64,
    trip: Option<&str>,
    recorded_at: DateTime<Utc>,
) -> PositionReport {
    PositionReport {
        vehicle_id: vehicle.to_owned(),
        trip_id: trip.map(str::to_owned),
        lat: 40.15,
        lon: -8.35,
        recorded_at,
        sequence,
    }
}

pub fn position_bytes(report: PositionReport) -> Vec<u8> {
    envelope(&TelemetryMessage::Position(report.clone()), report)
}

pub fn position(
    vehicle: &str,
    sequence: u64,
    trip: Option<&str>,
    recorded_at: DateTime<Utc>,
) -> Vec<u8> {
    position_bytes(position_report(vehicle, sequence, trip, recorded_at))
}

pub fn status_report(
    vehicle: &str,
    sequence: u64,
    status: VehicleStatus,
    recorded_at: DateTime<Utc>,
) -> VehicleStatusReport {
    VehicleStatusReport {
        vehicle_id: vehicle.to_owned(),
        status,
        recorded_at,
        sequence,
    }
}

pub fn status_bytes(report: VehicleStatusReport) -> Vec<u8> {
    envelope(&TelemetryMessage::Status(report.clone()), report)
}

pub fn status(
    vehicle: &str,
    sequence: u64,
    status: VehicleStatus,
    recorded_at: DateTime<Utc>,
) -> Vec<u8> {
    status_bytes(status_report(vehicle, sequence, status, recorded_at))
}

pub fn stop_event(
    vehicle: &str,
    sequence: u64,
    trip: &str,
    stop: &str,
    kind: StopEventKind,
    recorded_at: DateTime<Utc>,
) -> StopEvent {
    StopEvent {
        vehicle_id: vehicle.to_owned(),
        trip_id: trip.to_owned(),
        stop_id: stop.to_owned(),
        event: kind,
        recorded_at,
        sequence,
    }
}

pub fn stop_bytes(event: StopEvent) -> Vec<u8> {
    envelope(&TelemetryMessage::Stop(event.clone()), event)
}

/// A door count (012 T009): `boarded` and `alighted` are the people counted at that stop.
pub fn passenger_count(
    vehicle: &str,
    trip: &str,
    stop: &str,
    boarded: u32,
    alighted: u32,
    recorded_at: DateTime<Utc>,
    sequence: u64,
) -> PassengerCount {
    PassengerCount {
        vehicle_id: vehicle.to_owned(),
        trip_id: trip.to_owned(),
        stop_id: stop.to_owned(),
        boarded,
        alighted,
        recorded_at,
        sequence,
    }
}

/// The envelope the gateway publishes for a count, like [`stop_bytes`].
pub fn count_bytes(count: PassengerCount) -> Vec<u8> {
    envelope(&TelemetryMessage::PassengerCount(count.clone()), count)
}

/// Stores a capacity change of bus `device` (created if needed) directly, with a known
/// `effective_from`, as `PUT /api/v1/admin/devices/{id}/capacity` would (012 T009).
pub async fn insert_capacity(
    pool: &PgPool,
    device: &str,
    capacity: i32,
    seated: i32,
    effective_from: DateTime<Utc>,
) {
    super::ensure_bus(pool, device).await;
    sqlx::query(
        "INSERT INTO bus_capacity_changes (device_id, capacity, seated, effective_from, changed_by)
         VALUES ($1, $2, $3, $4, '00000000-0000-0000-0000-000000000001')",
    )
    .bind(device)
    .bind(capacity)
    .bind(seated)
    .bind(effective_from)
    .execute(pool)
    .await
    .unwrap();
}

/// An envelope whose id is not `UUIDv5(vehicle_id:sequence)`.
pub fn with_wrong_id(bytes: &[u8]) -> Vec<u8> {
    let mut value: Value = serde_json::from_slice(bytes).unwrap();
    value["event_id"] = Value::String(Uuid::new_v4().to_string());
    serde_json::to_vec(&value).unwrap()
}

/// A planned trip of the S1 working-day timetable that visits `hub` twice, inserted directly so
/// the snapshot validator does not refuse it. Returns its id.
pub async fn insert_trip_visiting_hub_twice(pool: &PgPool) -> &'static str {
    insert_trip(
        pool,
        "S1-out.wd.loop",
        "S1.wd.official",
        &[
            ("s1-a", 39600),
            ("hub", 39900),
            ("s1-b", 40200),
            ("hub", 40500),
        ],
    )
    .await;
    "S1-out.wd.loop"
}

/// A planned trip whose last stops run after midnight of its service date. Returns its id.
pub async fn insert_after_midnight_trip(pool: &PgPool) -> &'static str {
    insert_trip(
        pool,
        "S1-out.wd.night",
        "S1.wd.official",
        &[("s1-a", 86100), ("hub", 86400), ("s1-b", 86700)],
    )
    .await;
    "S1-out.wd.night"
}

/// A trip of a `derived` S1 working-day timetable, which is not the active one by default.
pub async fn insert_derived_trip(pool: &PgPool) -> &'static str {
    sqlx::query(
        "INSERT INTO timetables (id, line_id, day_type, kind, valid_from, source_record_id)
         VALUES ('S1.wd.derived', 'S1', 'working_day', 'derived', '2026-09-10', 'netex-metro-mondego')",
    )
    .execute(pool)
    .await
    .unwrap();
    insert_trip(
        pool,
        "S1-out.wd.derived.1",
        "S1.wd.derived",
        &[("s1-a", 28800), ("hub", 29100), ("s1-b", 29400)],
    )
    .await;
    "S1-out.wd.derived.1"
}

async fn insert_trip(pool: &PgPool, id: &str, timetable: &str, stops: &[(&str, i32)]) {
    sqlx::query(
        "INSERT INTO planned_trips (id, timetable_id, variant_id) VALUES ($1, $2, 'S1-out')",
    )
    .bind(id)
    .bind(timetable)
    .execute(pool)
    .await
    .unwrap();
    for (index, (stop, elapsed)) in stops.iter().enumerate() {
        sqlx::query(
            "INSERT INTO stop_times (planned_trip_id, position, stop_id, elapsed_seconds)
             VALUES ($1, $2, $3, $4)",
        )
        .bind(id)
        .bind(i32::try_from(index + 1).unwrap())
        .bind(stop)
        .bind(elapsed)
        .execute(pool)
        .await
        .unwrap();
    }
}

pub async fn retire_trip(pool: &PgPool, planned_trip_id: &str) {
    sqlx::query("UPDATE planned_trips SET in_service = false WHERE id = $1")
        .bind(planned_trip_id)
        .execute(pool)
        .await
        .unwrap();
}

/// Moves every scheduled time of a planned trip, departures and known arrivals (001b), as a new
/// snapshot with changed times would.
pub async fn shift_schedule(pool: &PgPool, planned_trip_id: &str, seconds: i32) {
    sqlx::query(
        "UPDATE stop_times SET elapsed_seconds = elapsed_seconds + $2,
             arrival_elapsed_seconds = arrival_elapsed_seconds + $2
         WHERE planned_trip_id = $1",
    )
    .bind(planned_trip_id)
    .bind(seconds)
    .execute(pool)
    .await
    .unwrap();
}

/// A second pool on the same database: what a restarted process would see.
pub async fn restarted(pool: &PgPool) -> PgPool {
    PgPool::connect_with(pool.connect_options().as_ref().clone())
        .await
        .unwrap()
}

/// Second outbound S1 trip of the mini network on [`MONDAY`]: 09:00, 09:05, 09:10.
pub const S1_TRIP_2: &str = "S1-out.wd.2@2026-11-16";

pub mod run {
    //! Calls the handlers with an injected clock and panics on a transient error.
    use chrono::{DateTime, Utc};
    use contracts::telemetry::StopEventKind;
    use core_api::{
        live::consumer::{Outcome, handle_operational_at, handle_position_at},
        network::ActiveTimetable,
    };
    use sqlx::PgPool;

    pub const ACTIVE: ActiveTimetable = ActiveTimetable::Official;

    pub async fn send_position(
        pool: &PgPool,
        vehicle: &str,
        sequence: u64,
        trip: Option<&str>,
        recorded_at: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Outcome {
        let bytes = super::position(vehicle, sequence, trip, recorded_at);
        handle_position_at(pool, ACTIVE, &bytes, now).await.unwrap()
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn stop(
        pool: &PgPool,
        vehicle: &str,
        sequence: u64,
        trip: &str,
        stop: &str,
        kind: StopEventKind,
        recorded_at: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Outcome {
        let bytes = super::stop_bytes(super::stop_event(
            vehicle,
            sequence,
            trip,
            stop,
            kind,
            recorded_at,
        ));
        handle_operational_at(pool, ACTIVE, &bytes, now)
            .await
            .unwrap()
    }
}

/// `(state, ended_reason, vehicle_id, delay_seconds)` of a dated trip, if it ever became active.
pub async fn trip_row(
    pool: &PgPool,
    dated_trip_id: &str,
) -> Option<(String, Option<String>, String, Option<i32>)> {
    sqlx::query_as(
        "SELECT state, ended_reason, vehicle_id, delay_seconds FROM live_trips WHERE dated_trip_id = $1",
    )
    .bind(dated_trip_id)
    .fetch_optional(pool)
    .await
    .unwrap()
}

/// `(current_trip_id, current_trip_sequence, trip_known)` of a vehicle.
pub async fn current_trip(pool: &PgPool, vehicle: &str) -> (Option<String>, Option<i64>, bool) {
    sqlx::query_as(
        "SELECT current_trip_id, current_trip_sequence, trip_known FROM vehicle_live WHERE vehicle_id = $1",
    )
    .bind(vehicle)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// The delay log as `(dated_trip_id, change, delay_seconds, ended_reason)`, in `seq` order.
pub async fn delay_log(pool: &PgPool) -> Vec<(String, String, Option<i32>, Option<String>)> {
    sqlx::query_as(
        "SELECT dated_trip_id, change, delay_seconds, ended_reason FROM trip_delay_log ORDER BY seq",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

pub mod occupancy {
    //! 012: calls the count handler and reads the occupancy tables (T009).
    use chrono::{DateTime, Utc};
    use core_api::{live::consumer::Outcome, occupancy::consumer::handle_count};
    use sqlx::PgPool;

    use super::run::ACTIVE;

    /// Sends one count through the handler; panics on a transient error.
    #[allow(clippy::too_many_arguments)]
    pub async fn send_count(
        pool: &PgPool,
        vehicle: &str,
        sequence: u64,
        trip: &str,
        stop: &str,
        boarded: u32,
        alighted: u32,
        recorded_at: DateTime<Utc>,
    ) -> Outcome {
        let bytes = super::count_bytes(super::passenger_count(
            vehicle,
            trip,
            stop,
            boarded,
            alighted,
            recorded_at,
            sequence,
        ));
        handle_count(pool, ACTIVE, &bytes).await.unwrap()
    }

    /// A `trip_occupancy` row without its `updated_at`.
    #[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
    pub struct Summary {
        pub first_recorded_at: DateTime<Utc>,
        pub capacity: i32,
        pub seated: i32,
        pub raw_count: i64,
        pub out_of_range: bool,
        pub flagged_counts: i32,
        pub count_events: i32,
        pub last_recorded_at: DateTime<Utc>,
        pub last_sequence: i64,
    }

    pub async fn summary(pool: &PgPool, trip: &str, vehicle: &str) -> Option<Summary> {
        sqlx::query_as(
            "SELECT first_recorded_at, capacity, seated, raw_count, out_of_range, flagged_counts,
                    count_events, last_recorded_at, last_sequence
             FROM trip_occupancy WHERE dated_trip_id = $1 AND vehicle_id = $2",
        )
        .bind(trip)
        .bind(vehicle)
        .fetch_optional(pool)
        .await
        .unwrap()
    }

    /// Every `trip_occupancy` row as text, without `updated_at`, in key order.
    pub async fn occupancy_dump(pool: &PgPool) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT (to_jsonb(o) - 'updated_at')::text FROM trip_occupancy o
             ORDER BY dated_trip_id, vehicle_id",
        )
        .fetch_all(pool)
        .await
        .unwrap()
    }

    /// `(vehicle_id, sequence, dated_trip_id, unmatched_reason)` of every stored count.
    pub async fn stored_counts(pool: &PgPool) -> Vec<(String, i64, String, Option<String>)> {
        sqlx::query_as(
            "SELECT vehicle_id, sequence, dated_trip_id, unmatched_reason FROM passenger_counts
             ORDER BY vehicle_id, sequence",
        )
        .fetch_all(pool)
        .await
        .unwrap()
    }
}
