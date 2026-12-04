//! Transactional outbox (NFR-09). Write events with [`enqueue`] in the same transaction
//! as the domain change; [`relay`] publishes them to JetStream and marks them published.
//! A crash between publish and mark causes a re-publish, which JetStream deduplicates by id.

use std::time::Duration;

use async_nats::jetstream;
use contracts::{CORE_STREAM, Envelope, Event};
use platform::{BoxError, messaging};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

/// Records an event to publish once `tx` commits.
pub async fn enqueue<T: Event>(
    tx: &mut Transaction<'_, Postgres>,
    envelope: &Envelope<T>,
) -> Result<(), BoxError> {
    sqlx::query("INSERT INTO outbox (id, subject, payload) VALUES ($1, $2, $3)")
        .bind(envelope.event_id)
        .bind(envelope.data.subject())
        .bind(serde_json::to_value(envelope)?)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Like [`enqueue`], but stamps the row with the time of this statement instead of the start of
/// the transaction. The relay publishes in `created_at` order, so a caller that holds a row lock
/// while it calls this gets its events published in lock order, even when a transaction that
/// started earlier takes the lock later (005 research R7, DIS-018).
pub async fn enqueue_now<T: Event>(
    tx: &mut Transaction<'_, Postgres>,
    envelope: &Envelope<T>,
) -> Result<(), BoxError> {
    sqlx::query(
        "INSERT INTO outbox (id, subject, payload, created_at) VALUES ($1, $2, $3, clock_timestamp())",
    )
    .bind(envelope.event_id)
    .bind(envelope.data.subject())
    .bind(serde_json::to_value(envelope)?)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub async fn relay(db: PgPool, js: jetstream::Context) {
    messaging::ensure_stream_with_retry(
        &js,
        CORE_STREAM,
        &["core.v1.>"],
        Duration::from_secs(30 * 24 * 3600),
    )
    .await;
    loop {
        match publish_batch(&db, &js).await {
            Ok(0) => tokio::time::sleep(Duration::from_millis(500)).await,
            Ok(count) => tracing::debug!(count, "outbox events published"),
            Err(error) => {
                tracing::warn!(%error, "outbox relay failed; retrying");
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        }
    }
}

async fn publish_batch(db: &PgPool, js: &jetstream::Context) -> Result<usize, BoxError> {
    let mut tx = db.begin().await?;
    let rows = sqlx::query_as::<_, (Uuid, String, serde_json::Value)>(
        "SELECT id, subject, payload FROM outbox WHERE published_at IS NULL
         ORDER BY created_at LIMIT 100 FOR UPDATE SKIP LOCKED",
    )
    .fetch_all(&mut *tx)
    .await?;
    for (id, subject, payload) in &rows {
        messaging::publish_raw(
            js,
            subject.clone(),
            &id.to_string(),
            serde_json::to_vec(payload)?.into(),
        )
        .await?;
        sqlx::query("UPDATE outbox SET published_at = now() WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(rows.len())
}
