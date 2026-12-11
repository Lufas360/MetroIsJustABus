pub mod api;
pub mod cursor;
pub mod events;

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use axum::response::Response;
use chrono::{DateTime, Utc};
use platform::auth::SessionVerifier;
use serde::Serialize;
use sqlx::{FromRow, PgPool};
use tokio::sync::broadcast;
use uuid::Uuid;

pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub session_verifier: SessionVerifier,
    pub cursor_secret: Arc<[u8]>,
    pub live: broadcast::Sender<LiveNotification>,
    pub migrations_ready: Arc<AtomicBool>,
}

impl AppState {
    pub fn new(db: PgPool, session_secret: String) -> Result<Self, platform::auth::AuthError> {
        let session_verifier = SessionVerifier::new(session_secret.as_bytes())?;
        let (live, _) = broadcast::channel(256);
        let cursor_secret = cursor::derive_key(session_secret.as_bytes());
        Ok(Self {
            db,
            session_verifier,
            cursor_secret: Arc::from(cursor_secret),
            live,
            migrations_ready: Arc::new(AtomicBool::new(false)),
        })
    }
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct InboxItem {
    pub id: Uuid,
    pub title: String,
    pub body: String,
    pub created_at: DateTime<Utc>,
    pub read_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing)]
    pub delivery_sequence: i64,
}

#[derive(Clone, Debug)]
pub struct LiveNotification {
    pub account_id: Uuid,
    pub cursor: String,
    pub item: InboxItem,
}

pub fn unix_now() -> u64 {
    Utc::now().timestamp().max(0) as u64
}

pub fn migration_error() -> Response {
    platform::error(
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
        "database_unavailable",
        "service migrations are not ready",
    )
}

pub async fn migrate_until_ready(pool: PgPool, ready: Arc<AtomicBool>) {
    loop {
        match MIGRATOR.run(&pool).await {
            Ok(()) => {
                tracing::info!("notifications database migrations applied");
                ready.store(true, Ordering::Release);
                return;
            }
            Err(error) => tracing::warn!(%error, "notifications migrations failed; retrying"),
        }
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    }
}

pub async fn wait_for_migrations(ready: &AtomicBool) {
    while !ready.load(Ordering::Acquire) {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
}
