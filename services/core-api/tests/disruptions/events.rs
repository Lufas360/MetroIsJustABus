//! 005 T008 and T015: outbox order for one disruption and the payload of `DisruptionChanged`.
//! The outbox is only a table here, as in the purchase tests; publishing after a NATS outage is
//! checked by the Compose scenario (quickstart 7), not here.

use std::time::Duration;

use contracts::{Envelope, core_events::DisruptionStatus};
use core_api::outbox::enqueue_now;
use sqlx::PgPool;
use uuid::Uuid;

use crate::support::*;

fn event(
    id: Uuid,
    status: DisruptionStatus,
) -> Envelope<contracts::core_events::DisruptionChanged> {
    Envelope::new(contracts::core_events::DisruptionChanged {
        disruption_id: id,
        dated_trip_id: None,
        scopes: Vec::new(),
        kind: contracts::core_events::DisruptionKind::Other,
        status,
        source: contracts::core_events::DisruptionSource::Operator,
        delay_minutes: None,
        description: "x".into(),
        starts_at: None,
        ends_at: None,
    })
}

/// Transaction A starts first but takes the disruption's lock second: with `enqueue_now` its
/// event is still published after B's, in change order (research R7, DIS-018).
#[sqlx::test]
async fn events_of_one_disruption_publish_in_lock_order(pool: PgPool) {
    setup(&pool).await;
    let id = operator_disruption(&pool, "other", &[], ago(5), None).await;

    let mut a = pool.begin().await.unwrap();
    sqlx::query("SELECT 1").execute(&mut *a).await.unwrap(); // A's transaction has started
    tokio::time::sleep(Duration::from_millis(20)).await;

    let mut b = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM disruptions WHERE id = $1 FOR UPDATE")
        .bind(id)
        .execute(&mut *b)
        .await
        .unwrap();
    let a_task = tokio::spawn(async move {
        sqlx::query("SELECT 1 FROM disruptions WHERE id = $1 FOR UPDATE")
            .bind(id)
            .execute(&mut *a)
            .await
            .unwrap();
        enqueue_now(&mut a, &event(id, DisruptionStatus::Closed))
            .await
            .unwrap();
        a.commit().await.unwrap();
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    enqueue_now(&mut b, &event(id, DisruptionStatus::Active))
        .await
        .unwrap();
    b.commit().await.unwrap();
    a_task.await.unwrap();

    let order: Vec<_> = events(&pool).await.iter().map(|e| e.data.status).collect();
    assert_eq!(order, [DisruptionStatus::Active, DisruptionStatus::Closed]);
}

#[sqlx::test]
async fn payloads_are_version_1_with_the_period_and_the_closed_event_carries_the_end(pool: PgPool) {
    setup(&pool).await;
    let opened = ago(3);
    delay(&pool, 301, opened).await;
    pass(&pool).await;
    ended(&pool, "last_stop", 301, ago(2)).await;
    pass(&pool).await;
    let events = events(&pool).await;
    assert_eq!(events.len(), 2);
    for event in &events {
        assert_eq!(event.event_type, "core.disruption_changed");
        assert_eq!(event.schema_version, 1);
        assert_eq!(event.data.starts_at, Some(opened));
    }
    assert_eq!(events[0].data.ends_at, None);
    assert!(events[1].data.ends_at.is_some());
    // Each outbox row's id is its envelope's event id, the JetStream message id (FR-35).
    let ids: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM outbox ORDER BY created_at")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(ids, events.iter().map(|e| e.event_id).collect::<Vec<_>>());
}

#[sqlx::test]
async fn with_no_broker_disruptions_are_still_created_and_their_events_wait_in_the_outbox(
    pool: PgPool,
) {
    // No relay runs in this test: the stream may as well be down.
    setup(&pool).await;
    delay(&pool, 301, ago(2)).await;
    pass(&pool).await;
    assert_eq!(automatic(&pool, S1_TRIP).await.len(), 1);
    let unpublished: i64 =
        sqlx::query_scalar("SELECT count(*) FROM outbox WHERE published_at IS NULL")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(unpublished, 1);
}

#[sqlx::test]
async fn automatic_event_keeps_the_planned_trip_and_identifies_only_the_delayed_date(pool: PgPool) {
    setup(&pool).await;
    let other_date = format!("{S1_PLANNED}@2026-11-17");
    sqlx::query(
        "INSERT INTO live_trips (dated_trip_id, planned_trip_id, service_date, line_id,
            vehicle_id, state, activated_at, last_telemetry_at)
         VALUES ($1, $2, '2026-11-17', 'S1', 'bus-01', 'active', now(), now())",
    )
    .bind(&other_date)
    .bind(S1_PLANNED)
    .execute(&pool)
    .await
    .unwrap();

    delay(&pool, 301, ago(1)).await;
    pass(&pool).await;

    let payloads: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT payload FROM outbox WHERE subject = 'core.v1.disruption.changed'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(payloads.len(), 1);
    assert_eq!(payloads[0]["schema_version"], 1);
    assert_eq!(
        payloads[0]["data"]["scopes"],
        serde_json::json!([{ "kind": "trip", "id": S1_PLANNED }])
    );
    assert_eq!(payloads[0]["data"]["dated_trip_id"], S1_TRIP);
    assert!(automatic(&pool, &other_date).await.is_empty());
}
