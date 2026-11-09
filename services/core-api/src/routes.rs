//! Handlers of the network and live-data routes. The routes themselves, with their access
//! rules, are declared in [`crate::access`]. Scaffolded routes return `501` naming the
//! requirement to implement.

use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use contracts::api::LineSummary;

use crate::AppState;

pub async fn list_lines(State(state): State<AppState>) -> Response {
    let lines = sqlx::query_as::<_, (String, String, String, String)>(
        "SELECT id, code, name, color FROM lines ORDER BY code",
    )
    .fetch_all(&state.db)
    .await;
    match lines {
        Ok(rows) => Json(
            rows.into_iter()
                .map(|(id, code, name, color)| LineSummary {
                    id,
                    code,
                    name,
                    color,
                })
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(error) => {
            tracing::warn!(%error, "cannot read lines");
            platform::error(
                StatusCode::SERVICE_UNAVAILABLE,
                "database_unavailable",
                "Network data is temporarily unavailable",
            )
        }
    }
}

pub async fn list_vehicles(State(state): State<AppState>) -> Response {
    Json(state.vehicles.snapshot().await).into_response()
}
