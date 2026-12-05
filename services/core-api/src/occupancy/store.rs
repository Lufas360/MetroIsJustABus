//! SQL of occupancy (`specs/012-occupancy/data-model.md`, migration `0012_occupancy.sql`).
//! Functions take a connection so callers decide the transaction (OCC-005, OCC-007, research R11).
//!
//! Lock order (data-model "Locks"): the bus's advisory lock first (shared for a count, exclusive
//! for a capacity change), then `telemetry_inbox`, `passenger_counts`, and the `trip_occupancy`
//! row(s) `FOR UPDATE` in `dated_trip_id` order. 004's `vehicle_live` and `live_trips` rows are
//! never locked here.

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
use contracts::api::{
    BusOnTrip, CapacityChange, CountRow, StaffTripHistory, StaffTripOccupancy, TripOccupancy,
    UnmatchedCount,
};
use sqlx::PgConnection;
use uuid::Uuid;

use super::rules::{CapacityRow, CountInput, Summary, level, series};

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

// Staff and passenger reads (US2, US3). Callers run them in one read-only snapshot.

/// `(vehicle_id, capacity, seated, first_recorded_at, raw_count, out_of_range, flagged_counts)`.
type BusRow = (String, i32, i32, DateTime<Utc>, i64, bool, i32);
/// `(vehicle_id, stop_id, boarded, alighted, recorded_at, sequence, unmatched_reason)`.
type UnmatchedRow = (String, String, i64, i64, DateTime<Utc>, i64, String);
/// `(state, raw_count, capacity, last_recorded_at)` of a trip's current vehicle.
type PassengerRow = (String, Option<i64>, Option<i32>, Option<DateTime<Utc>>);

/// `GET /api/v1/admin/occupancy`: every active trip with its current vehicle's state; unknown
/// when that vehicle has no count on the trip (OCC-003, OCC-010).
pub async fn active_staff_view(
    conn: &mut PgConnection,
) -> Result<Vec<StaffTripOccupancy>, sqlx::Error> {
    type Row = (
        String,
        String,
        String,
        Option<i64>,
        Option<i32>,
        Option<i32>,
        Option<bool>,
        Option<i32>,
        Option<DateTime<Utc>>,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT t.dated_trip_id, t.line_id, t.vehicle_id, o.raw_count, o.capacity, o.seated,
                o.out_of_range, o.flagged_counts, o.last_recorded_at
         FROM live_trips t
         LEFT JOIN trip_occupancy o
             ON o.dated_trip_id = t.dated_trip_id AND o.vehicle_id = t.vehicle_id
         WHERE t.state = 'active'
         ORDER BY t.dated_trip_id",
    )
    .fetch_all(conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(
                dated_trip_id,
                line_id,
                vehicle_id,
                raw_count,
                capacity,
                seated,
                out_of_range,
                flagged_counts,
                last_recorded_at,
            )| StaffTripOccupancy {
                dated_trip_id,
                line_id,
                vehicle_id,
                level: raw_count.zip(capacity).map(|(raw, cap)| level(raw, cap)),
                raw_count,
                capacity,
                seated,
                out_of_range: out_of_range.unwrap_or(false),
                flagged_counts: flagged_counts.unwrap_or(0),
                last_recorded_at,
            },
        )
        .collect())
}

/// `GET /api/v1/admin/occupancy/trips/{dated_trip_id}`: every bus that counted on the trip, from
/// zero, with each count's value and flag recomputed in recorded order, and the unmatched counts
/// (OCC-002, OCC-011). `None` when no count was ever stored for the id.
pub async fn trip_history(
    conn: &mut PgConnection,
    dated_trip_id: &str,
) -> Result<Option<StaffTripHistory>, sqlx::Error> {
    let buses: Vec<BusRow> = sqlx::query_as(
        "SELECT vehicle_id, capacity, seated, first_recorded_at, raw_count, out_of_range,
                flagged_counts
         FROM trip_occupancy WHERE dated_trip_id = $1
         ORDER BY first_recorded_at, vehicle_id",
    )
    .bind(dated_trip_id)
    .fetch_all(&mut *conn)
    .await?;
    let unmatched: Vec<UnmatchedRow> = sqlx::query_as(
        "SELECT vehicle_id, stop_id, boarded, alighted, recorded_at, sequence, unmatched_reason
         FROM passenger_counts
         WHERE dated_trip_id = $1 AND unmatched_reason IS NOT NULL
         ORDER BY recorded_at, vehicle_id, sequence",
    )
    .bind(dated_trip_id)
    .fetch_all(&mut *conn)
    .await?;
    if buses.is_empty() && unmatched.is_empty() {
        return Ok(None);
    }
    let live: Option<(String, String)> =
        sqlx::query_as("SELECT state, vehicle_id FROM live_trips WHERE dated_trip_id = $1")
            .bind(dated_trip_id)
            .fetch_optional(&mut *conn)
            .await?;
    let counts: Vec<(String, String, i64, i64, DateTime<Utc>, i64)> = sqlx::query_as(
        "SELECT vehicle_id, stop_id, boarded, alighted, recorded_at, sequence
         FROM passenger_counts
         WHERE dated_trip_id = $1 AND unmatched_reason IS NULL
         ORDER BY vehicle_id, recorded_at, sequence",
    )
    .bind(dated_trip_id)
    .fetch_all(&mut *conn)
    .await?;
    let buses = buses
        .into_iter()
        .map(
            |(
                vehicle_id,
                capacity,
                seated,
                first_recorded_at,
                raw_count,
                out_of_range,
                flagged,
            )| {
                let mine: Vec<_> = counts.iter().filter(|c| c.0 == vehicle_id).collect();
                // The sequence identifies a count of one bus, so it finds the stop again.
                let stops: HashMap<i64, &str> = mine.iter().map(|c| (c.5, c.1.as_str())).collect();
                let inputs: Vec<CountInput> = mine
                    .iter()
                    .map(|c| CountInput {
                        recorded_at: c.4,
                        sequence: c.5,
                        boarded: c.2,
                        alighted: c.3,
                    })
                    .collect();
                let rows = series(&inputs, capacity)
                    .counts
                    .into_iter()
                    .map(|value| CountRow {
                        stop_id: stops[&value.input.sequence].to_owned(),
                        boarded: value.input.boarded,
                        alighted: value.input.alighted,
                        count_after: value.count_after,
                        flagged: value.flagged,
                        recorded_at: value.input.recorded_at,
                        sequence: value.input.sequence,
                    })
                    .collect();
                BusOnTrip {
                    vehicle_id,
                    capacity,
                    seated,
                    first_recorded_at,
                    raw_count,
                    level: level(raw_count, capacity),
                    out_of_range,
                    flagged_counts: flagged,
                    counts: rows,
                }
            },
        )
        .collect();
    Ok(Some(StaffTripHistory {
        dated_trip_id: dated_trip_id.to_owned(),
        active: live.as_ref().is_some_and(|(state, _)| state == "active"),
        current_vehicle_id: live.map(|(_, vehicle)| vehicle),
        buses,
        unmatched: unmatched
            .into_iter()
            .map(
                |(vehicle_id, stop_id, boarded, alighted, recorded_at, sequence, reason)| {
                    UnmatchedCount {
                        vehicle_id,
                        stop_id,
                        boarded,
                        alighted,
                        recorded_at,
                        sequence,
                        reason,
                    }
                },
            )
            .collect(),
    }))
}

