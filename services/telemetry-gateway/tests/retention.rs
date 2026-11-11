//! Actual NATS migration and expiry test; run with an isolated NATS_URL.
use async_nats::{
    HeaderMap,
    jetstream::{self, stream::Config},
};
use std::time::Duration;
use telemetry_gateway::retention;
#[tokio::test]
#[ignore = "requires isolated NATS 2.11 at NATS_URL"]
async fn upgrade_preserves_existing_messages_and_only_position_ttl_expires() {
    let url = std::env::var("NATS_URL").expect("isolated NATS_URL");
    let client = async_nats::connect(url).await.unwrap();
    let js = jetstream::new(client);
    let id = uuid::Uuid::new_v4().simple().to_string();
    let name = format!("TEST_{id}");
    let subject = format!("retention.{id}.>");
    let position_subject = format!("telemetry.v1.position.{id}");
    js.create_stream(Config {
        name: name.clone(),
        subjects: vec![subject.clone(), position_subject.clone()],
        max_age: Duration::from_secs(86_400),
        ..Default::default()
    })
    .await
    .unwrap();
    let legacy = js
        .publish(format!("retention.{id}.stop.bus"), "legacy".into())
        .await
        .unwrap()
        .await
        .unwrap();
    let old_position = js
        .publish(position_subject, "legacy-position".into())
        .await
        .unwrap()
        .await
        .unwrap();
    let stream = retention::ensure(
        &js,
        &name,
        &[&subject, &format!("telemetry.v1.position.{id}")],
    )
    .await
    .unwrap();
    assert_eq!(stream.cached_info().config.max_age, Duration::ZERO);
    assert!(stream.cached_info().config.allow_message_ttl);
    assert_eq!(
        stream
            .get_raw_message(legacy.sequence)
            .await
            .unwrap()
            .payload
            .as_ref(),
        b"legacy"
    );
    let mut cursor = 0;
    retention::cleanup(&stream, &mut cursor, chrono::Utc::now().timestamp() + 1)
        .await
        .unwrap();
    assert!(stream.get_raw_message(old_position.sequence).await.is_err());
    assert!(stream.get_raw_message(legacy.sequence).await.is_ok());
    let mut ttl = HeaderMap::new();
    ttl.insert("Nats-TTL", "1s");
    let position = js
        .publish_with_headers(
            format!("retention.{id}.position.bus"),
            ttl,
            "position".into(),
        )
        .await
        .unwrap()
        .await
        .unwrap();
    let op = js
        .publish(format!("retention.{id}.count.bus"), "permanent".into())
        .await
        .unwrap()
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_secs(2)).await;
    let stream = retention::ensure(
        &js,
        &name,
        &[&subject, &format!("telemetry.v1.position.{id}")],
    )
    .await
    .unwrap();
    assert!(stream.get_raw_message(position.sequence).await.is_err());
    assert!(stream.get_raw_message(legacy.sequence).await.is_ok());
    assert!(stream.get_raw_message(op.sequence).await.is_ok());
    if let Ok(container) = std::env::var("NATS_TEST_CONTAINER") {
        assert!(
            container.starts_with("metro-retention-"),
            "use an isolated test container"
        );
        let result = std::process::Command::new("docker")
            .args(["restart", &container])
            .output()
            .unwrap();
        assert!(result.status.success());
        let restored = tokio::time::timeout(Duration::from_secs(30), async {
            loop {
                if let Ok(stream) = js.get_stream(&name).await {
                    break stream;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(restored.cached_info().config.max_age, Duration::ZERO);
        assert!(restored.get_raw_message(legacy.sequence).await.is_ok());
        assert!(restored.get_raw_message(op.sequence).await.is_ok());
    }
    js.delete_stream(name).await.unwrap();
}
