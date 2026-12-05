//! Bus capacity routes: read, change with history, recompute and audit (OCC-012..OCC-014,
//! research R5, R10, R11; `specs/012-occupancy/contracts/http-api.md` "Bus capacity"). Only
//! administrators reach them (ASM-03, [`crate::access`]). A disabled bus is a registered bus and
//! is read and changed like any other (owner decision 2026-12-05).
//!
//! A database failure, including an audit entry that cannot be stored, answers `503
//! database_unavailable` and changes nothing (AUD-004, fail closed), as 002's device routes do.

use axum::{
    Json,
    extract::{Path, State},
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use contracts::{
    api::{BusCapacity, CapacityInput},
    auth::SecurityEvent,
};
use platform::auth::{Caller, PrincipalExt};
use sqlx::PgConnection;

use super::{consumer::recompute, handlers::begin_read, rules::DEFAULT_CAPACITY, store};
use crate::{
    AppState,
    http::{
        ApiJson, client_address, database_unavailable, invalid_request, not_found, unauthenticated,
    },
    security_events::emit_event,
};

/// The body of both routes, read in the caller's transaction. `None` when the device is not a
/// registered bus.
async fn read(
    conn: &mut PgConnection,
    device_id: &str,
) -> Result<Option<BusCapacity>, sqlx::Error> {
    if store::device_type(conn, device_id).await?.as_deref() != Some("bus") {
        return Ok(None);
    }
    let changes = store::capacity_history(conn, device_id).await?;
    // Every change is effective from when it was saved, so the newest is the one in effect.
    let (capacity, seated) = changes
        .first()
        .map_or(DEFAULT_CAPACITY, |change| (change.capacity, change.seated));
    Ok(Some(BusCapacity {
        device_id: device_id.to_owned(),
        capacity,
        seated,
        default: changes.is_empty(),
        changes,
    }))
}

/// `GET /api/v1/admin/devices/{id}/capacity` (FR-47, OCC-012).
pub async fn get_capacity(
    State(state): State<AppState>,
    Path(device_id): Path<String>,
) -> Response {
    let result = async {
        let mut tx = begin_read(&state.db).await?;
        read(&mut tx, &device_id).await
    }
    .await;
    match result {
        Ok(Some(body)) => Json(body).into_response(),
        Ok(None) => not_found("no such bus"),
        Err(cause) => database_unavailable(&cause),
    }
}

enum Refused {
    NotABus,
}

/// `PUT /api/v1/admin/devices/{id}/capacity` (FR-47, OCC-013, OCC-014). The steps and lock order
/// are those of data-model "Locks": the bus's exclusive lock, the change, the affected
/// `trip_occupancy` rows in `dated_trip_id` order, the audit entry, all in one transaction.
pub async fn put_capacity(
    State(state): State<AppState>,
    headers: HeaderMap,
    caller: Caller,
    Path(device_id): Path<String>,
    ApiJson(input): ApiJson<CapacityInput>,
) -> Response {
    let Some(admin) = caller.0.account_id() else {
        return unauthenticated();
    };
    if input.capacity < 1 || input.seated < 0 || input.seated > input.capacity {
        return invalid_request("capacity must be at least 1 and seated between 0 and capacity");
    }
    let result = async {
        let mut tx = state.db.begin().await?;
        if store::device_type(&mut tx, &device_id).await?.as_deref() != Some("bus") {
            return Ok(Err(Refused::NotABus));
        }
        // Counts of this bus finish first; new ones wait until this change commits (R5, R11).
        store::lock_bus_exclusive(&mut tx, &device_id).await?;
        let before = store::capacity_history(&mut tx, &device_id)
            .await?
            .first()
            .map_or(DEFAULT_CAPACITY, |change| (change.capacity, change.seated));
        let after = (input.capacity, input.seated);
        if before != after {
            let from = store::insert_capacity_change(
                &mut tx,
                &device_id,
                input.capacity,
                input.seated,
                admin,
            )
            .await?;
            // A bus clock ahead of the server can have stored a count "after" this change under
            // the old capacity; those trips are recomputed now (R5).
            for trip in store::lock_trips_from(&mut tx, &device_id, from).await? {
                recompute(&mut tx, &trip, &device_id).await?;
            }
            let event = SecurityEvent::bus_capacity_changed(admin, &device_id, before, after)
                .with_address(&client_address(&headers));
            emit_event(state.events.as_ref(), &mut tx, event).await?;
        }
        let body = read(&mut tx, &device_id).await?;
        tx.commit().await?;
        Ok::<_, sqlx::Error>(body.ok_or(Refused::NotABus))
    }
    .await;
    match result {
        Ok(Ok(body)) => Json(body).into_response(),
        Ok(Err(Refused::NotABus)) => not_found("no such bus"),
        Err(cause) => database_unavailable(&cause),
    }
}
