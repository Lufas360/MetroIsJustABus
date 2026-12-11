//! SQL of live tracking (`specs/004-live-tracking-delays/data-model.md`, migration
//! `0007_live_tracking.sql`). Functions take a connection so callers decide the transaction.
//! Lock order everywhere: the `vehicle_live` row first, then `live_trips` rows in
//! `dated_trip_id` order (data-model "Lock order").

use chrono::{DateTime, NaiveDate, Utc};
use contracts::{
    api::{
        LiveTrip, LiveTripDetail, LiveTripState, ObservedStopEvent, TripEndReason, VehicleSnapshot,
    },
    telemetry::{StopEventKind, VehicleStatus},
};
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

use super::{matching::TripRef, rules::is_stale};

/// Why a received message produced no effect and was recorded instead (LIV-007).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anomaly {
    ConflictingCopy,
    IdentityMismatch,
    Undecodable,
}

impl Anomaly {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ConflictingCopy => "conflicting_copy",
            Self::IdentityMismatch => "identity_mismatch",
            Self::Undecodable => "undecodable",
        }
    }
}

/// What is known about the sender of an anomalous message. All empty when undecodable.
#[derive(Debug, Clone, Default)]
pub struct Sender<'a> {
    pub vehicle_id: Option<&'a str>,
    pub sequence: Option<i64>,
    pub event_id: Option<Uuid>,
}

/// Records an anomaly with the hash and size of the bytes received, never the bytes.
pub async fn insert_anomaly(
    conn: &mut PgConnection,
    reason: Anomaly,
    sender: &Sender<'_>,
    payload_sha256: &[u8],
    payload_bytes: usize,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO telemetry_anomalies
             (reason, vehicle_id, sequence, event_id, payload_sha256, payload_bytes)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(reason.as_str())
    .bind(sender.vehicle_id)
    .bind(sender.sequence)
    .bind(sender.event_id)
    .bind(payload_sha256)
    .bind(i32::try_from(payload_bytes).unwrap_or(i32::MAX))
    .execute(conn)
    .await?;
    Ok(())
}

/// Result of recording an operational event's identity (research R3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inbox {
    /// First time: the caller applies the effect in the same transaction.
    New,
    /// Same identity and same content: no effect.
    Duplicate,
    /// Same identity, different content: an anomaly, no effect.
    Conflict,
}

pub struct InboxRow<'a> {
    pub vehicle_id: &'a str,
    pub sequence: i64,
    pub event_id: Uuid,
    pub kind: &'a str,
    pub payload: &'a Value,
    pub payload_sha256: &'a [u8],
    pub recorded_at: DateTime<Utc>,
}

