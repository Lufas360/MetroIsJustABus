//! Passenger, staff and trip-history routes (OCC-003, OCC-008..OCC-011, research R8, R9). Their
//! access rules are declared in [`crate::access`]. A database failure answers
//! `503 occupancy_unavailable` with `Retry-After: 3`: a level or count is never invented.

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use contracts::api::OCCUPANCY_UNAVAILABLE;
use sqlx::{PgPool, Postgres, Transaction};

use super::store;
use crate::{AppState, http, live::rules::split_dated_trip_id};

pub(super) fn unavailable(cause: &sqlx::Error) -> Response {
    tracing::warn!(error = %cause, "occupancy read failed");
    let mut response = platform::error(
        StatusCode::SERVICE_UNAVAILABLE,
        OCCUPANCY_UNAVAILABLE,
        "occupancy is temporarily unavailable",
    );
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from_static("3"));
    response
}

/// One read-only snapshot per request, with the consultation routes' time limit.
pub(super) async fn begin_read(
    pool: &PgPool,
) -> Result<Transaction<'static, Postgres>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL statement_timeout = '3s'")
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}

/// `GET /api/v1/admin/occupancy` (FR-29, OCC-010): every active trip's exact state.
pub async fn list_staff(State(state): State<AppState>) -> Response {
    let read = async {
        let mut tx = begin_read(&state.db).await?;
        store::active_staff_view(&mut tx).await
    };
    match read.await {
        Ok(trips) => Json(trips).into_response(),
        Err(cause) => unavailable(&cause),
    }
}

/// `GET /api/v1/admin/occupancy/trips/{dated_trip_id}` (FR-29, OCC-011): any trip with a count,
/// active or ended; `404` when none was ever stored.
pub async fn trip_history(
    State(state): State<AppState>,
    Path(dated_trip_id): Path<String>,
) -> Response {
    let read = async {
        let mut tx = begin_read(&state.db).await?;
        store::trip_history(&mut tx, &dated_trip_id).await
    };
    match read.await {
        Ok(Some(history)) => Json(history).into_response(),
        Ok(None) => http::not_found("no count was stored for this trip"),
        Err(cause) => unavailable(&cause),
    }
}

/// `GET /api/v1/trips/{id}/occupancy` (FR-29, OCC-008, OCC-009): `{id}` is a dated trip id. A
/// malformed id is `404`; a well-formed one of a trip that is not active answers `200` with no
/// level, so the route reveals no more than the public timetable (research R8).
pub async fn passenger(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    if split_dated_trip_id(&id).is_none() {
        return http::not_found("not a dated trip id");
    }
    let read = async {
        let mut tx = begin_read(&state.db).await?;
        store::passenger_view(&mut tx, &id).await
    };
    match read.await {
        Ok(occupancy) => Json(occupancy).into_response(),
        Err(cause) => unavailable(&cause),
    }
}
