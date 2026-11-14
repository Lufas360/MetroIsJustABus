//! Trip lifecycle, stop matching and the delay log (LIV-003 to LIV-005, LIV-014, LIV-019;
//! research R4 to R6; data-model "State transitions" and `vehicle_live`).
//!
//! Lock order everywhere: the `vehicle_live` row first (held by the caller), then `live_trips`
//! rows in `dated_trip_id` order. Every `trip_delay_log` entry is written while its trip's row
//! is locked, so per trip the log's `seq` follows commit order.

use std::time::Duration;

use chrono::{DateTime, Utc};
use contracts::{api::TripEndReason, telemetry::StopEventKind};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::{
    matching::{self, TripRef},
    rules,
    store::{self, CurrentTrip, Matched, StopRow},
};
use crate::network::{ActiveTimetable, time};

/// The parts of a position or stop event the lifecycle needs.
pub struct Telemetry<'a> {
    pub vehicle_id: &'a str,
    pub sequence: i64,
    pub event_id: Uuid,
    pub recorded_at: DateTime<Utc>,
    pub trip_id: Option<&'a str>,
    /// `Some` for a stop event: the stop and whether it is an arrival or a departure.
    pub stop: Option<(&'a str, StopEventKind)>,
}

/// Applies one position (already applied to `vehicle_live`) or one new stop event. The caller
/// holds the `vehicle_live` row lock and passes the current trip read under it.
pub async fn on_telemetry(
    conn: &mut PgConnection,
    active: ActiveTimetable,
    message: &Telemetry<'_>,
    current: &CurrentTrip,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    let lookup = match message.trip_id {
        Some(trip_id) => Some(matching::lookup_trip(conn, trip_id, active).await?),
        None => None,
    };
    let trip_known = !matches!(lookup, Some(Err(_)));

    // The vehicle's current trip: only a higher sequence changes it (data-model `vehicle_live`).
    let mut previous = None;
    if current
        .sequence
        .is_none_or(|stored| message.sequence > stored)
    {
        if current.trip_id.as_deref() != message.trip_id {
            previous = current.trip_id.clone();
        }
        store::set_current_trip(
            conn,
            message.vehicle_id,
            message.trip_id,
            message.sequence,
            trip_known,
        )
        .await?;
    }

    let matched = match &lookup {
        Some(Ok(trip)) => Some(trip),
        _ => None,
    };
    let mut trips: Vec<&str> = previous.iter().map(String::as_str).collect();
    trips.extend(matched.map(|trip| trip.dated_trip_id.as_str()));
    trips.sort_unstable();
    for &dated_trip_id in &trips {
        if previous.as_deref() == Some(dated_trip_id) {
            end_if_current_vehicle(conn, dated_trip_id, message, now).await?;
        } else if let Some(trip) = matched {
            on_matched_trip(conn, trip, message, now).await?;
        }
    }
    // The hub re-reads what may have changed, on commit only (research R7). A `trip`
    // notification also covers the vehicles on that trip.
    store::notify(conn, "vehicle", message.vehicle_id).await?;
    for dated_trip_id in trips {
        store::notify(conn, "trip", dated_trip_id).await?;
    }

    if let (Some((stop_id, kind)), Some(Err(reason))) = (message.stop, &lookup) {
        let split = message.trip_id.and_then(rules::split_dated_trip_id);
        store::insert_stop_event(
            conn,
            &StopRow {
                event_id: message.event_id,
                vehicle_id: message.vehicle_id,
                sequence: message.sequence,
                dated_trip_id: message.trip_id.unwrap_or_default(),
                planned_trip_id: split.map(|(planned, _)| planned),
                service_date: split.map(|(_, date)| date),
                stop_id,
                kind,
                recorded_at: message.recorded_at,
                outcome: Err(reason.as_str()),
            },
        )
        .await?;
    }
    Ok(())
}

/// Rule (b): the vehicle named another trip or none; the previous trip ends only if this
/// vehicle is its current vehicle (a replacement bus may be running it).
async fn end_if_current_vehicle(
    conn: &mut PgConnection,
    dated_trip_id: &str,
    message: &Telemetry<'_>,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    let Some(trip) = store::lock_trip(conn, dated_trip_id).await? else {
        return Ok(());
    };
    if trip.active && trip.vehicle_id == message.vehicle_id {
        let reason = TripEndReason::VehicleMovedOn;
        store::end_trip(conn, dated_trip_id, reason, now).await?;
        store::insert_log(
            conn,
            dated_trip_id,
            "trip_ended",
            trip.delay_seconds,
            Some(reason),
            Some(message.event_id),
        )
        .await?;
    }
    Ok(())
}

