//! Shared runtime for every backend service.
//!
//! Services start even when PostgreSQL or NATS are down (NFR-10): `/healthz` reports
//! liveness only, `/readyz` reports dependency reachability, and connections retry
//! in the background.

pub mod auth;
pub mod messaging;

use std::time::Duration;

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use contracts::api::ApiError;
use serde_json::json;
use sqlx::{PgPool, postgres::PgPoolOptions};
use tokio::net::TcpListener;
use tower_http::trace::TraceLayer;
use tracing_subscriber::EnvFilter;

pub type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// Reads an environment variable with a default.
pub fn env_or(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_owned())
}

/// Logs to stderr; `LOG_FORMAT=json` for structured logs, `RUST_LOG` for filtering.
pub fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let builder = tracing_subscriber::fmt().with_env_filter(filter);
    if env_or("LOG_FORMAT", "text") == "json" {
        builder.json().init();
    } else {
        builder.init();
    }
}

/// Creates a pool that connects lazily, so the service starts without the database.
pub fn connect_db(url: &str) -> Result<PgPool, sqlx::Error> {
    PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(Duration::from_secs(3))
        .connect_lazy(url)
}

/// Runs migrations, retrying until the database is reachable.
pub async fn migrate_with_retry(pool: PgPool, migrator: &'static sqlx::migrate::Migrator) {
    loop {
        match migrator.run(&pool).await {
            Ok(()) => {
                tracing::info!("database migrations applied");
                return;
            }
            Err(error) => {
                tracing::warn!(%error, "migrations failed; retrying");
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        }
    }
}

/// Dependencies checked by `/readyz`.
#[derive(Clone, Default)]
pub struct Readiness {
    db: Option<PgPool>,
    nats: Option<async_nats::Client>,
}

impl Readiness {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn db(mut self, pool: PgPool) -> Self {
        self.db = Some(pool);
        self
    }

    pub fn nats(mut self, client: async_nats::Client) -> Self {
        self.nats = Some(client);
        self
    }
}

/// Serves `app` plus health routes until SIGINT/SIGTERM.
/// Binds `BIND_ADDRESS`, or loopback on `default_port`.
pub async fn serve(
    service: &'static str,
    default_port: u16,
    app: Router,
    readiness: Readiness,
) -> Result<(), BoxError> {
    let address = env_or("BIND_ADDRESS", &format!("127.0.0.1:{default_port}"));
    let app = app
        .merge(health_router(service, readiness))
        .layer(TraceLayer::new_for_http());
    let listener = TcpListener::bind(&address).await?;
    tracing::info!(service, %address, "listening");
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

fn health_router(service: &'static str, readiness: Readiness) -> Router {
    Router::new()
        .route(
            "/healthz",
            get(move || async move { Json(json!({ "status": "ok", "service": service })) }),
        )
        .route("/readyz", get(ready))
        .with_state(readiness)
}

async fn ready(State(readiness): State<Readiness>) -> Response {
    let mut checks = serde_json::Map::new();
    let mut ok = true;
    if let Some(pool) = &readiness.db {
        let up = tokio::time::timeout(
            Duration::from_secs(2),
            sqlx::query("SELECT 1").execute(pool),
        )
        .await
        .is_ok_and(|result| result.is_ok());
        ok &= up;
        checks.insert("database".into(), status_word(up).into());
    }
    if let Some(client) = &readiness.nats {
        let up = client.connection_state() == async_nats::connection::State::Connected;
        ok &= up;
        checks.insert("nats".into(), status_word(up).into());
    }
    let code = if ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    let body = json!({ "status": if ok { "ready" } else { "not_ready" }, "checks": checks });
    (code, Json(body)).into_response()
}

fn status_word(up: bool) -> &'static str {
    if up { "ok" } else { "unavailable" }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut signal) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            signal.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
}

/// JSON error response used by all services.
pub fn error(status: StatusCode, error: &str, message: impl Into<String>) -> Response {
    let body = ApiError {
        error: error.to_owned(),
        message: message.into(),
        requirement: None,
    };
    (status, Json(body)).into_response()
}

/// `501` for scaffolded routes, naming the requirement that will implement them.
pub fn not_implemented(requirement: &str) -> Response {
    let body = ApiError {
        error: "not_implemented".into(),
        message: format!("Scaffolded endpoint; implement {requirement}"),
        requirement: Some(requirement.to_owned()),
    };
    (StatusCode::NOT_IMPLEMENTED, Json(body)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{Body, to_bytes};
    use axum::http::Request;
    use tower::ServiceExt;

    #[tokio::test]
    async fn health_identifies_the_service() {
        let response = health_router("core-api", Readiness::new())
            .oneshot(Request::get("/healthz").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), 1024).await.unwrap();
        assert_eq!(&body[..], br#"{"service":"core-api","status":"ok"}"#);
    }

    #[tokio::test]
    async fn not_implemented_names_the_requirement() {
        let response = not_implemented("FR-03");
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
        let body = to_bytes(response.into_body(), 1024).await.unwrap();
        let error: ApiError = serde_json::from_slice(&body).unwrap();
        assert_eq!(error.requirement.as_deref(), Some("FR-03"));
    }
}
