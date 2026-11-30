//! 004 T030: the live hub (research R7, LIV-011, SC-002; quickstart 9 and 9b). Time is
//! injected through `Hub::tick(now)` (research R10); NOTIFY goes through a real listener.

use crate::common;

use std::time::Duration;

use chrono::{SubsecRound, TimeDelta, Utc};
use common::live::{run::*, *};
use contracts::{
    api::{LiveSnapshot, TripEndReason, VehicleSnapshot},
    telemetry::StopEventKind::{Arrival, Departure},
};
use core_api::live::{
    consumer::apply_position_in,
    hub::{Hub, LiveEvent, Refused, Subscription, TICK},
};
use sqlx::PgPool;

async fn next(subscription: &mut Subscription) -> LiveEvent {
    tokio::time::timeout(Duration::from_secs(5), subscription.next())
        .await
        .expect("an event within 5 s")
        .expect("the hub is running")
}

async fn nothing_within(subscription: &mut Subscription, millis: u64) {
    let event = tokio::time::timeout(Duration::from_millis(millis), subscription.next()).await;
    assert!(event.is_err(), "unexpected event {event:?}");
}

fn snapshot(event: LiveEvent) -> LiveSnapshot {
    match event {
        LiveEvent::Snapshot(snapshot) => snapshot,
        other => panic!("expected a snapshot, got {other:?}"),
    }
}