/// Inserts the identity, or tells how it compares with the stored one. The primary key makes a
/// concurrent copy wait for the first transaction and then see the conflict.
pub async fn record_inbox(
    conn: &mut PgConnection,
    row: &InboxRow<'_>,
) -> Result<Inbox, sqlx::Error> {
    let inserted = sqlx::query(
        "INSERT INTO telemetry_inbox
             (vehicle_id, sequence, event_id, kind, payload, payload_sha256, recorded_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         ON CONFLICT DO NOTHING",
    )
    .bind(row.vehicle_id)
    .bind(row.sequence)
    .bind(row.event_id)
    .bind(row.kind)
    .bind(row.payload)
    .bind(row.payload_sha256)
    .bind(row.recorded_at)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if inserted == 1 {
        return Ok(Inbox::New);
    }
    let stored: Vec<u8> = sqlx::query_scalar(
        "SELECT payload_sha256 FROM telemetry_inbox WHERE vehicle_id = $1 AND sequence = $2",
    )
    .bind(row.vehicle_id)
    .bind(row.sequence)
    .fetch_one(&mut *conn)
    .await?;
    Ok(if stored == row.payload_sha256 {
        Inbox::Duplicate
    } else {
        Inbox::Conflict
    })
}

/// The vehicle's current trip before this message (data-model `vehicle_live`).
#[derive(Debug, Clone, Default)]
pub struct CurrentTrip {
    pub trip_id: Option<String>,
    pub sequence: Option<i64>,
}

/// Takes the `vehicle_live` row lock, first in the lock order, creating the row if needed.
pub async fn lock_vehicle(
    conn: &mut PgConnection,
    vehicle_id: &str,
) -> Result<CurrentTrip, sqlx::Error> {
    sqlx::query("INSERT INTO vehicle_live (vehicle_id) VALUES ($1) ON CONFLICT DO NOTHING")
        .bind(vehicle_id)
        .execute(&mut *conn)
        .await?;
    let (trip_id, sequence): (Option<String>, Option<i64>) = sqlx::query_as(
        "SELECT current_trip_id, current_trip_sequence FROM vehicle_live
         WHERE vehicle_id = $1 FOR UPDATE",
    )
    .bind(vehicle_id)
    .fetch_one(conn)
    .await?;
    Ok(CurrentTrip { trip_id, sequence })
}

/// Sets the current trip and `trip_known` together (data-model `vehicle_live`). The caller has
/// checked that the sequence is higher than the stored one.
pub async fn set_current_trip(
    conn: &mut PgConnection,
    vehicle_id: &str,
    trip_id: Option<&str>,
    sequence: i64,
    trip_known: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE vehicle_live SET current_trip_id = $2, current_trip_sequence = $3, trip_known = $4,
             updated_at = now()
         WHERE vehicle_id = $1",
    )
    .bind(vehicle_id)
    .bind(trip_id)
    .bind(sequence)
    .bind(trip_known)
    .execute(conn)
    .await?;
    Ok(())
}

pub struct PositionRow<'a> {
    pub vehicle_id: &'a str,
    pub sequence: i64,
    pub lat: f64,
    pub lon: f64,
    pub recorded_at: DateTime<Utc>,
    pub trip_id: Option<&'a str>,
}

/// Applies a position only if its sequence is above the persisted watermark (LIV-001): "a
/// position is applied only with `WHERE position_sequence IS NULL OR position_sequence < $seq`".
/// The caller holds the row lock ([`lock_vehicle`]). Returns whether it was applied.
pub async fn apply_position(
    conn: &mut PgConnection,
    row: &PositionRow<'_>,
) -> Result<bool, sqlx::Error> {
    let applied = sqlx::query(
        "UPDATE vehicle_live SET
             position_sequence = $2, lat = $3, lon = $4, recorded_at = $5, position_trip_id = $6,
             updated_at = now()
         WHERE vehicle_id = $1 AND (position_sequence IS NULL OR position_sequence < $2)",
    )
    .bind(row.vehicle_id)
    .bind(row.sequence)
    .bind(row.lat)
    .bind(row.lon)
    .bind(row.recorded_at)
    .bind(row.trip_id)
    .execute(conn)
    .await?
    .rows_affected();
    Ok(applied == 1)
}

pub fn status_str(status: VehicleStatus) -> &'static str {
    match status {
        VehicleStatus::InService => "in_service",
        VehicleStatus::Breakdown => "breakdown",
        VehicleStatus::OutOfService => "out_of_service",
    }
}

fn parse_status(text: &str) -> Option<VehicleStatus> {
    match text {
        "in_service" => Some(VehicleStatus::InService),
        "breakdown" => Some(VehicleStatus::Breakdown),
        "out_of_service" => Some(VehicleStatus::OutOfService),
        _ => None,
    }
}

/// Applies a status only if its sequence is above the stored one (LIV-010). Creates the vehicle
/// row without a position if needed; such a vehicle is not listed until it has a position (R9).
pub async fn apply_status(
    conn: &mut PgConnection,
    vehicle_id: &str,
    status: VehicleStatus,
    sequence: i64,
) -> Result<bool, sqlx::Error> {
    let applied = sqlx::query(
        "INSERT INTO vehicle_live (vehicle_id, status, status_sequence) VALUES ($1, $2, $3)
         ON CONFLICT (vehicle_id) DO UPDATE SET
             status = EXCLUDED.status,
             status_sequence = EXCLUDED.status_sequence,
             updated_at = now()
         WHERE vehicle_live.status_sequence IS NULL
            OR vehicle_live.status_sequence < EXCLUDED.status_sequence",
    )
    .bind(vehicle_id)
    .bind(status_str(status))
    .bind(sequence)
    .execute(conn)
    .await?
    .rows_affected();
    Ok(applied == 1)
}

