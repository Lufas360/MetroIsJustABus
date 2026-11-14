//! 004 T023: the delay feed for 005 (LIV-014, SC-006, contracts/delay-feed.md).

mod common;

use std::time::Duration;

use common::{
    count,
    live::{run::*, *},
};
use contracts::telemetry::StopEventKind::{Arrival, Departure};
use core_api::live::{
    consumer::{Outcome, apply_in, handle_operational_at},
    lifecycle::sweep,
};
use sqlx::PgPool;

fn change(
    entry: &(String, String, Option<i32>, Option<String>),
) -> (&str, Option<i32>, Option<&str>) {
    (entry.1.as_str(), entry.2, entry.3.as_deref())
}

#[sqlx::test]
async fn each_real_change_is_logged_once(pool: PgPool) {
    load_network(&pool).await;
    let now = at("2026-11-16T08:20:00Z");
    let first = stop_bytes(stop_event(
        "bus-01",
        1,
        S1_TRIP,
        "s1-a",
        Departure,
        at("2026-11-16T08:04:00Z"),
    ));
    handle_operational_at(&pool, ACTIVE, &first, now)
        .await
        .unwrap();
    // 240 -> 301
    stop(
        &pool,
        "bus-01",
        2,
        S1_TRIP,
        "hub",
        Arrival,
        at("2026-11-16T08:10:01Z"),
        now,
    )
    .await;
    // Redelivery of the first event, and a crash between commit and acknowledgement, add nothing.
    assert_eq!(
        handle_operational_at(&pool, ACTIVE, &first, now)
            .await
            .unwrap(),
        Outcome::Unchanged
    );
    // Same delay again (301 -> 301): no entry.
    stop(
        &pool,
        "bus-01",
        3,
        S1_TRIP,
        "hub",
        Departure,
        at("2026-11-16T08:10:01Z"),
        now,
    )
    .await;
    // An older event does not change the current delay: no entry.
    stop(
        &pool,
        "bus-02",
        1,
        S1_TRIP,
        "s1-a",
        Arrival,
        at("2026-11-16T08:01:00Z"),
        now,
    )
    .await;
    // 301 -> 120 at the last stop, which also ends the trip.
    stop(
        &pool,
        "bus-01",
        4,
        S1_TRIP,
        "s1-b",
        Arrival,
        at("2026-11-16T08:12:00Z"),
        now,
    )
    .await;

    let log = delay_log(&pool).await;
    assert!(log.iter().all(|entry| entry.0 == S1_TRIP));
    assert_eq!(
        log.iter().map(change).collect::<Vec<_>>(),
        [
            ("trip_activated", None, None),
            ("delay_changed", Some(240), None),
            ("delay_changed", Some(301), None),
            ("delay_changed", Some(120), None),
            ("trip_ended", Some(120), Some("last_stop")),
        ]
    );
    let causes: Vec<Option<uuid::Uuid>> =
        sqlx::query_scalar("SELECT cause_event_id FROM trip_delay_log ORDER BY seq")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert!(causes.iter().all(Option::is_some));
    assert_eq!(
        count(&pool, "SELECT count(*) FROM outbox").await,
        0,
        "004 writes no disruption"
    );
}

#[sqlx::test]
async fn every_end_and_reactivation_is_logged(pool: PgPool) {
    load_network(&pool).await;
    let now = at("2026-11-16T08:10:00Z");
    send_position(
        &pool,
        "bus-01",
        1,
        Some(S1_TRIP),
        at("2026-11-16T08:00:00Z"),
        now,
    )
    .await;
    send_position(
        &pool,
        "bus-01",
        2,
        Some(S1_TRIP_2),
        at("2026-11-16T08:01:00Z"),
        now,
    )
    .await;
    sweep(&pool, at("2026-11-16T09:00:00Z")).await.unwrap();
    send_position(
        &pool,
        "bus-01",
        3,
        Some(S1_TRIP_2),
        at("2026-11-16T08:59:00Z"),
        at("2026-11-16T09:00:00Z"),
    )
    .await;
    let log = delay_log(&pool).await;
    assert_eq!(
        log.iter()
            .map(|e| (e.0.as_str(), e.1.as_str(), e.3.as_deref()))
            .collect::<Vec<_>>(),
        [
            (S1_TRIP, "trip_activated", None),
            (S1_TRIP, "trip_ended", Some("vehicle_moved_on")),
            (S1_TRIP_2, "trip_activated", None),
            (S1_TRIP_2, "trip_ended", Some("silence")),
            (S1_TRIP_2, "trip_activated", None),
        ]
    );
    let silence_cause: Option<uuid::Uuid> = sqlx::query_scalar(
        "SELECT cause_event_id FROM trip_delay_log WHERE ended_reason = 'silence'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(silence_cause, None);
}

#[sqlx::test]
async fn a_rolled_back_transaction_leaves_no_entry(pool: PgPool) {
    load_network(&pool).await;
    let bytes = stop_bytes(stop_event(
        "bus-01",
        1,
        S1_TRIP,
        "s1-a",
        Departure,
        at("2026-11-16T08:04:00Z"),
    ));
    let mut tx = pool.begin().await.unwrap();
    assert_eq!(
        apply_in(&mut tx, ACTIVE, &bytes, at("2026-11-16T08:05:00Z"))
            .await
            .unwrap(),
        Outcome::Applied
    );
    tx.rollback().await.unwrap();
    assert_eq!(count(&pool, "SELECT count(*) FROM trip_delay_log").await, 0);
    assert_eq!(count(&pool, "SELECT count(*) FROM live_trips").await, 0);
    assert_eq!(
        count(&pool, "SELECT count(*) FROM telemetry_inbox").await,
        0
    );
}

/// Per trip, `seq` follows commit order: a writer waiting for the trip's row lock draws its
/// `seq` only after the holder commits (delay-feed guarantee 4).
#[sqlx::test]
async fn a_writer_waiting_on_the_trip_lock_logs_after_the_holder_commits(pool: PgPool) {
    load_network(&pool).await;
    let now = at("2026-11-16T08:20:00Z");
    send_position(
        &pool,
        "bus-01",
        1,
        Some(S1_TRIP),
        at("2026-11-16T08:00:00Z"),
        now,
    )
    .await;

    let mut holder = pool.begin().await.unwrap();
    let first = stop_bytes(stop_event(
        "bus-01",
        2,
        S1_TRIP,
        "s1-a",
        Departure,
        at("2026-11-16T08:01:00Z"),
    ));
    apply_in(&mut holder, ACTIVE, &first, now).await.unwrap();

    let waiter = tokio::spawn({
        let pool = pool.clone();
        async move {
            stop(
                &pool,
                "bus-02",
                1,
                S1_TRIP,
                "hub",
                Departure,
                at("2026-11-16T08:07:00Z"),
                now,
            )
            .await
        }
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(
        !waiter.is_finished(),
        "the second writer waits for the trip's row lock"
    );
    holder.commit().await.unwrap();
    waiter.await.unwrap();

    let log = delay_log(&pool).await;
    assert_eq!(
        log.iter().map(change).collect::<Vec<_>>(),
        [
            ("trip_activated", None, None),
            ("delay_changed", Some(60), None),
            ("delay_changed", Some(120), None),
        ]
    );
}
