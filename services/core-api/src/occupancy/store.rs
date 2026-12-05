//! SQL of occupancy (`specs/012-occupancy/data-model.md`, migration `0012_occupancy.sql`).
//! Functions take a connection so callers decide the transaction (OCC-005, OCC-007, research R11).
//!
//! Lock order (data-model "Locks"): the bus's advisory lock first (shared for a count, exclusive
//! for a capacity change), then `telemetry_inbox`, `passenger_counts`, and the `trip_occupancy`
//! row(s) `FOR UPDATE` in `dated_trip_id` order. 004's `vehicle_live` and `live_trips` rows are
//! never locked here.

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::PgConnection;
use uuid::Uuid;

use super::rules::{CapacityRow, CountInput, Summary};

/// Takes the bus's advisory lock in shared mode until the transaction ends: counts of one bus run
/// together, and a capacity change waits for them (research R5, R11).
pub async fn lock_bus_shared(conn: &mut PgConnection, vehicle_id: &str) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock_shared(hashtext('occupancy.bus:' || $1))")
        .bind(vehicle_id)
        .execute(conn)
        .await?;
    Ok(())
}

/// The same key in exclusive mode, for a capacity change.
pub async fn lock_bus_exclusive(
    conn: &mut PgConnection,
    vehicle_id: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('occupancy.bus:' || $1))")
        .bind(vehicle_id)
        .execute(conn)
        .await?;
    Ok(())
}

/// A count as stored in `passenger_counts`.
pub struct NewCount<'a> {
    pub event_id: Uuid,
    pub vehicle_id: &'a str,
    pub sequence: i64,
    pub dated_trip_id: &'a str,
    /// Null when the dated trip id does not parse.
    pub planned_trip_id: Option<&'a str>,
    pub service_date: Option<NaiveDate>,
    pub stop_id: &'a str,
    pub boarded: i64,
    pub alighted: i64,
    pub recorded_at: DateTime<Utc>,
    /// Null when matched (OCC-006).
    pub unmatched_reason: Option<&'static str>,
}

pub async fn insert_count(
    conn: &mut PgConnection,
    count: &NewCount<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO passenger_counts
             (event_id, vehicle_id, sequence, dated_trip_id, planned_trip_id, service_date, stop_id,
              boarded, alighted, recorded_at, unmatched_reason)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
    )
    .bind(count.event_id)
    .bind(count.vehicle_id)
    .bind(count.sequence)
    .bind(count.dated_trip_id)
    .bind(count.planned_trip_id)
    .bind(count.service_date)
    .bind(count.stop_id)
    .bind(count.boarded)
    .bind(count.alighted)
    .bind(count.recorded_at)
    .bind(count.unmatched_reason)
    .execute(conn)
    .await?;
    Ok(())
}

/// Locks the `trip_occupancy` row of the pair, creating it first if needed (research R11). A new
/// row holds placeholder values, from the count that creates it and the default capacity, which
/// the caller overwrites in the same transaction with [`write_summary`]; no other transaction can
/// see them. A concurrent creator waits on the primary key and then locks the committed row.
pub async fn lock_trip_occupancy(
    conn: &mut PgConnection,
    dated_trip_id: &str,
    vehicle_id: &str,
    recorded_at: DateTime<Utc>,
    sequence: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO trip_occupancy
             (dated_trip_id, vehicle_id, first_recorded_at, capacity, seated, raw_count,
              out_of_range, flagged_counts, count_events, last_recorded_at, last_sequence)
         VALUES ($1, $2, $3, 136, 54, 0, false, 0, 0, $3, $4)
         ON CONFLICT DO NOTHING",
    )
    .bind(dated_trip_id)
    .bind(vehicle_id)
    .bind(recorded_at)
    .bind(sequence)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "SELECT 1 FROM trip_occupancy WHERE dated_trip_id = $1 AND vehicle_id = $2 FOR UPDATE",
    )
    .bind(dated_trip_id)
    .bind(vehicle_id)
    .execute(conn)
    .await?;
    Ok(())
}

/// The matched counts of a bus on a dated trip, in recorded order (research R3).
pub async fn pair_counts(
    conn: &mut PgConnection,
    dated_trip_id: &str,
    vehicle_id: &str,
) -> Result<Vec<CountInput>, sqlx::Error> {
    let rows: Vec<(DateTime<Utc>, i64, i64, i64)> = sqlx::query_as(
        "SELECT recorded_at, sequence, boarded, alighted FROM passenger_counts
         WHERE dated_trip_id = $1 AND vehicle_id = $2 AND unmatched_reason IS NULL
         ORDER BY recorded_at, sequence",
    )
    .bind(dated_trip_id)
    .bind(vehicle_id)
    .fetch_all(conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(recorded_at, sequence, boarded, alighted)| CountInput {
            recorded_at,
            sequence,
            boarded,
            alighted,
        })
        .collect())
}

/// Every capacity change of a bus; none for an unregistered vehicle (OCC-012).
pub async fn capacity_changes(
    conn: &mut PgConnection,
    device_id: &str,
) -> Result<Vec<CapacityRow>, sqlx::Error> {
    let rows: Vec<(i64, DateTime<Utc>, i32, i32)> = sqlx::query_as(
        "SELECT id, effective_from, capacity, seated FROM bus_capacity_changes
         WHERE device_id = $1 ORDER BY effective_from DESC, id DESC",
    )
    .bind(device_id)
    .fetch_all(conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, effective_from, capacity, seated)| CapacityRow {
            id,
            effective_from,
            capacity,
            seated,
        })
        .collect())
}

/// Rewrites the locked row from a recompute (data-model `trip_occupancy`).
pub async fn write_summary(
    conn: &mut PgConnection,
    dated_trip_id: &str,
    vehicle_id: &str,
    (capacity, seated): (i32, i32),
    summary: &Summary,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE trip_occupancy SET
             first_recorded_at = $3, capacity = $4, seated = $5, raw_count = $6,
             out_of_range = $7, flagged_counts = $8, count_events = $9, last_recorded_at = $10,
             last_sequence = $11, updated_at = now()
         WHERE dated_trip_id = $1 AND vehicle_id = $2",
    )
    .bind(dated_trip_id)
    .bind(vehicle_id)
    .bind(summary.first_recorded_at)
    .bind(capacity)
    .bind(seated)
    .bind(summary.raw_count)
    .bind(summary.out_of_range)
    .bind(summary.flagged_counts)
    .bind(summary.count_events)
    .bind(summary.last_recorded_at)
    .bind(summary.last_sequence)
    .execute(conn)
    .await?;
    Ok(())
}
