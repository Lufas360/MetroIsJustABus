//! Live-data routes. Their access rules are declared in [`crate::access`].

use axum::{
    Json,
    extract::State,
    response::{IntoResponse, Response},
};
use chrono::Utc;

use super::store;
use crate::{
    AppState,
    network::answers::{Answer, begin_read},
};

/// `GET /api/v1/vehicles` (FR-13, LIV-002): read from stored state, so it answers without NATS
/// and with the database unreachable answers `503 database_unavailable` like the network routes.
pub async fn list_vehicles(State(state): State<AppState>) -> Response {
    let answer: Answer<_> = async {
        let mut tx = begin_read(&state.db).await?;
        Ok(store::list_vehicles(&mut tx, Utc::now()).await?)
    }
    .await;
    match answer {
        Ok(vehicles) => Json(vehicles).into_response(),
        Err(fail) => fail.into_response(),
    }
}