/// Starts the listener and waits until it listens, so no notification is missed.
async fn listening_hub(pool: &PgPool) -> Hub {
    let hub = Hub::default();
    tokio::spawn(hub.clone().run(pool.clone()));
    for _ in 0..100 {
        if hub.is_listening() && hub.is_loaded() {
            return hub;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the hub did not start listening");
}

fn label(event: &LiveEvent) -> String {
    match event {
        LiveEvent::Snapshot(_) => "snapshot".to_owned(),
        LiveEvent::Vehicle(v) => format!("vehicle {} {:?}", v.vehicle_id, v.delay_seconds),
        LiveEvent::Trip(t) => format!("trip {} {:?}", t.dated_trip_id, t.delay_seconds),
        LiveEvent::TripEnded(e) => format!("trip_ended {} {:?}", e.dated_trip_id, e.ended_reason),
    }
}

/// Every event until none arrives for 700 ms, as labels.
async fn settle(subscription: &mut Subscription) -> Vec<String> {
    let mut labels = Vec::new();
    while let Ok(Some(event)) =
        tokio::time::timeout(Duration::from_millis(700), subscription.next()).await
    {
        labels.push(label(&event));
    }
    labels
}

/// Whether `wanted` appears in `labels` in this order, not necessarily next to each other.
fn in_order(labels: &[String], wanted: &[&str]) -> bool {
    let mut rest = labels.iter();
    wanted.iter().all(|w| rest.any(|l| l == w))
}

#[sqlx::test]
async fn the_first_message_is_the_snapshot_of_vehicles_and_active_trips(pool: PgPool) {
    load_network(&pool).await;
    let now = at("2026-11-16T08:02:00Z");
    send_position(
        &pool,
        "bus-01",
        1,
        Some(S1_TRIP),
        at("2026-11-16T08:01:00Z"),
        now,
    )
    .await;
    stop(
        &pool,
        "bus-01",
        2,
        S1_TRIP,
        "s1-a",
        Departure,
        at("2026-11-16T08:01:30Z"),
        now,
    )
    .await;
    let hub = Hub::default();
    assert!(hub.subscribe("203.0.113.1").is_err(), "not loaded yet");
    hub.reload(&pool, now).await.unwrap();
    let mut subscription = hub.subscribe("203.0.113.1").unwrap();
    let first = snapshot(next(&mut subscription).await);
    assert_eq!(first.vehicles.len(), 1);
    assert_eq!(first.vehicles[0].delay_seconds, Some(90));
    assert_eq!(first.trips.len(), 1);
    assert_eq!(first.trips[0].dated_trip_id, S1_TRIP);
}

/// André's review of #66 (2026-11-30): the first snapshot reads vehicles and trips at one point
/// in time, so a delay committed between the two reads cannot appear in one and not the other.
#[sqlx::test]
async fn a_change_committed_during_the_reload_is_in_neither_or_both_halves_of_the_snapshot(
    pool: PgPool,
) {
    load_network(&pool).await;
    let now = at("2026-11-16T08:02:00Z");
    send_position(
        &pool,
        "bus-01",
        1,
        Some(S1_TRIP),
        at("2026-11-16T08:01:00Z"),
        now,
    )
    .await;
    stop(
        &pool,
        "bus-01",
        2,
        S1_TRIP,
        "s1-a",
        Departure,
        at("2026-11-16T08:01:30Z"),
        now,
    )
    .await;
    let hub = Hub::default();
    let writer = pool.clone();
    hub.reload_with(&pool, now, || async move {
        sqlx::query("UPDATE live_trips SET delay_seconds = 400 WHERE dated_trip_id = $1")
            .bind(S1_TRIP)
            .execute(&writer)
            .await
            .unwrap();
    })
    .await
    .unwrap();
    let mut subscription = hub.subscribe("203.0.113.1").unwrap();
    let first = snapshot(next(&mut subscription).await);
    assert_eq!(first.vehicles[0].delay_seconds, Some(90));
    assert_eq!(
        first.trips[0].delay_seconds, first.vehicles[0].delay_seconds,
        "the snapshot mixes two points in time"
    );
    // The next reload sees the committed change in both halves.
    hub.reload(&pool, now).await.unwrap();
    let second = snapshot(next(&mut subscription).await);
    assert_eq!(second.vehicles[0].delay_seconds, Some(400));
    assert_eq!(second.trips[0].delay_seconds, Some(400));
}

#[sqlx::test]
async fn only_committed_changes_reach_subscribers(pool: PgPool) {
    let hub = listening_hub(&pool).await;
    let mut subscription = hub.subscribe("203.0.113.1").unwrap();
    snapshot(next(&mut subscription).await);
    let now = Utc::now();

    let mut tx = pool.begin().await.unwrap();
    let mut rolled_back = position_report("bus-09", 1, None, now);
    rolled_back.lat = 40.99;
    apply_position_in(&mut tx, ACTIVE, &position_bytes(rolled_back), now)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    nothing_within(&mut subscription, 500).await;

    send_position(&pool, "bus-01", 1, None, now, now).await;
    match next(&mut subscription).await {
        LiveEvent::Vehicle(vehicle) => assert_eq!(vehicle.vehicle_id, "bus-01"),
        other => panic!("expected bus-01, got {other:?}"),
    }
}

#[sqlx::test]
async fn a_silent_vehicle_turns_unknown_after_more_than_thirty_seconds(pool: PgPool) {
    // Microseconds, PostgreSQL's precision: Linux clocks give nanoseconds, and an untruncated
    // value would be stored slightly earlier than the one the ticks are based on.
    let recorded = (Utc::now() - TimeDelta::seconds(5)).trunc_subsecs(6);
    send_position(&pool, "bus-01", 1, None, recorded, recorded).await;
    let hub = Hub::default();
    hub.reload(&pool, Utc::now()).await.unwrap();
    let mut subscription = hub.subscribe("203.0.113.1").unwrap();
    assert!(!snapshot(next(&mut subscription).await).vehicles[0].stale);

    hub.tick(recorded + TimeDelta::seconds(30));
    nothing_within(&mut subscription, 200).await;
    hub.tick(recorded + TimeDelta::milliseconds(30_001));
    match next(&mut subscription).await {
        LiveEvent::Vehicle(VehicleSnapshot {
            vehicle_id, stale, ..
        }) => {
            assert_eq!((vehicle_id.as_str(), stale), ("bus-01", true));
        }
        other => panic!("expected the unknown transition, got {other:?}"),
    }
    hub.tick(recorded + TimeDelta::seconds(60));
    nothing_within(&mut subscription, 200).await;
    // A 1 s tick bounds the transition at 31 s after recorded_at, inside SC-002's 40 s.
    assert!(TICK <= Duration::from_secs(1));
}

/// Quickstart 9b: delay changes, activation and end reach a map that follows only vehicles.
#[sqlx::test]
async fn trip_changes_are_also_sent_as_vehicles_on_that_trip(pool: PgPool) {
    load_network(&pool).await;
    let hub = listening_hub(&pool).await;
    let mut subscription = hub.subscribe("203.0.113.1").unwrap();
    snapshot(next(&mut subscription).await);
    let now = at("2026-11-16T08:20:00Z");
    let trip = |delay: &str| format!("trip {S1_TRIP} {delay}");

    send_position(
        &pool,
        "bus-a",
        1,
        Some(S1_TRIP),
        at("2026-11-16T08:00:00Z"),
        now,
    )
    .await;
    let activation = settle(&mut subscription).await;
    assert!(
        in_order(&activation, &[&trip("None"), "vehicle bus-a None"]),
        "{activation:?}"
    );

    // A delay change without any new position.
    stop(
        &pool,
        "bus-a",
        2,
        S1_TRIP,
        "s1-a",
        Departure,
        at("2026-11-16T08:01:00Z"),
        now,
    )
    .await;
    let delay = settle(&mut subscription).await;
    assert!(
        in_order(&delay, &[&trip("Some(60)"), "vehicle bus-a Some(60)"]),
        "{delay:?}"
    );

    // The end at the last stop: the vehicle's delay becomes null.
    stop(
        &pool,
        "bus-a",
        3,
        S1_TRIP,
        "s1-b",
        Arrival,
        at("2026-11-16T08:11:00Z"),
        now,
    )
    .await;
    let end = settle(&mut subscription).await;
    let ended = format!("trip_ended {S1_TRIP} {:?}", TripEndReason::LastStop);
    assert!(in_order(&end, &[&ended, "vehicle bus-a None"]), "{end:?}");
}

#[sqlx::test]
async fn a_lagging_subscriber_gets_a_new_snapshot(pool: PgPool) {
    let recorded = Utc::now() - TimeDelta::seconds(5);
    for vehicle in 1..=5 {
        send_position(
            &pool,
            &format!("bus-0{vehicle}"),
            1,
            None,
            recorded,
            recorded,
        )
        .await;
    }
    let hub = Hub::new(10, 2);
    hub.reload(&pool, Utc::now()).await.unwrap();
    let mut subscription = hub.subscribe("203.0.113.1").unwrap();
    snapshot(next(&mut subscription).await);
    // Five unknown transitions overflow a buffer of two.
    hub.tick(recorded + TimeDelta::seconds(31));
    let resync = snapshot(next(&mut subscription).await);
    assert_eq!(resync.vehicles.len(), 5);
    assert!(
        resync.vehicles.iter().all(|v| v.stale),
        "the new snapshot has the current state"
    );
}

#[sqlx::test]
async fn a_lost_listener_connection_reloads_and_sends_a_snapshot(pool: PgPool) {
    let hub = listening_hub(&pool).await;
    let mut subscription = hub.subscribe("203.0.113.1").unwrap();
    snapshot(next(&mut subscription).await);
    let now = Utc::now();
    send_position(&pool, "bus-01", 1, None, now, now).await;
    assert!(matches!(
        next(&mut subscription).await,
        LiveEvent::Vehicle(_)
    ));

    let terminated: i64 = sqlx::query_scalar(
        "SELECT count(pg_terminate_backend(pid)) FROM pg_stat_activity
         WHERE datname = current_database() AND query ILIKE 'LISTEN%' AND pid <> pg_backend_pid()",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(terminated, 1, "the listener's connection");
    let resync = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Some(LiveEvent::Snapshot(snapshot)) = subscription.next().await {
                return snapshot;
            }
        }
    })
    .await
    .expect("a snapshot after the reconnect");
    assert_eq!(resync.vehicles.len(), 1);
    // And the listener works again.
    send_position(&pool, "bus-02", 1, None, now, now).await;
    let after = settle(&mut subscription).await;
    assert!(
        after.iter().any(|l| l == "vehicle bus-02 None"),
        "{after:?}"
    );
}

/// At most `per_address` open streams per client address (Miguel's review, contracts/http-api.md).
#[sqlx::test]
async fn streams_are_limited_per_client_address(pool: PgPool) {
    let hub = Hub::new(10, 1024).with_per_address_limit(2);
    hub.reload(&pool, Utc::now()).await.unwrap();
    let first = hub.subscribe("203.0.113.1").unwrap();
    let _second = hub.subscribe("203.0.113.1").unwrap();
    assert_eq!(
        hub.subscribe("203.0.113.1").err(),
        Some(Refused::TooManyFromAddress)
    );
    let _other = hub.subscribe("198.51.100.7").unwrap();
    drop(first);
    assert!(
        hub.subscribe("203.0.113.1").is_ok(),
        "a closed stream frees its address slot"
    );
}
