//! Handlers of the live-data routes. The routes themselves, with their access rules, are
//! declared in [`crate::access`]. Network routes are in [`crate::network::handlers`].

use axum::{
    Json,
    extract::State,
    response::{IntoResponse, Response},
};

use crate::AppState;

pub async fn list_vehicles(State(state): State<AppState>) -> Response {
    Json(state.vehicles.snapshot().await).into_response()
}