/// Telemetry naming a trip of the active timetable: activation or revival, the current
/// vehicle, and for a stop event its match, the current delay and the end at the last stop.
async fn on_matched_trip(
    conn: &mut PgConnection,
    trip: &TripRef,
    message: &Telemetry<'_>,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    let id = trip.dated_trip_id.as_str();
    let created =
        store::insert_trip(conn, trip, message.vehicle_id, message.recorded_at, now).await?;
    let locked = store::lock_trip(conn, id)
        .await?
        .expect("the trip row was just inserted or already existed");
    let mut active = locked.active;
    let mut delay = locked.delay_seconds;
    if created {
        store::insert_log(
            conn,
            id,
            "trip_activated",
            None,
            None,
            Some(message.event_id),
        )
        .await?;
    } else if active {
        store::touch_trip(conn, id, message.vehicle_id, message.recorded_at).await?;
    } else if let Some(reason) = locked.ended_reason
        && rules::may_revive(
            reason,
            &locked.vehicle_id,
            message.vehicle_id,
            message.recorded_at,
            now,
        )
    {
        store::revive_trip(conn, id, message.vehicle_id, message.recorded_at).await?;
        store::insert_log(
            conn,
            id,
            "trip_activated",
            delay,
            None,
            Some(message.event_id),
        )
        .await?;
        active = true;
    }

    let Some((stop_id, kind)) = message.stop else {
        return Ok(());
    };
    let found = store::free_stop_position(conn, trip, stop_id, kind).await?;
    let matched = found.map(|(stop_position, elapsed_seconds)| {
        let scheduled_at = time::expected(trip.service_date, elapsed_seconds).1;
        let delay = rules::delay_seconds(message.recorded_at, scheduled_at);
        Matched {
            stop_position,
            scheduled_at,
            delay_seconds: i32::try_from(delay).unwrap_or(if delay < 0 {
                i32::MIN
            } else {
                i32::MAX
            }),
        }
    });
    store::insert_stop_event(
        conn,
        &StopRow {
            event_id: message.event_id,
            vehicle_id: message.vehicle_id,
            sequence: message.sequence,
            dated_trip_id: id,
            planned_trip_id: Some(&trip.planned_trip_id),
            service_date: Some(trip.service_date),
            stop_id,
            kind,
            recorded_at: message.recorded_at,
            outcome: matched.as_ref().map_err(|reason| *reason),
        },
    )
    .await?;
    // Events of an ended trip that was not revived are history only.
    let (Ok(matched), true) = (matched, active) else {
        return Ok(());
    };
    let key = (message.recorded_at, message.sequence);
    if rules::replaces_current(key, locked.delay_key) {
        store::set_trip_delay(
            conn,
            id,
            matched.delay_seconds,
            message.event_id,
            key.0,
            key.1,
        )
        .await?;
        if delay != Some(matched.delay_seconds) {
            delay = Some(matched.delay_seconds);
            store::insert_log(
                conn,
                id,
                "delay_changed",
                delay,
                None,
                Some(message.event_id),
            )
            .await?;
        }
    }
    if store::last_stop_position(conn, &trip.planned_trip_id).await? == Some(matched.stop_position)
    {
        let reason = TripEndReason::LastStop;
        store::end_trip(conn, id, reason, now).await?;
        store::insert_log(
            conn,
            id,
            "trip_ended",
            delay,
            Some(reason),
            Some(message.event_id),
        )
        .await?;
    }
    Ok(())
}

/// Rule (c): ends every active trip whose latest telemetry is more than 30 minutes before
/// `now`, one transaction per trip. Returns how many ended. Several instances may run it.
pub async fn sweep(db: &PgPool, now: DateTime<Utc>) -> Result<usize, sqlx::Error> {
    let cutoff = now - rules::SILENCE;
    let candidates: Vec<String> = sqlx::query_scalar(
        "SELECT dated_trip_id FROM live_trips WHERE state = 'active' AND last_telemetry_at < $1",
    )
    .bind(cutoff)
    .fetch_all(db)
    .await?;
    let mut ended = 0;
    for dated_trip_id in candidates {
        let mut tx = db.begin().await?;
        let delay: Option<Option<i32>> = sqlx::query_scalar(
            "UPDATE live_trips SET state = 'ended', ended_reason = 'silence', ended_at = $2,
                 updated_at = now()
             WHERE dated_trip_id = $1 AND state = 'active' AND last_telemetry_at < $3
             RETURNING delay_seconds",
        )
        .bind(&dated_trip_id)
        .bind(now)
        .bind(cutoff)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(delay) = delay {
            store::insert_log(
                &mut tx,
                &dated_trip_id,
                "trip_ended",
                delay,
                Some(TripEndReason::Silence),
                None,
            )
            .await?;
            store::notify(&mut tx, "trip", &dated_trip_id).await?;
            ended += 1;
        }
        tx.commit().await?;
    }
    Ok(ended)
}

/// Runs [`sweep`] every 30 seconds forever; errors are logged and retried on the next tick.
pub async fn run_sweeper(db: PgPool) {
    let mut tick = tokio::time::interval(Duration::from_secs(30));
    loop {
        tick.tick().await;
        match sweep(&db, Utc::now()).await {
            Ok(0) => {}
            Ok(count) => tracing::info!(count, "trips ended after 30 minutes without telemetry"),
            Err(error) => tracing::warn!(%error, "silence sweep failed; retrying on the next tick"),
        }
    }
}
