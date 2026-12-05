//! Count handler: bytes in, one transaction, an outcome out (OCC-001..OCC-006, research R2, R4;
//! `specs/012-occupancy/contracts/occupancy-consumer.md`). Like 004's handlers it returns an
//! error only for transient failures, so the message is redelivered; undecodable, mismatched or
//! conflicting messages are recorded as anomalies and acknowledged.
//!
//! A count never reads or writes 004's position watermark and never changes `live_trips`: no
//! lower-sequence rule drops it, and it takes no part in trip activity (OCC-004, LIV-019).

use contracts::telemetry::{PassengerCount, TelemetryMessage};
use sqlx::{PgConnection, PgPool};

use super::{
    rules,
    store::{self, NewCount},
};
use crate::{
    live::{
        consumer::{
            Decoded, HandlerError, Outcome, RawEnvelope, check, inbox_row, record, record_anomaly,
        },
        matching::{Unmatched, lookup_trip},
        rules::split_dated_trip_id,
        store::{Anomaly, notify, stop_on_trip},
    },
    network::ActiveTimetable,
};

/// `telemetry.v1.passenger_count.*` in one transaction, acknowledged after commit (OCC-005).
pub async fn handle_count(
    db: &PgPool,
    active: ActiveTimetable,
    payload: &[u8],
) -> Result<Outcome, HandlerError> {
    let mut tx = db.begin().await?;
    let outcome = apply_count_in(&mut tx, active, payload).await?;
    tx.commit().await?;
    Ok(outcome)
}

/// Applies one count in the caller's transaction: its identity in `telemetry_inbox`, the count in
/// `passenger_counts`, and, when matched, the recompute of its trip and bus.
pub async fn apply_count_in(
    conn: &mut PgConnection,
    active: ActiveTimetable,
    payload: &[u8],
) -> Result<Outcome, HandlerError> {
    let envelope = match serde_json::from_slice::<RawEnvelope>(payload) {
        Ok(envelope) if envelope.event_type == "telemetry.passenger_count" => envelope,
        _ => return record_anomaly(conn, Anomaly::Undecodable, None, payload).await,
    };
    let checked = match check::<PassengerCount>(
        envelope.event_id,
        envelope.data,
        TelemetryMessage::PassengerCount,
    ) {
        Decoded::Ok(checked) => checked,
        Decoded::Anomaly(reason, sender) => {
            return record_anomaly(conn, reason, sender, payload).await;
        }
    };
    let count = &checked.data;
    // First in the lock order: a capacity change of this bus waits for this transaction.
    store::lock_bus_shared(conn, &count.vehicle_id).await?;
    let identity = inbox_row(
        &checked,
        &count.vehicle_id,
        envelope.event_id,
        "passenger_count",
        count.recorded_at,
    );
    if let Some(outcome) = record(conn, &identity, payload).await? {
        return Ok(outcome);
    }
    let matched = match_count(conn, active, &count.trip_id, &count.stop_id).await?;
    let parsed = split_dated_trip_id(&count.trip_id);
    store::insert_count(
        conn,
        &NewCount {
            event_id: envelope.event_id,
            vehicle_id: &count.vehicle_id,
            sequence: checked.sequence,
            dated_trip_id: &count.trip_id,
            planned_trip_id: parsed.map(|(planned, _)| planned),
            service_date: parsed.map(|(_, date)| date),
            stop_id: &count.stop_id,
            boarded: i64::from(count.boarded),
            alighted: i64::from(count.alighted),
            recorded_at: count.recorded_at,
            unmatched_reason: matched.err().map(Unmatched::as_str),
        },
    )
    .await?;
    if matched.is_ok() {
        store::lock_trip_occupancy(
            conn,
            &count.trip_id,
            &count.vehicle_id,
            count.recorded_at,
            checked.sequence,
        )
        .await?;
        recompute(conn, &count.trip_id, &count.vehicle_id).await?;
    }
    Ok(Outcome::Applied)
}

/// Research R4: 004's trip lookup, then the stop must be on the planned trip. Decided once, when
/// the count is processed, and never re-evaluated (OCC-006).
async fn match_count(
    conn: &mut PgConnection,
    active: ActiveTimetable,
    dated_trip_id: &str,
    stop_id: &str,
) -> Result<Result<(), Unmatched>, sqlx::Error> {
    let trip = match lookup_trip(conn, dated_trip_id, active).await? {
        Ok(trip) => trip,
        Err(reason) => return Ok(Err(reason)),
    };
    Ok(
        if stop_on_trip(conn, &trip.planned_trip_id, stop_id).await? {
            Ok(())
        } else {
            Err(Unmatched::UnknownStop)
        },
    )
}

/// Rewrites the `trip_occupancy` row of a trip and bus from all its matched counts, with the
/// capacity in effect at the earliest of them (OCC-002, OCC-004, OCC-012; research R3, R5), and
/// tells the live hubs (research R7). The caller holds the bus's advisory lock and the row lock.
pub(crate) async fn recompute(
    conn: &mut PgConnection,
    dated_trip_id: &str,
    vehicle_id: &str,
) -> Result<(), sqlx::Error> {
    let counts = store::pair_counts(conn, dated_trip_id, vehicle_id).await?;
    let Some(first) = counts.first() else {
        // Unreachable: the row is created only by a matched count, and counts are never removed.
        return Ok(());
    };
    let changes = store::capacity_changes(conn, vehicle_id).await?;
    let capacity = rules::capacity_at(&changes, first.recorded_at);
    let series = rules::series(&counts, capacity.0);
    if let Some(summary) = series.summary {
        store::write_summary(conn, dated_trip_id, vehicle_id, capacity, &summary).await?;
        notify(conn, "trip", dated_trip_id).await?;
    }
    Ok(())
}
