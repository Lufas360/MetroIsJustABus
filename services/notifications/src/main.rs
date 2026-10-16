//! Notifications: subscriptions, matching core events to subscribers and in-app delivery
//! (FR-06, FR-07, FR-32..35). Owns its own database; never reads core's.

use async_nats::jetstream::{self, consumer::pull};
use axum::{
    Router,
    routing::{delete, get},
};
use contracts::CORE_STREAM;
use platform::{BoxError, Readiness, env_or, not_implemented};
use serde::Deserialize;
use sqlx::PgPool;
use uuid::Uuid;

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

#[tokio::main]
async fn main() -> Result<(), BoxError> {
    platform::init_tracing();
    let db = platform::connect_db(&env_or(
        "DATABASE_URL",
        "postgres://metro:metro@127.0.0.1:5432/notifications",
    ))?;
    let nats = platform::messaging::connect(&env_or("NATS_URL", "nats://127.0.0.1:4222")).await?;

    tokio::spawn(platform::migrate_with_retry(db.clone(), &MIGRATOR));
    tokio::spawn(consume_core_events(
        jetstream::new(nats.clone()),
        db.clone(),
    ));

    let app = Router::new()
        .route(
            "/api/v1/subscriptions",
            get(|| async { not_implemented("FR-32") }).post(|| async { not_implemented("FR-32") }),
        )
        .route(
            "/api/v1/subscriptions/{id}",
            delete(|| async { not_implemented("FR-32") }),
        )
        .route(
            "/api/v1/notifications",
            get(|| async { not_implemented("FR-33") }),
        )
        // Server-Sent Events stream of new notifications for the signed-in user.
        .route(
            "/api/v1/notifications/stream",
            get(|| async { not_implemented("FR-33") }),
        );

    platform::serve(
        "notifications",
        8081,
        app,
        Readiness::new().db(db).nats(nats),
    )
    .await
}

/// Only the envelope header is needed to deduplicate; the data is matched per type.
#[derive(Deserialize)]
struct EnvelopeHeader {
    event_id: Uuid,
    event_type: String,
}

async fn consume_core_events(js: jetstream::Context, db: PgPool) {
    let config = pull::Config {
        durable_name: Some("notifications".into()),
        filter_subject: "core.v1.>".into(),
        max_deliver: 20,
        ..Default::default()
    };
    platform::messaging::run_consumer(js, CORE_STREAM, config, |payload| {
        let db = db.clone();
        async move {
            let header: EnvelopeHeader = serde_json::from_slice(&payload)?;
            // Inbox: a redelivered event is skipped (FR-35).
            let first_time = sqlx::query(
                "INSERT INTO processed_events (event_id) VALUES ($1) ON CONFLICT DO NOTHING",
            )
            .bind(header.event_id)
            .execute(&db)
            .await?
            .rows_affected()
                == 1;
            if first_time {
                // TODO(FR-34): match subscriptions and insert notifications in the same
                // transaction as the inbox row.
                tracing::info!(event_id = %header.event_id, event_type = %header.event_type, "core event received");
            }
            Ok(())
        }
    })
    .await;
}