type VehicleRow = (
    String,
    Option<String>,
    f64,
    f64,
    DateTime<Utc>,
    Option<String>,
    bool,
    Option<i32>,
);

const VEHICLE_COLUMNS: &str = "SELECT v.vehicle_id, v.current_trip_id, v.lat, v.lon, v.recorded_at,
        v.status, v.trip_known, CASE WHEN t.state = 'active' THEN t.delay_seconds END
    FROM vehicle_live v
    LEFT JOIN live_trips t ON t.dated_trip_id = v.current_trip_id
    WHERE v.position_sequence IS NOT NULL";

fn vehicle(row: VehicleRow, now: DateTime<Utc>) -> VehicleSnapshot {
    let (vehicle_id, trip_id, lat, lon, recorded_at, status, trip_known, delay) = row;
    VehicleSnapshot {
        vehicle_id,
        trip_id,
        lat,
        lon,
        recorded_at,
        stale: is_stale(recorded_at, now),
        status: status.as_deref().and_then(parse_status),
        trip_known,
        delay_seconds: delay.map(i64::from),
    }
}

/// Vehicles with a position, ordered by id, with `stale` computed against `now` (LIV-002).
/// `trip_id`, `trip_known` and `delay_seconds` all describe the vehicle's current trip, and the
/// delay is that trip's only while it is active (contracts/http-api.md).
pub async fn list_vehicles(
    conn: &mut PgConnection,
    now: DateTime<Utc>,
) -> Result<Vec<VehicleSnapshot>, sqlx::Error> {
    let rows: Vec<VehicleRow> = sqlx::query_as(&format!("{VEHICLE_COLUMNS} ORDER BY v.vehicle_id"))
        .fetch_all(conn)
        .await?;
    Ok(rows.into_iter().map(|row| vehicle(row, now)).collect())
}

/// One vehicle as listed by [`list_vehicles`]; `None` until it has a position.
pub async fn vehicle_snapshot(
    conn: &mut PgConnection,
    vehicle_id: &str,
    now: DateTime<Utc>,
) -> Result<Option<VehicleSnapshot>, sqlx::Error> {
    let row: Option<VehicleRow> =
        sqlx::query_as(&format!("{VEHICLE_COLUMNS} AND v.vehicle_id = $1"))
            .bind(vehicle_id)
            .fetch_optional(conn)
            .await?;
    Ok(row.map(|row| vehicle(row, now)))
}

/// Vehicles whose current trip is `dated_trip_id`, ordered by id (hub fan-out, research R7).
pub async fn vehicles_on_trip(
    conn: &mut PgConnection,
    dated_trip_id: &str,
    now: DateTime<Utc>,
) -> Result<Vec<VehicleSnapshot>, sqlx::Error> {
    let rows: Vec<VehicleRow> = sqlx::query_as(&format!(
        "{VEHICLE_COLUMNS} AND v.current_trip_id = $1 ORDER BY v.vehicle_id"
    ))
    .bind(dated_trip_id)
    .fetch_all(conn)
    .await?;
    Ok(rows.into_iter().map(|row| vehicle(row, now)).collect())
}

/// Tells every instance's hub that a vehicle or trip row changed. PostgreSQL delivers it only
/// when the transaction commits, and folds repeats of the same payload in one transaction.
pub async fn notify(conn: &mut PgConnection, kind: &str, id: &str) -> Result<(), sqlx::Error> {
    let payload = serde_json::json!({ "kind": kind, "id": id }).to_string();
    sqlx::query("SELECT pg_notify('live_changes', $1)")
        .bind(payload)
        .execute(conn)
        .await?;
    Ok(())
}

/// A trip row as locked for one change (research R5).
#[derive(Debug, Clone)]
pub struct TripLock {
    pub active: bool,
    pub ended_reason: Option<TripEndReason>,
    pub vehicle_id: String,
    pub delay_seconds: Option<i32>,
    pub delay_key: Option<(DateTime<Utc>, i64)>,
}