/// `GET /api/v1/trips/{id}/occupancy`: the level of the trip's current vehicle while the trip is
/// active, never a count (OCC-003, OCC-008, OCC-009; research R8).
pub async fn passenger_view(
    conn: &mut PgConnection,
    dated_trip_id: &str,
) -> Result<TripOccupancy, sqlx::Error> {
    let row: Option<PassengerRow> = sqlx::query_as(
        "SELECT t.state, o.raw_count, o.capacity, o.last_recorded_at
         FROM live_trips t
         LEFT JOIN trip_occupancy o
             ON o.dated_trip_id = t.dated_trip_id AND o.vehicle_id = t.vehicle_id
         WHERE t.dated_trip_id = $1",
    )
    .bind(dated_trip_id)
    .fetch_optional(conn)
    .await?;
    let active = row.as_ref().is_some_and(|(state, ..)| state == "active");
    let known = row
        .filter(|_| active)
        .and_then(|(_, raw, capacity, as_of)| Some((level(raw?, capacity?), as_of?)));
    Ok(TripOccupancy {
        dated_trip_id: dated_trip_id.to_owned(),
        active,
        level: known.map(|(level, _)| level),
        as_of: known.map(|(_, as_of)| as_of),
    })
}

// Bus capacity (US5, OCC-012..OCC-014, research R5).

/// `device_type` of a registered device, disabled or not; `None` when unknown.
pub async fn device_type(
    conn: &mut PgConnection,
    device_id: &str,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT device_type FROM devices WHERE id = $1")
        .bind(device_id)
        .fetch_optional(conn)
        .await
}

/// The changes of a bus, newest first, with who saved each (`GET` capacity).
pub async fn capacity_history(
    conn: &mut PgConnection,
    device_id: &str,
) -> Result<Vec<CapacityChange>, sqlx::Error> {
    let rows: Vec<(i32, i32, DateTime<Utc>, Uuid)> = sqlx::query_as(
        "SELECT capacity, seated, effective_from, changed_by FROM bus_capacity_changes
         WHERE device_id = $1 ORDER BY effective_from DESC, id DESC",
    )
    .bind(device_id)
    .fetch_all(conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(capacity, seated, effective_from, changed_by)| CapacityChange {
                capacity,
                seated,
                effective_from,
                changed_by,
            },
        )
        .collect())
}

/// Saves a change effective from `clock_timestamp()`, read in this statement, so after the
/// caller's exclusive bus lock: of two concurrent changes, the one that commits last has the
/// latest `effective_from`. Never `now()`, which is the transaction's start (research R5).
/// Returns the new `effective_from`.
pub async fn insert_capacity_change(
    conn: &mut PgConnection,
    device_id: &str,
    capacity: i32,
    seated: i32,
    changed_by: Uuid,
) -> Result<DateTime<Utc>, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO bus_capacity_changes (device_id, capacity, seated, effective_from, changed_by)
         VALUES ($1, $2, $3, clock_timestamp(), $4)
         RETURNING effective_from",
    )
    .bind(device_id)
    .bind(capacity)
    .bind(seated)
    .bind(changed_by)
    .fetch_one(conn)
    .await
}

/// Locks, in `dated_trip_id` order, the rows of a bus whose first count is at or after `from`,
/// and returns their trips (data-model "Locks").
pub async fn lock_trips_from(
    conn: &mut PgConnection,
    vehicle_id: &str,
    from: DateTime<Utc>,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT dated_trip_id FROM trip_occupancy
         WHERE vehicle_id = $1 AND first_recorded_at >= $2
         ORDER BY dated_trip_id FOR UPDATE",
    )
    .bind(vehicle_id)
    .bind(from)
    .fetch_all(conn)
    .await
}
