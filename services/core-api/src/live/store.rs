//! SQL of live tracking (`specs/004-live-tracking-delays/data-model.md`, migration
//! `0006_live_tracking.sql`). Functions take a connection so callers decide the transaction.
//! Lock order everywhere: the `vehicle_live` row first, then `live_trips` rows in
//! `dated_trip_id` order (data-model "Lock order").

use chrono::{DateTime, Utc};
use contracts::{api::VehicleSnapshot, telemetry::VehicleStatus};
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

use super::rules::is_stale;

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

pub struct PositionRow<'a> {
    pub vehicle_id: &'a str,
    pub sequence: i64,
    pub lat: f64,
    pub lon: f64,
    pub recorded_at: DateTime<Utc>,
    pub trip_id: Option<&'a str>,
    pub trip_known: bool,
}

/// Applies a position only if its sequence is above the persisted watermark (LIV-001): "a
/// position is applied only with `WHERE position_sequence IS NULL OR position_sequence < $seq`".
/// Takes the `vehicle_live` row lock. Returns whether it was applied.
pub async fn apply_position(
    conn: &mut PgConnection,
    row: &PositionRow<'_>,
) -> Result<bool, sqlx::Error> {
    let applied = sqlx::query(
        "INSERT INTO vehicle_live
             (vehicle_id, position_sequence, lat, lon, recorded_at, position_trip_id, trip_known)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         ON CONFLICT (vehicle_id) DO UPDATE SET
             position_sequence = EXCLUDED.position_sequence,
             lat = EXCLUDED.lat,
             lon = EXCLUDED.lon,
             recorded_at = EXCLUDED.recorded_at,
             position_trip_id = EXCLUDED.position_trip_id,
             trip_known = EXCLUDED.trip_known,
             updated_at = now()
         WHERE vehicle_live.position_sequence IS NULL
            OR vehicle_live.position_sequence < EXCLUDED.position_sequence",
    )
    .bind(row.vehicle_id)
    .bind(row.sequence)
    .bind(row.lat)
    .bind(row.lon)
    .bind(row.recorded_at)
    .bind(row.trip_id)
    .bind(row.trip_known)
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
);

/// Vehicles with a position, ordered by id, with `stale` computed against `now` (LIV-002).
/// `delay_seconds` stays null until the trip lifecycle exists (tasks T027).
pub async fn list_vehicles(
    conn: &mut PgConnection,
    now: DateTime<Utc>,
) -> Result<Vec<VehicleSnapshot>, sqlx::Error> {
    let rows: Vec<VehicleRow> = sqlx::query_as(
        "SELECT vehicle_id, position_trip_id, lat, lon, recorded_at, status, trip_known
         FROM vehicle_live WHERE position_sequence IS NOT NULL ORDER BY vehicle_id",
    )
    .fetch_all(conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(vehicle_id, trip_id, lat, lon, recorded_at, status, trip_known)| VehicleSnapshot {
                vehicle_id,
                trip_id,
                lat,
                lon,
                recorded_at,
                stale: is_stale(recorded_at, now),
                status: status.as_deref().and_then(parse_status),
                trip_known,
                delay_seconds: None,
            },
        )
        .collect())
}
