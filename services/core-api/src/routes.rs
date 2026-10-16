//! HTTP API. Scaffolded routes return `501` naming the requirement to implement.

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use contracts::api::LineSummary;
use platform::not_implemented;

use crate::AppState;

macro_rules! todo_route {
    ($requirement:literal) => {
        || async { not_implemented($requirement) }
    };
}

pub fn router(state: AppState) -> Router {
    let passenger = Router::new()
        // Network and schedules (FR-01, FR-02)
        .route("/lines", get(list_lines))
        .route("/lines/{id}", get(todo_route!("FR-01")))
        .route("/stops", get(todo_route!("FR-01")))
        .route("/trips", get(todo_route!("FR-01")))
        .route("/disruptions", get(todo_route!("FR-02")))
        // Live data (FR-13, FR-15, FR-29)
        .route("/vehicles", get(list_vehicles))
        .route("/trips/{id}/occupancy", get(todo_route!("FR-29")))
        // Accounts (FR-42)
        .route("/auth/register", post(todo_route!("FR-42")))
        .route("/auth/login", post(todo_route!("FR-42")))
        // Tickets (FR-03, FR-18..22)
        .route("/ticket-types", get(todo_route!("FR-18")))
        .route("/orders", post(todo_route!("FR-19")))
        .route("/tickets", get(todo_route!("FR-03")))
        .route("/tickets/{id}/qr", get(todo_route!("FR-23")))
        .route(
            "/tickets/{id}/renewal",
            axum::routing::delete(todo_route!("FR-22")),
        )
        // Validators (FR-04, FR-24..28)
        .route("/validations", post(todo_route!("FR-04")));

    let admin = Router::new()
        .route("/lines", post(todo_route!("FR-36")))
        .route("/schedules", post(todo_route!("FR-36")))
        .route(
            "/disruptions",
            get(todo_route!("FR-37")).post(todo_route!("FR-37")),
        )
        .route("/ticket-types", post(todo_route!("FR-38")))
        .route("/validations", get(todo_route!("FR-39")))
        .route("/occupancy", get(todo_route!("FR-29")))
        .route(
            "/devices",
            get(todo_route!("FR-40")).post(todo_route!("FR-40")),
        )
        .route("/audit", get(todo_route!("FR-41")));

    Router::new()
        .nest("/api/v1", passenger)
        .nest("/api/v1/admin", admin)
        .with_state(state)
}

async fn list_lines(State(state): State<AppState>) -> Response {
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

async fn list_vehicles(State(state): State<AppState>) -> Response {
    Json(state.vehicles.snapshot().await).into_response()
}