/// Creates the trip as active, taking the lock on the new row. False if it already existed.
pub async fn insert_trip(
    conn: &mut PgConnection,
    trip: &TripRef,
    vehicle_id: &str,
    recorded_at: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let inserted = sqlx::query(
        "INSERT INTO live_trips (dated_trip_id, planned_trip_id, service_date, line_id, vehicle_id,
             state, activated_at, last_telemetry_at)
         VALUES ($1, $2, $3, $4, $5, 'active', $6, $7)
         ON CONFLICT (dated_trip_id) DO NOTHING",
    )
    .bind(&trip.dated_trip_id)
    .bind(&trip.planned_trip_id)
    .bind(trip.service_date)
    .bind(&trip.line_id)
    .bind(vehicle_id)
    .bind(now)
    .bind(recorded_at)
    .execute(conn)
    .await?
    .rows_affected();
    Ok(inserted == 1)
}

type TripLockRow = (
    String,
    Option<String>,
    String,
    Option<i32>,
    Option<DateTime<Utc>>,
    Option<i64>,
);

pub async fn lock_trip(
    conn: &mut PgConnection,
    dated_trip_id: &str,
) -> Result<Option<TripLock>, sqlx::Error> {
    let row: Option<TripLockRow> = sqlx::query_as(
        "SELECT state, ended_reason, vehicle_id, delay_seconds, delay_recorded_at, delay_sequence
         FROM live_trips WHERE dated_trip_id = $1 FOR UPDATE",
    )
    .bind(dated_trip_id)
    .fetch_optional(conn)
    .await?;
    Ok(row.map(
        |(state, ended_reason, vehicle_id, delay_seconds, recorded_at, sequence)| TripLock {
            active: state == "active",
            ended_reason: ended_reason.as_deref().and_then(TripEndReason::parse),
            vehicle_id,
            delay_seconds,
            delay_key: recorded_at.zip(sequence),
        },
    ))
}

/// Telemetry naming an active trip: the latest `recorded_at` is kept, and its vehicle becomes
/// the trip's current vehicle (data-model `live_trips.vehicle_id`).
pub async fn touch_trip(
    conn: &mut PgConnection,
    dated_trip_id: &str,
    vehicle_id: &str,
    recorded_at: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE live_trips SET
             vehicle_id = CASE WHEN $3 > last_telemetry_at THEN $2 ELSE vehicle_id END,
             last_telemetry_at = GREATEST(last_telemetry_at, $3),
             updated_at = now()
         WHERE dated_trip_id = $1",
    )
    .bind(dated_trip_id)
    .bind(vehicle_id)
    .bind(recorded_at)
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn revive_trip(
    conn: &mut PgConnection,
    dated_trip_id: &str,
    vehicle_id: &str,
    recorded_at: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE live_trips SET state = 'active', ended_reason = NULL, ended_at = NULL,
             vehicle_id = $2, last_telemetry_at = GREATEST(last_telemetry_at, $3), updated_at = now()
         WHERE dated_trip_id = $1",
    )
    .bind(dated_trip_id)
    .bind(vehicle_id)
    .bind(recorded_at)
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn end_trip(
    conn: &mut PgConnection,
    dated_trip_id: &str,
    reason: TripEndReason,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE live_trips SET state = 'ended', ended_reason = $2, ended_at = $3, updated_at = now()
         WHERE dated_trip_id = $1",
    )
    .bind(dated_trip_id)
    .bind(reason.as_str())
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn set_trip_delay(
    conn: &mut PgConnection,
    dated_trip_id: &str,
    delay_seconds: i32,
    event_id: Uuid,
    recorded_at: DateTime<Utc>,
    sequence: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE live_trips SET delay_seconds = $2, delay_event_id = $3, delay_recorded_at = $4,
             delay_sequence = $5, updated_at = now()
         WHERE dated_trip_id = $1",
    )
    .bind(dated_trip_id)
    .bind(delay_seconds)
    .bind(event_id)
    .bind(recorded_at)
    .bind(sequence)
    .execute(conn)
    .await?;
    Ok(())
}

