//! 012 T014: the result does not depend on delivery order, and no watermark or lower-sequence
//! rule drops a count (quickstart 4, OCC-004, research R3, R11).

use crate::common;

use chrono::{DateTime, Duration, Utc};
use common::live::{
    occupancy::*,
    run::{send_position, stop},
    *,
};
use contracts::telemetry::StopEventKind;
use core_api::live::consumer::Outcome;
use sqlx::PgPool;

/// `(stop, boarded, alighted, minutes after 08:00)` in recorded order. On capacity 136 the
/// count after each is 5, -3 (flagged), 7, 142 (flagged), 122: two flags, in range at the end.
const TRIP: [(&str, u32, u32, i64); 5] = [
    ("s1-a", 5, 0, 0),
    ("s1-a", 0, 8, 1),
    ("hub", 10, 0, 5),
    ("hub", 135, 0, 6),
    ("s1-b", 0, 20, 10),
];

fn minute(offset: i64) -> DateTime<Utc> {
    at("2026-11-16T08:00:00Z") + Duration::minutes(offset)
}

async fn deliver(pool: &PgPool, vehicle: &str, order: &[usize]) {
    for &index in order {
        let (stop, boarded, alighted, offset) = TRIP[index];
        let sequence = u64::try_from(index + 1).unwrap();
        assert_eq!(
            send_count(
                pool,
                vehicle,
                sequence,
                S1_TRIP,
                stop,
                boarded,
                alighted,
                minute(offset)
            )
            .await,
            Outcome::Applied
        );
    }
}

#[sqlx::test]
async fn shuffled_delivery_gives_the_same_occupancy_as_recorded_order(pool: PgPool) {
    load_network(&pool).await;
    // Same counts, same recorded times and sequences, on two buses of the trip.
    deliver(&pool, "bus-01", &[0, 1, 2, 3, 4]).await;
    deliver(&pool, "bus-02", &[2, 4, 0, 3, 1]).await;
    let in_order = summary(&pool, S1_TRIP, "bus-01").await.unwrap();
    let shuffled = summary(&pool, S1_TRIP, "bus-02").await.unwrap();
    assert_eq!(shuffled, in_order);
    assert_eq!(
        in_order,
        Summary {
            first_recorded_at: minute(0),
            capacity: 136,
            seated: 54,
            raw_count: 122,
            out_of_range: false,
            flagged_counts: 2,
            count_events: 5,
            last_recorded_at: minute(10),
            last_sequence: 5,
        }
    );
}

#[sqlx::test]
async fn a_count_below_the_position_watermark_is_stored_and_counted(pool: PgPool) {
    load_network(&pool).await;
    let now = minute(7);
    send_position(&pool, "bus-01", 100, Some(S1_TRIP), minute(6), now).await;
    assert_eq!(
        send_count(&pool, "bus-01", 5, S1_TRIP, "hub", 12, 2, minute(5)).await,
        Outcome::Applied
    );
    assert_eq!(
        stored_counts(&pool).await,
        [("bus-01".into(), 5, S1_TRIP.into(), None)]
    );
    assert_eq!(
        summary(&pool, S1_TRIP, "bus-01").await.unwrap().raw_count,
        10
    );
}

#[sqlx::test]
async fn a_late_count_updates_an_ended_trip_without_reviving_it(pool: PgPool) {
    load_network(&pool).await;
    let now = minute(20);
    send_count(&pool, "bus-01", 1, S1_TRIP, "s1-a", 30, 0, minute(0)).await;
    stop(
        &pool,
        "bus-01",
        10,
        S1_TRIP,
        "s1-b",
        StopEventKind::Arrival,
        minute(11),
        now,
    )
    .await;
    assert_eq!(
        trip_row(&pool, S1_TRIP).await.unwrap().1.as_deref(),
        Some("last_stop")
    );
    assert_eq!(
        send_count(&pool, "bus-01", 5, S1_TRIP, "hub", 4, 9, minute(5)).await,
        Outcome::Applied
    );
    let after = summary(&pool, S1_TRIP, "bus-01").await.unwrap();
    assert_eq!(after.raw_count, 25);
    assert_eq!(after.count_events, 2);
    assert_eq!(after.last_recorded_at, minute(5));
    let (state, reason, _, _) = trip_row(&pool, S1_TRIP).await.unwrap();
    assert_eq!(
        (state.as_str(), reason.as_deref()),
        ("ended", Some("last_stop"))
    );
}

#[sqlx::test]
async fn two_instances_applying_counts_of_one_trip_and_bus_agree_with_a_recompute(pool: PgPool) {
    load_network(&pool).await;
    let other = restarted(&pool).await;
    let mut expected_raw = 0i64;
    for round in 0..10u64 {
        let (a, b) = (2 * round + 1, 2 * round + 2);
        let offset = i64::try_from(round).unwrap();
        let (first, second) = tokio::join!(
            send_count(&pool, "bus-01", a, S1_TRIP, "hub", 7, 2, minute(offset)),
            send_count(&other, "bus-01", b, S1_TRIP, "hub", 1, 3, minute(offset)),
        );
        assert_eq!((first, second), (Outcome::Applied, Outcome::Applied));
        expected_raw += (7 - 2) + (1 - 3);
        let stored = summary(&pool, S1_TRIP, "bus-01").await.unwrap();
        assert_eq!(stored.raw_count, expected_raw, "round {round}");
        assert_eq!(stored.count_events, i32::try_from(b).unwrap());
        // Ties on recorded_at are broken by sequence: the last is b.
        assert_eq!(stored.last_sequence, i64::try_from(b).unwrap());
        assert_eq!(stored.last_recorded_at, minute(offset));
    }
}
