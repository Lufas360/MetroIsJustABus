//! 012 T013: identity deduplication and anomalies of counts (quickstart 3, OCC-005, SC-002).

use crate::common;

use common::{
    count,
    live::{occupancy::*, run::ACTIVE, *},
};
use contracts::telemetry::StopEventKind;
use core_api::{
    live::{
        consumer::{Outcome, handle_operational},
        store::Anomaly,
    },
    occupancy::consumer::handle_count,
};
use sqlx::PgPool;

fn first_count() -> Vec<u8> {
    count_bytes(passenger_count(
        "bus-01",
        S1_TRIP,
        "s1-a",
        10,
        0,
        at("2026-11-16T08:00:00Z"),
        4,
    ))
}

#[sqlx::test]
async fn a_redelivered_count_is_stored_once_and_counted_once(pool: PgPool) {
    load_network(&pool).await;
    let bytes = first_count();
    assert_eq!(
        handle_count(&pool, ACTIVE, &bytes).await.unwrap(),
        Outcome::Applied
    );
    let after_first = occupancy_dump(&pool).await;
    assert_eq!(
        handle_count(&pool, ACTIVE, &bytes).await.unwrap(),
        Outcome::Unchanged
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM passenger_counts").await,
        1
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM telemetry_inbox WHERE kind = 'passenger_count'"
        )
        .await,
        1
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM telemetry_anomalies").await,
        0
    );
    assert_eq!(occupancy_dump(&pool).await, after_first);
    assert_eq!(
        summary(&pool, S1_TRIP, "bus-01").await.unwrap().raw_count,
        10
    );
}

#[sqlx::test]
async fn two_concurrent_copies_produce_one_effect(pool: PgPool) {
    load_network(&pool).await;
    let other = restarted(&pool).await;
    // Counts cannot be deleted (OCC-007), so each round uses a new identity.
    for round in 1..=20u64 {
        let bytes = count_bytes(passenger_count(
            "bus-01",
            S1_TRIP,
            "s1-a",
            1,
            0,
            at("2026-11-16T08:00:00Z") + chrono::Duration::seconds(i64::try_from(round).unwrap()),
            round,
        ));
        let (first, second) = tokio::join!(
            handle_count(&pool, ACTIVE, &bytes),
            handle_count(&other, ACTIVE, &bytes)
        );
        let mut outcomes = [first.unwrap(), second.unwrap()];
        outcomes.sort_by_key(|o| format!("{o:?}"));
        assert_eq!(outcomes, [Outcome::Applied, Outcome::Unchanged]);
        let stored = summary(&pool, S1_TRIP, "bus-01").await.unwrap();
        assert_eq!(stored.raw_count, i64::try_from(round).unwrap());
        assert_eq!(stored.count_events, i32::try_from(round).unwrap());
    }
    assert_eq!(
        count(&pool, "SELECT count(*) FROM passenger_counts").await,
        20
    );
}

#[sqlx::test]
async fn a_conflicting_copy_is_an_anomaly_and_the_first_effect_stands(pool: PgPool) {
    load_network(&pool).await;
    let recorded = at("2026-11-16T08:00:00Z");
    let first = count_bytes(passenger_count(
        "bus-01", S1_TRIP, "s1-a", 10, 0, recorded, 4,
    ));
    let other = count_bytes(passenger_count(
        "bus-01", S1_TRIP, "s1-a", 90, 0, recorded, 4,
    ));
    assert_eq!(
        handle_count(&pool, ACTIVE, &first).await.unwrap(),
        Outcome::Applied
    );
    let after_first = occupancy_dump(&pool).await;
    assert_eq!(
        handle_count(&pool, ACTIVE, &other).await.unwrap(),
        Outcome::Anomaly(Anomaly::ConflictingCopy)
    );
    let (vehicle, sequence): (Option<String>, Option<i64>) = sqlx::query_as(
        "SELECT vehicle_id, sequence FROM telemetry_anomalies WHERE reason = 'conflicting_copy'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((vehicle.as_deref(), sequence), (Some("bus-01"), Some(4)));
    assert_eq!(
        count(&pool, "SELECT count(*) FROM passenger_counts").await,
        1
    );
    assert_eq!(occupancy_dump(&pool).await, after_first);
}

#[sqlx::test]
async fn a_count_reusing_a_stop_event_identity_is_a_conflicting_copy(pool: PgPool) {
    load_network(&pool).await;
    let recorded = at("2026-11-16T08:00:00Z");
    let stop = stop_bytes(stop_event(
        "bus-01",
        4,
        S1_TRIP,
        "s1-a",
        StopEventKind::Departure,
        recorded,
    ));
    assert_eq!(
        handle_operational(&pool, ACTIVE, &stop).await.unwrap(),
        Outcome::Applied
    );
    assert_eq!(
        handle_count(&pool, ACTIVE, &first_count()).await.unwrap(),
        Outcome::Anomaly(Anomaly::ConflictingCopy)
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM passenger_counts").await,
        0
    );
    assert_eq!(occupancy_dump(&pool).await, Vec::<String>::new());
    let kind: String = sqlx::query_scalar(
        "SELECT kind FROM telemetry_inbox WHERE vehicle_id = 'bus-01' AND sequence = 4",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(kind, "stop");
}

#[sqlx::test]
async fn undecodable_and_misidentified_counts_are_anomalies_and_acknowledged(pool: PgPool) {
    load_network(&pool).await;
    let recorded = at("2026-11-16T08:00:00Z");
    // A stop event on the count consumer is not a count.
    let stop = stop_bytes(stop_event(
        "bus-01",
        5,
        S1_TRIP,
        "s1-a",
        StopEventKind::Departure,
        recorded,
    ));
    let cases: [(Vec<u8>, Anomaly); 4] = [
        (b"not json".to_vec(), Anomaly::Undecodable),
        (
            br#"{"event_id":"8c2a0f0e-0000-4000-8000-000000000000","event_type":"telemetry.passenger_count","data":{"vehicle_id":"bus-01"}}"#.to_vec(),
            Anomaly::Undecodable,
        ),
        (stop, Anomaly::Undecodable),
        (with_wrong_id(&first_count()), Anomaly::IdentityMismatch),
    ];
    for (bytes, reason) in cases {
        assert_eq!(
            handle_count(&pool, ACTIVE, &bytes).await.unwrap(),
            Outcome::Anomaly(reason),
            "{}",
            String::from_utf8_lossy(&bytes)
        );
    }
    assert_eq!(
        count(&pool, "SELECT count(*) FROM telemetry_anomalies").await,
        4
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM telemetry_inbox").await,
        0
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM passenger_counts").await,
        0
    );
    assert_eq!(occupancy_dump(&pool).await, Vec::<String>::new());
}