/// The matched part of a stop event: position on the trip, scheduled time used, signed delay.
pub struct Matched {
    pub stop_position: i32,
    pub scheduled_at: DateTime<Utc>,
    pub delay_seconds: i32,
}

pub struct StopRow<'a> {
    pub event_id: Uuid,
    pub vehicle_id: &'a str,
    pub sequence: i64,
    pub dated_trip_id: &'a str,
    pub planned_trip_id: Option<&'a str>,
    pub service_date: Option<NaiveDate>,
    pub stop_id: &'a str,
    pub kind: StopEventKind,
    pub recorded_at: DateTime<Utc>,
    /// `Ok` when matched, `Err(unmatched_reason)` otherwise.
    pub outcome: Result<&'a Matched, &'static str>,
}

fn kind_str(kind: StopEventKind) -> &'static str {
    match kind {
        StopEventKind::Arrival => "arrival",
        StopEventKind::Departure => "departure",
    }
}

/// Inserts a stop event. Rows of this table are never updated (FR-44).
pub async fn insert_stop_event(
    conn: &mut PgConnection,
    row: &StopRow<'_>,
) -> Result<(), sqlx::Error> {
    let matched = row.outcome.ok();
    sqlx::query(
        "INSERT INTO stop_events (event_id, vehicle_id, sequence, dated_trip_id, planned_trip_id,
             service_date, stop_id, kind, recorded_at, stop_position, scheduled_at, delay_seconds,
             unmatched_reason)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
    )
    .bind(row.event_id)
    .bind(row.vehicle_id)
    .bind(row.sequence)
    .bind(row.dated_trip_id)
    .bind(row.planned_trip_id)
    .bind(row.service_date)
    .bind(row.stop_id)
    .bind(kind_str(row.kind))
    .bind(row.recorded_at)
    .bind(matched.map(|m| m.stop_position))
    .bind(matched.map(|m| m.scheduled_at))
    .bind(matched.map(|m| m.delay_seconds))
    .bind(row.outcome.err())
    .execute(conn)
    .await?;
    Ok(())
}

/// The lowest position of `stop_id` on the planned trip without a matched event of this kind,
/// with its elapsed seconds; `Err` with the unmatched reason otherwise (research R4 step 3).
pub async fn free_stop_position(
    conn: &mut PgConnection,
    trip: &TripRef,
    stop_id: &str,
    kind: StopEventKind,
) -> Result<Result<(i32, i32), &'static str>, sqlx::Error> {
    let free: Option<(i32, i32)> = sqlx::query_as(
        // An arrival is compared with the stop's arrival time, or with its departure when the
        // arrival is unknown (001b; André's review of #66, 2026-11-30).
        "SELECT st.position,
                CASE WHEN $4 = 'arrival'
                     THEN coalesce(st.arrival_elapsed_seconds, st.elapsed_seconds)
                     ELSE st.elapsed_seconds END
         FROM stop_times st
         WHERE st.planned_trip_id = $1 AND st.stop_id = $2
           AND NOT EXISTS (
               SELECT 1 FROM stop_events e
               WHERE e.dated_trip_id = $3 AND e.stop_position = st.position AND e.kind = $4
                 AND e.unmatched_reason IS NULL)
         ORDER BY st.position LIMIT 1",
    )
    .bind(&trip.planned_trip_id)
    .bind(stop_id)
    .bind(&trip.dated_trip_id)
    .bind(kind_str(kind))
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(found) = free {
        return Ok(Ok(found));
    }
    Ok(Err(
        if stop_on_trip(conn, &trip.planned_trip_id, stop_id).await? {
            "stop_already_recorded"
        } else {
            "unknown_stop"
        },
    ))
}

/// Whether `stop_id` is a stop of the planned trip (research R4 step 3; also 012's count matching).
pub(crate) async fn stop_on_trip(
    conn: &mut PgConnection,
    planned_trip_id: &str,
    stop_id: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM stop_times WHERE planned_trip_id = $1 AND stop_id = $2)",
    )
    .bind(planned_trip_id)
    .bind(stop_id)
    .fetch_one(conn)
    .await
}

