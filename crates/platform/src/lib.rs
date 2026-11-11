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
    connect_db_with_max_connections(url, 10)
}

/// Creates a lazy PostgreSQL pool with a caller-selected connection limit.
pub fn connect_db_with_max_connections(
    url: &str,
    max_connections: u32,
) -> Result<PgPool, sqlx::Error> {
    PgPoolOptions::new()
        .max_connections(max_connections)
        .acquire_timeout(Duration::from_secs(3))
        .connect_lazy(url)
}

/// Runs `migrator` while tolerating newer applied migrations already recorded in the database
/// (expand/contract rollbacks, ADR 0004). Dirty migrations and checksum mismatches on known
/// migrations still return errors.
pub async fn run_migrations(
    pool: &PgPool,
    migrator: &'static sqlx::migrate::Migrator,
) -> Result<(), sqlx::migrate::MigrateError> {
    let mut tolerant = sqlx::migrate::Migrator {
        migrations: std::borrow::Cow::Borrowed(migrator.migrations.as_ref()),
        ignore_missing: true,
        locking: migrator.locking,
        no_tx: migrator.no_tx,
    };
    tolerant.set_ignore_missing(true);
    tolerant.run(pool).await
}

/// Runs migrations, retrying until the database is reachable.
pub async fn migrate_with_retry(pool: PgPool, migrator: &'static sqlx::migrate::Migrator) {
    loop {
        match run_migrations(&pool, migrator).await {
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

/// A service-specific readiness check: `Err(reason)` means not ready.
pub type ExtraCheck = std::sync::Arc<dyn Fn() -> Result<(), String> + Send + Sync>;

/// Dependencies checked by `/readyz`.
#[derive(Clone, Default)]
pub struct Readiness {
    db: Option<PgPool>,
    nats: Option<async_nats::Client>,
    extra: Vec<(&'static str, ExtraCheck)>,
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

    /// Adds a named check. Defer only when an owned database is unreachable;
    /// services without a database still run their initialization checks.
    pub fn extra(mut self, name: &'static str, check: ExtraCheck) -> Self {
        self.extra.push((name, check));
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
    let mut reasons = serde_json::Map::new();
    let mut ok = true;
    let mut database_up = None;
    if let Some(pool) = &readiness.db {
        let up = tokio::time::timeout(
            Duration::from_secs(2),
            sqlx::query("SELECT 1").execute(pool),
        )
        .await
        .is_ok_and(|result| result.is_ok());
        ok &= up;
        database_up = Some(up);
        checks.insert("database".into(), status_word(up).into());
    }
    if let Some(client) = &readiness.nats {
        let up = client.connection_state() == async_nats::connection::State::Connected;
        ok &= up;
        checks.insert("nats".into(), status_word(up).into());
    }
    for extra in &readiness.extra {
        ok &= apply_extra(Some(extra), database_up, &mut checks, &mut reasons);
    }
    let code = if ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    let mut body = json!({ "status": if ok { "ready" } else { "not_ready" }, "checks": checks });
    if !reasons.is_empty() {
        body["reasons"] = reasons.into();
    }
    (code, Json(body)).into_response()
}

/// Defer extra checks only when an owned database is known to be down.
fn apply_extra(
    extra: Option<&(&'static str, ExtraCheck)>,
    database_up: Option<bool>,
    checks: &mut serde_json::Map<String, serde_json::Value>,
    reasons: &mut serde_json::Map<String, serde_json::Value>,
) -> bool {
    let Some((name, check)) = extra else {
        return true;
    };
    if database_up == Some(false) {
        return true;
    }
    match check() {
        Ok(()) => {
            checks.insert((*name).into(), status_word(true).into());
            true
        }
        Err(reason) => {
            checks.insert((*name).into(), status_word(false).into());
            reasons.insert((*name).into(), reason.into());
            false
        }
    }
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

    fn run_extra(
        check: Result<(), String>,
        database_up: Option<bool>,
    ) -> (bool, serde_json::Value, serde_json::Value) {
        let extra: (&'static str, ExtraCheck) =
            ("bootstrap", std::sync::Arc::new(move || check.clone()));
        let (mut checks, mut reasons) = (serde_json::Map::new(), serde_json::Map::new());
        let ok = apply_extra(Some(&extra), database_up, &mut checks, &mut reasons);
        (ok, checks.into(), reasons.into())
    }

    #[test]
    fn the_extra_check_is_reported_only_once_the_database_is_reachable() {
        {
            let database_up = Some(false);
            let (ok, checks, reasons) = run_extra(Err("not ready".into()), database_up);
            assert!(
                ok,
                "an unreachable database is already reported by its own check"
            );
            assert_eq!(checks, json!({}));
            assert_eq!(reasons, json!({}));
        }
    }

    #[test]
    fn services_without_a_database_still_check_their_own_initialization() {
        let (ok, checks, reasons) = run_extra(Err("retention pending".into()), None);
        assert!(!ok);
        assert_eq!(checks, json!({"bootstrap":"unavailable"}));
        assert_eq!(reasons, json!({"bootstrap":"retention pending"}));
    }

    #[test]
    fn a_failing_extra_check_makes_the_service_not_ready_with_a_reason() {
        let (ok, checks, reasons) = run_extra(Err("no administrator exists".into()), Some(true));
        assert!(!ok);
        assert_eq!(checks, json!({"bootstrap": "unavailable"}));
        assert_eq!(reasons, json!({"bootstrap": "no administrator exists"}));
    }

    #[test]
    fn a_passing_extra_check_is_reported_ok() {
        let (ok, checks, reasons) = run_extra(Ok(()), Some(true));
        assert!(ok);
        assert_eq!(checks, json!({"bootstrap": "ok"}));
        assert_eq!(reasons, json!({}));
    }

    #[test]
    fn each_extra_check_is_kept() {
        let check: ExtraCheck = std::sync::Arc::new(|| Ok(()));
        let readiness = Readiness::new()
            .extra("bootstrap", check.clone())
            .extra("network", check);
        let names: Vec<_> = readiness.extra.iter().map(|(name, _)| *name).collect();
        assert_eq!(names, ["bootstrap", "network"]);
    }

    #[test]
    fn without_an_extra_check_nothing_changes() {
        let (mut checks, mut reasons) = (serde_json::Map::new(), serde_json::Map::new());
        assert!(apply_extra(None, Some(true), &mut checks, &mut reasons));
        assert!(checks.is_empty() && reasons.is_empty());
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
