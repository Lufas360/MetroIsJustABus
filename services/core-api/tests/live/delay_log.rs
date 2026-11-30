//! 004 T023: the delay feed for 005 (LIV-014, SC-006, contracts/delay-feed.md).

use crate::common;

use std::time::Duration;

use common::{
    count,
    live::{run::*, *},
};
use contracts::api::TripEndReason;
use contracts::telemetry::StopEventKind::{Arrival, Departure};
use core_api::live::{
    consumer::{Outcome, apply_in, handle_operational_at},
    lifecycle::sweep,
    store::delay_log_after,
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

/// T035, delay-feed "After a core outage": the sweeper runs before the backlog, so a trip ends
/// by silence and is activated again by backlog messages inside the window; a trip that started
/// and ended inside the backlog logs both, with the old events as causes.
#[sqlx::test]
async fn a_backlog_after_a_long_outage_logs_silence_then_activation(pool: PgPool) {
    load_network(&pool).await;
    send_position(
        &pool,
        "bus-01",
        1,
        Some(S1_TRIP),
        at("2026-11-16T08:00:00Z"),
        at("2026-11-16T08:00:01Z"),
    )
    .await;

    // Core comes back at 09:00 after a long outage; the sweeper runs first.
    let back = at("2026-11-16T09:00:00Z");
    sweep(&pool, back).await.unwrap();
    // Backlog of bus-01: one message older than 30 minutes, then one inside the window.
    send_position(
        &pool,
        "bus-01",
        2,
        Some(S1_TRIP),
        at("2026-11-16T08:05:00Z"),
        back,
    )
    .await;
    send_position(
        &pool,
        "bus-01",
        3,
        Some(S1_TRIP),
        at("2026-11-16T08:40:00Z"),
        back,
    )
    .await;
    // Backlog of bus-02: a whole trip that ran during the outage.
    stop(
        &pool,
        "bus-02",
        1,
        S1_TRIP_2,
        "s1-a",
        Departure,
        at("2026-11-16T09:01:00Z"),
        at("2026-11-16T10:00:00Z"),
    )
    .await;
    stop(
        &pool,
        "bus-02",
        2,
        S1_TRIP_2,
        "s1-b",
        Arrival,
        at("2026-11-16T09:12:00Z"),
        at("2026-11-16T10:00:00Z"),
    )
    .await;

    let log: Vec<(String, String, Option<String>, Option<uuid::Uuid>)> = sqlx::query_as(
        "SELECT dated_trip_id, change, ended_reason, cause_event_id FROM trip_delay_log ORDER BY seq",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let first: Vec<_> = log
        .iter()
        .filter(|e| e.0 == S1_TRIP)
        .map(|e| (e.1.as_str(), e.2.as_deref()))
        .collect();
    assert_eq!(
        first,
        [
            ("trip_activated", None),
            ("trip_ended", Some("silence")),
            ("trip_activated", None)
        ]
    );
    let second: Vec<_> = log.iter().filter(|e| e.0 == S1_TRIP_2).collect();
    let changes: Vec<_> = second
        .iter()
        .map(|e| (e.1.as_str(), e.2.as_deref()))
        .collect();
    assert_eq!(
        changes,
        [
            ("trip_activated", None),
            ("delay_changed", None),
            ("delay_changed", None),
            ("trip_ended", Some("last_stop"))
        ]
    );
    let old_events: Vec<uuid::Uuid> = sqlx::query_scalar(
        "SELECT event_id FROM stop_events WHERE dated_trip_id = $1 ORDER BY sequence",
    )
    .bind(S1_TRIP_2)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        second[0].3,
        Some(old_events[0]),
        "activated by the first backlog event"
    );
    assert_eq!(
        second[3].3,
        Some(old_events[1]),
        "ended by the last backlog event"
    );
}

/// T036: the read helper for 005 returns one trip's entries after that trip's cursor, in `seq`
/// order, up to a limit.
#[sqlx::test]
async fn a_trip_is_read_after_its_own_cursor_in_seq_order(pool: PgPool) {
    load_network(&pool).await;
    let now = at("2026-11-16T09:20:00Z");
    stop(
        &pool,
        "bus-01",
        1,
        S1_TRIP,
        "s1-a",
        Departure,
        at("2026-11-16T08:01:00Z"),
        now,
    )
    .await;
    stop(
        &pool,
        "bus-02",
        1,
        S1_TRIP_2,
        "s1-a",
        Departure,
        at("2026-11-16T09:02:00Z"),
        now,
    )
    .await;
    stop(
        &pool,
        "bus-01",
        2,
        S1_TRIP,
        "s1-b",
        Arrival,
        at("2026-11-16T08:13:00Z"),
        now,
    )
    .await;

    let mut conn = pool.acquire().await.unwrap();
    let first = delay_log_after(&mut conn, S1_TRIP, 0, 100).await.unwrap();
    assert!(first.iter().all(|e| e.dated_trip_id == S1_TRIP));
    let seqs: Vec<i64> = first.iter().map(|e| e.seq).collect();
    assert!(seqs.windows(2).all(|w| w[0] < w[1]), "{seqs:?}");
    assert_eq!(first.len(), 4);
    assert_eq!(
        (
            first[3].change.as_str(),
            first[3].delay_seconds,
            first[3].ended_reason
        ),
        ("trip_ended", Some(180), Some(TripEndReason::LastStop))
    );
    let page = delay_log_after(&mut conn, S1_TRIP, seqs[0], 2)
        .await
        .unwrap();
    assert_eq!(page.iter().map(|e| e.seq).collect::<Vec<_>>(), &seqs[1..3]);
    assert!(
        delay_log_after(&mut conn, S1_TRIP, seqs[3], 10)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        delay_log_after(&mut conn, S1_TRIP_2, 0, 10)
            .await
            .unwrap()
            .len(),
        2
    );
}

/// Delay-feed guarantee 4 (Luís's review): trip X draws a lower `seq` than trip Y but commits
/// after it. A global cursor would already be past it; X's own cursor still reads it.
#[sqlx::test]
async fn a_late_commit_on_one_trip_is_still_read_through_its_cursor(pool: PgPool) {
    load_network(&pool).await;
    let now = at("2026-11-16T09:20:00Z");
    send_position(
        &pool,
        "bus-01",
        1,
        Some(S1_TRIP),
        at("2026-11-16T08:00:00Z"),
        now,
    )
    .await;
    let mut conn = pool.acquire().await.unwrap();
    let x_cursor = delay_log_after(&mut conn, S1_TRIP, 0, 100)
        .await
        .unwrap()
        .last()
        .unwrap()
        .seq;

    // Transaction A on trip X draws its seq and stays open.
    let mut a = pool.begin().await.unwrap();
    let late = stop_bytes(stop_event(
        "bus-01",
        2,
        S1_TRIP,
        "s1-a",
        Departure,
        at("2026-11-16T08:01:00Z"),
    ));
    apply_in(&mut a, ACTIVE, &late, now).await.unwrap();
    // Transaction B on trip Y draws a higher seq and commits first.
    stop(
        &pool,
        "bus-02",
        1,
        S1_TRIP_2,
        "s1-a",
        Departure,
        at("2026-11-16T09:02:00Z"),
        now,
    )
    .await;
    let y_last = delay_log_after(&mut conn, S1_TRIP_2, 0, 100)
        .await
        .unwrap()
        .last()
        .unwrap()
        .seq;
    a.commit().await.unwrap();

    let x_entries = delay_log_after(&mut conn, S1_TRIP, x_cursor, 100)
        .await
        .unwrap();
    assert_eq!(x_entries.len(), 1, "A's entry is read through X's cursor");
    assert!(
        x_entries[0].seq < y_last,
        "A drew the lower seq ({} < {y_last})",
        x_entries[0].seq
    );
    assert_eq!(x_entries[0].change, "delay_changed");
}