pub async fn last_stop_position(
    conn: &mut PgConnection,
    planned_trip_id: &str,
) -> Result<Option<i32>, sqlx::Error> {
    sqlx::query_scalar("SELECT max(position) FROM stop_times WHERE planned_trip_id = $1")
        .bind(planned_trip_id)
        .fetch_one(conn)
        .await
}

/// One entry of the delay feed for 005 (contracts/delay-feed.md). The caller holds the trip's
/// row lock, so `seq` is drawn under it and follows commit order for this trip.
pub async fn insert_log(
    conn: &mut PgConnection,
    dated_trip_id: &str,
    change: &str,
    delay_seconds: Option<i32>,
    ended_reason: Option<TripEndReason>,
    cause_event_id: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO trip_delay_log (dated_trip_id, change, delay_seconds, ended_reason, cause_event_id)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(dated_trip_id)
    .bind(change)
    .bind(delay_seconds)
    .bind(ended_reason.map(TripEndReason::as_str))
    .bind(cause_event_id)
    .execute(conn)
    .await?;
    Ok(())
}

type LiveTripRow = (
    String,
    String,
    String,
    Option<i32>,
    Option<DateTime<Utc>>,
    DateTime<Utc>,
    String,
    Option<String>,
    // 012: `raw_count` and `capacity` of the current vehicle on the trip, when it has a count.
    Option<i64>,
    Option<i32>,
);

/// `(stop_id, stop_position, kind, recorded_at, scheduled_at, delay_seconds)`.
type ObservedRow = (String, i32, String, DateTime<Utc>, DateTime<Utc>, i32);

/// The trip row and, since 012, the occupancy of its current vehicle (012 research R7, OCC-003).
/// Both tables have `dated_trip_id` and `vehicle_id`, so callers qualify their clauses with `t.`.
const LIVE_TRIP_COLUMNS: &str = "SELECT t.dated_trip_id, t.line_id, t.vehicle_id,
    t.delay_seconds, t.delay_recorded_at, t.activated_at, t.state, t.ended_reason,
    o.raw_count, o.capacity
    FROM live_trips t
    LEFT JOIN trip_occupancy o
        ON o.dated_trip_id = t.dated_trip_id AND o.vehicle_id = t.vehicle_id";

fn live_trip(
    (
        dated_trip_id,
        line_id,
        vehicle_id,
        delay,
        delay_recorded_at,
        activated_at,
        _,
        _,
        raw_count,
        capacity,
    ): LiveTripRow,
) -> LiveTrip {
    LiveTrip {
        dated_trip_id,
        line_id,
        vehicle_id,
        delay_seconds: delay.map(i64::from),
        delay_recorded_at,
        activated_at,
        // The level only, never the count (OCC-009); unknown without a count (OCC-003).
        occupancy_level: raw_count
            .zip(capacity)
            .map(|(raw, capacity)| crate::occupancy::rules::level(raw, capacity)),
    }
}

/// Active trips ordered by id (`GET /api/v1/live/trips`).
pub async fn list_live_trips(conn: &mut PgConnection) -> Result<Vec<LiveTrip>, sqlx::Error> {
    let rows: Vec<LiveTripRow> = sqlx::query_as(&format!(
        "{LIVE_TRIP_COLUMNS} WHERE t.state = 'active' ORDER BY t.dated_trip_id"
    ))
    .fetch_all(conn)
    .await?;
    Ok(rows.into_iter().map(live_trip).collect())
}

/// A trip as the hub needs it: the `LiveTrip`, whether it is active, and why it ended.
pub async fn live_trip_state(
    conn: &mut PgConnection,
    dated_trip_id: &str,
) -> Result<Option<(LiveTrip, bool, Option<TripEndReason>)>, sqlx::Error> {
    let row: Option<LiveTripRow> =
        sqlx::query_as(&format!("{LIVE_TRIP_COLUMNS} WHERE t.dated_trip_id = $1"))
            .bind(dated_trip_id)
            .fetch_optional(conn)
            .await?;
    Ok(row.map(|row| {
        let active = row.6 == "active";
        let reason = row.7.as_deref().and_then(TripEndReason::parse);
        (live_trip(row), active, reason)
    }))
}

