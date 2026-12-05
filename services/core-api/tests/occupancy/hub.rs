//! 012 T026: the live stream carries each active trip's level and pushes only level changes
//! (quickstart 10 and 14, OCC-009, OCC-015, research R7). Modelled on 004's `tests/live/hub.rs`:
//! NOTIFY goes through a real listener.

use crate::common;

use std::time::Duration;

use chrono::{DateTime, Utc};
use common::live::{occupancy::*, run::send_position, *};
use contracts::api::{LiveSnapshot, LiveTrip, OccupancyLevel};
use core_api::live::hub::{Hub, LiveEvent, Subscription};
use serde_json::Value;
use sqlx::PgPool;

/// Keys no live event may contain (OCC-009).
const FORBIDDEN: [&str; 6] = [
    "raw_count",
    "capacity",
    "seated",
    "out_of_range",
    "flagged",
    "flagged_counts",
];

fn t(text: &str) -> DateTime<Utc> {
    at(&format!("2026-11-16T{text}Z"))
}

const NOW: &str = "2026-11-16T08:20:00Z";

async fn names(pool: &PgPool, vehicle: &str, sequence: u64, when: DateTime<Utc>) {
    send_position(pool, vehicle, sequence, Some(S1_TRIP), when, at(NOW)).await;
}

async fn next(subscription: &mut Subscription) -> LiveEvent {
    tokio::time::timeout(Duration::from_secs(5), subscription.next())
        .await
        .expect("an event within 5 s")
        .expect("the hub is running")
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

fn assert_no_forbidden_key(event: &LiveEvent) {
    fn keys(value: &Value, found: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                for (key, inner) in map {
                    found.push(key.clone());
                    keys(inner, found);
                }
            }
            Value::Array(items) => items.iter().for_each(|item| keys(item, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    keys(&event.data(), &mut found);
    for key in FORBIDDEN {
        assert!(!found.iter().any(|k| k == key), "{key} in {}", event.data());
    }
}

/// Every event until none arrives for 700 ms; each is scanned for the forbidden keys.
async fn settle(subscription: &mut Subscription) -> Vec<LiveEvent> {
    let mut events = Vec::new();
    while let Ok(Some(event)) =
        tokio::time::timeout(Duration::from_millis(700), subscription.next()).await
    {
        assert_no_forbidden_key(&event);
        events.push(event);
    }
    events
}

/// The `trip` events among `events`.
fn trips(events: &[LiveEvent]) -> Vec<LiveTrip> {
    events
        .iter()
        .filter_map(|event| match event {
            LiveEvent::Trip(trip) => Some(trip.clone()),
            _ => None,
        })
        .collect()
}

#[sqlx::test]
async fn the_snapshot_carries_each_trip_level_and_unknown_as_null(pool: PgPool) {
    load_network(&pool).await;
    names(&pool, "bus-01", 1, t("08:00:30")).await;
    send_count(&pool, "bus-01", 2, S1_TRIP, "hub", 60, 0, t("08:05:00")).await;
    send_position(
        &pool,
        "bus-02",
        1,
        Some(S1_TRIP_2),
        t("09:00:30"),
        t("09:01:00"),
    )
    .await;
    let hub = Hub::default();
    hub.reload(&pool, at(NOW)).await.unwrap();
    let mut subscription = hub.subscribe("203.0.113.1").unwrap();
    let first = next(&mut subscription).await;
    assert_no_forbidden_key(&first);
    let levels: Vec<_> = snapshot(first)
        .trips
        .into_iter()
        .map(|trip| (trip.dated_trip_id, trip.occupancy_level))
        .collect();
    assert_eq!(
        levels,
        [
            (S1_TRIP.to_owned(), Some(OccupancyLevel::Medium)),
            (S1_TRIP_2.to_owned(), None),
        ]
    );
}

#[sqlx::test]
async fn only_a_change_of_level_is_pushed(pool: PgPool) {
    load_network(&pool).await;
    names(&pool, "bus-01", 1, t("08:00:30")).await;
    let hub = listening_hub(&pool).await;
    let mut subscription = hub.subscribe("203.0.113.1").unwrap();
    snapshot(next(&mut subscription).await);
    let level_of = |events: &[LiveEvent]| -> Vec<Option<OccupancyLevel>> {
        trips(events).iter().map(|t| t.occupancy_level).collect()
    };

    // Unknown to low: the level becomes known.
    send_count(&pool, "bus-01", 2, S1_TRIP, "s1-a", 30, 0, t("08:01:00")).await;
    let events = settle(&mut subscription).await;
    assert_eq!(level_of(&events), [Some(OccupancyLevel::Low)]);

    // Low to medium: one trip event.
    send_count(&pool, "bus-01", 3, S1_TRIP, "hub", 30, 0, t("08:05:00")).await;
    let events = settle(&mut subscription).await;
    assert_eq!(level_of(&events), [Some(OccupancyLevel::Medium)]);

    // Within medium: nothing at all is sent.
    send_count(&pool, "bus-01", 4, S1_TRIP, "hub", 10, 0, t("08:06:00")).await;
    let quiet = tokio::time::timeout(Duration::from_millis(500), subscription.next()).await;
    assert!(quiet.is_err(), "unexpected event {quiet:?}");
}

#[sqlx::test]
async fn a_new_current_vehicle_brings_its_own_level_and_new_subscribers_see_it(pool: PgPool) {
    load_network(&pool).await;
    names(&pool, "bus-a", 1, t("08:00:00")).await;
    send_count(&pool, "bus-a", 2, S1_TRIP, "s1-a", 10, 0, t("08:00:40")).await;
    let hub = listening_hub(&pool).await;
    let mut subscription = hub.subscribe("203.0.113.1").unwrap();
    let first = snapshot(next(&mut subscription).await);
    assert_eq!(first.trips[0].occupancy_level, Some(OccupancyLevel::Low));

    // B counts on the trip while A is still current: the shown level does not change.
    send_count(&pool, "bus-b", 2, S1_TRIP, "hub", 120, 0, t("08:05:00")).await;
    let events = settle(&mut subscription).await;
    assert_eq!(trips(&events), Vec::<LiveTrip>::new());

    // B becomes the current vehicle: one trip event with B's level.
    names(&pool, "bus-b", 3, t("08:05:30")).await;
    let events = settle(&mut subscription).await;
    let switched: Vec<_> = trips(&events)
        .into_iter()
        .map(|t| (t.vehicle_id, t.occupancy_level))
        .collect();
    assert_eq!(switched, [("bus-b".to_owned(), Some(OccupancyLevel::Full))]);

    // A reconnecting client starts from a snapshot with the current level.
    let mut again = hub.subscribe("203.0.113.2").unwrap();
    let resync = next(&mut again).await;
    assert_no_forbidden_key(&resync);
    assert_eq!(
        snapshot(resync).trips[0].occupancy_level,
        Some(OccupancyLevel::Full)
    );
}
