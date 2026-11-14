//! Live-data routes. Their access rules are declared in [`crate::access`].

use axum::{
    Json,
    extract::{Path, State},
    response::{IntoResponse, Response},
};
use chrono::Utc;

use super::store;
use crate::{
    AppState, http,
    network::answers::{Answer, begin_read},
};

fn reply<T: serde::Serialize>(answer: Answer<T>) -> Response {
    match answer {
        Ok(body) => Json(body).into_response(),
        Err(fail) => fail.into_response(),
    }
}

/// `GET /api/v1/vehicles` (FR-13, LIV-002): read from stored state, so it answers without NATS
/// and with the database unreachable answers `503 database_unavailable` like the network routes.
pub async fn list_vehicles(State(state): State<AppState>) -> Response {
    reply(
        async {
            let mut tx = begin_read(&state.db).await?;
            Ok(store::list_vehicles(&mut tx, Utc::now()).await?)
        }
        .await,
    )
}

/// `GET /api/v1/live/trips` (LIV-013): active trips with their current delay. Its access row
/// awaits review, so [`crate::access`] still answers 501 for this path.
pub async fn list_live_trips(State(state): State<AppState>) -> Response {
    reply(
        async {
            let mut tx = begin_read(&state.db).await?;
            Ok(store::list_live_trips(&mut tx).await?)
        }
        .await,
    )
}

/// `GET /api/v1/live/trips/{dated_trip_id}` (LIV-013): one trip, active or ended, with its
/// matched stop events; `404` if it never became active. Not routed yet, as above.
pub async fn live_trip_detail(
    State(state): State<AppState>,
    Path(dated_trip_id): Path<String>,
) -> Response {
    reply(
        async {
            let mut tx = begin_read(&state.db).await?;
            match store::live_trip_detail(&mut tx, &dated_trip_id).await? {
                Some(detail) => Ok(detail),
                None => Err(http::not_found("no such live trip").into()),
            }
        }
        .await,
    )
}