/// One trip, active or ended, with its matched stop events in stop order, arrival first.
pub async fn live_trip_detail(
    conn: &mut PgConnection,
    dated_trip_id: &str,
) -> Result<Option<LiveTripDetail>, sqlx::Error> {
    let row: Option<LiveTripRow> =
        sqlx::query_as(&format!("{LIVE_TRIP_COLUMNS} WHERE t.dated_trip_id = $1"))
            .bind(dated_trip_id)
            .fetch_optional(&mut *conn)
            .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let state = if row.6 == "active" {
        LiveTripState::Active
    } else {
        LiveTripState::Ended
    };
    let ended_reason = row.7.as_deref().and_then(TripEndReason::parse);
    let events: Vec<ObservedRow> = sqlx::query_as(
        "SELECT stop_id, stop_position, kind, recorded_at, scheduled_at, delay_seconds
         FROM stop_events WHERE dated_trip_id = $1 AND unmatched_reason IS NULL
         ORDER BY stop_position, kind",
    )
    .bind(dated_trip_id)
    .fetch_all(conn)
    .await?;
    Ok(Some(LiveTripDetail {
        trip: live_trip(row),
        state,
        ended_reason,
        stop_events: events
            .into_iter()
            .map(
                |(stop_id, stop_position, kind, recorded_at, scheduled_at, delay)| {
                    ObservedStopEvent {
                        stop_id,
                        stop_position,
                        kind: if kind == "arrival" {
                            StopEventKind::Arrival
                        } else {
                            StopEventKind::Departure
                        },
                        recorded_at,
                        scheduled_at,
                        delay_seconds: i64::from(delay),
                    }
                },
            )
            .collect(),
    }))
}

/// One entry of the delay feed (contracts/delay-feed.md).
#[derive(Debug, Clone, PartialEq)]
pub struct DelayLogEntry {
    pub seq: i64,
    pub dated_trip_id: String,
    /// `trip_activated`, `delay_changed` or `trip_ended`.
    pub change: String,
    pub delay_seconds: Option<i32>,
    pub ended_reason: Option<TripEndReason>,
    pub cause_event_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

type DelayLogRow = (
    i64,
    String,
    String,
    Option<i32>,
    Option<String>,
    Option<Uuid>,
    DateTime<Utc>,
);

/// Up to `limit` entries of one dated trip with `seq > cursor`, in `seq` order, for feature
/// 005 to build on.
///
/// Guarantee 4 of `contracts/delay-feed.md`: **per dated trip**, `seq` order equals commit
/// order, because every writer holds the trip's row lock while it draws `seq`. **Across trips it
/// does not**: a transaction can draw a lower `seq` for one trip and commit after a higher `seq`
/// of another trip, so a single global cursor can skip it for good. Keep one cursor per trip and
/// read each trip with this function.
pub async fn delay_log_after(
    conn: &mut PgConnection,
    dated_trip_id: &str,
    cursor: i64,
    limit: i64,
) -> Result<Vec<DelayLogEntry>, sqlx::Error> {
    let rows: Vec<DelayLogRow> = sqlx::query_as(
        "SELECT seq, dated_trip_id, change, delay_seconds, ended_reason, cause_event_id, created_at
         FROM trip_delay_log WHERE dated_trip_id = $1 AND seq > $2 ORDER BY seq LIMIT $3",
    )
    .bind(dated_trip_id)
    .bind(cursor)
    .bind(limit)
    .fetch_all(conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(
                seq,
                dated_trip_id,
                change,
                delay_seconds,
                ended_reason,
                cause_event_id,
                created_at,
            )| {
                DelayLogEntry {
                    seq,
                    dated_trip_id,
                    change,
                    delay_seconds,
                    ended_reason: ended_reason.as_deref().and_then(TripEndReason::parse),
                    cause_event_id,
                    created_at,
                }
            },
        )
        .collect())
}
