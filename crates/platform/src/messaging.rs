//! NATS JetStream helpers (NFR-09): connect, ensure streams, publish with dedup ids,
//! and run durable consumers that survive broker outages.

use std::{future::Future, time::Duration};

use async_nats::{
    HeaderMap,
    jetstream::{self, AckKind, consumer::pull, stream},
};
use bytes::Bytes;
use contracts::{Envelope, Event};
use futures::StreamExt;

use crate::BoxError;

/// Connects without waiting for the server; the client reconnects in the background.
pub async fn connect(url: &str) -> Result<async_nats::Client, BoxError> {
    Ok(async_nats::ConnectOptions::new()
        .retry_on_initial_connect()
        .connect(url)
        .await?)
}

/// Creates the stream if missing. `max_age` bounds retention.
pub async fn ensure_stream(
    js: &jetstream::Context,
    name: &str,
    subjects: &[&str],
    max_age: Duration,
) -> Result<(), BoxError> {
    js.get_or_create_stream(stream::Config {
        name: name.to_owned(),
        subjects: subjects.iter().map(|s| (*s).to_owned()).collect(),
        max_age,
        duplicate_window: Duration::from_secs(120),
        ..Default::default()
    })
    .await?;
    Ok(())
}

/// Retries `ensure_stream` until the broker is reachable.
pub async fn ensure_stream_with_retry(
    js: &jetstream::Context,
    name: &str,
    subjects: &[&str],
    max_age: Duration,
) {
    while let Err(error) = ensure_stream(js, name, subjects, max_age).await {
        tracing::warn!(stream = name, %error, "cannot ensure stream; retrying");
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}

/// Publishes raw bytes and waits for the JetStream ack. `msg_id` enables dedup.
pub async fn publish_raw(
    js: &jetstream::Context,
    subject: String,
    msg_id: &str,
    payload: Bytes,
) -> Result<(), BoxError> {
    let mut headers = HeaderMap::new();
    headers.insert("Nats-Msg-Id", msg_id);
    js.publish_with_headers(subject, headers, payload)
        .await?
        .await?;
    Ok(())
}

/// Publishes an event envelope, using its `event_id` as the dedup id.
pub async fn publish<T: Event>(
    js: &jetstream::Context,
    envelope: &Envelope<T>,
) -> Result<(), BoxError> {
    let payload = serde_json::to_vec(envelope)?;
    publish_raw(
        js,
        envelope.data.subject(),
        &envelope.event_id.to_string(),
        payload.into(),
    )
    .await
}

/// Runs a durable pull consumer forever. Messages are acked when `handle` succeeds and
/// redelivered after 5 s when it fails (at-least-once; handlers must be idempotent).
pub async fn run_consumer<F, Fut>(
    js: jetstream::Context,
    stream_name: &str,
    config: pull::Config,
    mut handle: F,
) where
    F: FnMut(Bytes) -> Fut,
    Fut: Future<Output = Result<(), BoxError>>,
{
    loop {
        if let Err(error) = consume(&js, stream_name, config.clone(), &mut handle).await {
            tracing::warn!(stream = stream_name, %error, "consumer stopped; restarting");
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}

async fn consume<F, Fut>(
    js: &jetstream::Context,
    stream_name: &str,
    config: pull::Config,
    handle: &mut F,
) -> Result<(), BoxError>
where
    F: FnMut(Bytes) -> Fut,
    Fut: Future<Output = Result<(), BoxError>>,
{
    let durable = config.durable_name.clone().unwrap_or_default();
    let consumer = js
        .get_stream(stream_name)
        .await?
        .get_or_create_consumer(&durable, config)
        .await?;
    let mut messages = consumer.messages().await?;
    tracing::info!(stream = stream_name, consumer = %durable, "consuming");
    while let Some(message) = messages.next().await {
        let message = message?;
        match handle(message.payload.clone()).await {
            Ok(()) => message.ack().await?,
            Err(error) => {
                tracing::warn!(subject = %message.subject, %error, "handler failed; will redeliver");
                message
                    .ack_with(AckKind::Nak(Some(Duration::from_secs(5))))
                    .await?;
            }
        }
    }
    Ok(())
}
