//! Retain operational events without changing v1 subjects or existing consumers.
//! NATS 2.11 per-message TTL expires new positions after one day (FR-45, A-04).
use async_nats::{
    HeaderMap,
    jetstream::{
        self,
        stream::{Config, DiscardPolicy, RawMessageErrorKind},
    },
};
use contracts::TELEMETRY_STREAM;
use platform::BoxError;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

pub fn headers(id: &str, subject: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert("Nats-Msg-Id", id);
    if subject.starts_with("telemetry.v1.position.") {
        headers.insert("Nats-TTL", "24h");
    }
    headers
}
/// Updates the existing stream in place. Never purge, recreate or rename it.
pub async fn ensure(
    js: &jetstream::Context,
    name: &str,
    subjects: &[&str],
) -> Result<jetstream::stream::Stream, BoxError> {
    let expected: Vec<String> = subjects.iter().map(|s| (*s).into()).collect();
    let stream = js
        .get_or_create_stream(Config {
            name: name.into(),
            subjects: expected.clone(),
            max_age: Duration::ZERO,
            duplicate_window: Duration::from_secs(120),
            allow_message_ttl: true,
            discard: DiscardPolicy::New,
            ..Default::default()
        })
        .await?;
    let mut config = stream.cached_info().config.clone();
    if config.subjects != expected {
        return Err("telemetry stream subjects differ; refusing automatic migration".into());
    }
    if config.max_age != Duration::ZERO
        || !config.allow_message_ttl
        || config.discard != DiscardPolicy::New
    {
        config.max_age = Duration::ZERO;
        config.allow_message_ttl = true;
        config.discard = DiscardPolicy::New;
        js.update_stream(config).await?;
    }
    Ok(js.get_stream(name).await?)
}
/// Bounded cleanup also expires pre-upgrade positions that have no TTL header.
/// Operational subjects are never deleted. Cursor wraps so young legacy data is revisited.
pub async fn cleanup(
    stream: &jetstream::stream::Stream,
    cursor: &mut u64,
    cutoff: i64,
) -> Result<(), BoxError> {
    let first = stream.cached_info().state.first_sequence;
    let last = stream.cached_info().state.last_sequence;
    if *cursor < first || *cursor > last {
        *cursor = first;
    }
    for _ in 0..200 {
        if *cursor == 0 || *cursor > last {
            break;
        }
        match stream.get_raw_message(*cursor).await {
            Ok(message) => {
                if message
                    .subject
                    .as_str()
                    .starts_with("telemetry.v1.position.")
                    && message.time.unix_timestamp() < cutoff
                {
                    stream.delete_message(*cursor).await?;
                }
            }
            Err(e) if e.kind() == RawMessageErrorKind::NoMessageFound => {}
            Err(e) => return Err(Box::new(e)),
        }
        *cursor += 1;
    }
    Ok(())
}
pub fn start(js: jetstream::Context) -> Arc<AtomicBool> {
    let ready = Arc::new(AtomicBool::new(false));
    let flag = ready.clone();
    tokio::spawn(async move {
        let mut cursor = 0;
        loop {
            match ensure(&js, TELEMETRY_STREAM, &["telemetry.v1.>"]).await {
                Ok(stream) => {
                    flag.store(true, Ordering::SeqCst);
                    if cleanup(
                        &stream,
                        &mut cursor,
                        chrono::Utc::now().timestamp() - 86_400,
                    )
                    .await
                    .is_err()
                    {
                        tracing::warn!("legacy position cleanup delayed; retrying");
                    }
                }
                Err(_) => {
                    flag.store(false, Ordering::SeqCst);
                    tracing::warn!("telemetry retention initialization failed; retrying");
                }
            }
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
    });
    ready
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_positions_get_ttl() {
        let p = headers("id", "telemetry.v1.position.bus-01");
        assert_eq!(p.get("Nats-TTL").unwrap().as_str(), "24h");
        for kind in ["stop", "passenger_count", "status"] {
            assert!(
                headers("id", &format!("telemetry.v1.{kind}.bus-01"))
                    .get("Nats-TTL")
                    .is_none()
            );
        }
    }
}
