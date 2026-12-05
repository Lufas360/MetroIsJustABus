//! 004 T020: when a dated trip is active (LIV-019, research R5, data-model "State transitions"
//! and `vehicle_live`; quickstart 8).

use crate::common;

use common::{
    count,
    live::{run::*, *},
};
use contracts::telemetry::{
    StopEventKind::{Arrival, Departure},
    VehicleStatus,
};
use core_api::live::{consumer::handle_operational_at, lifecycle::sweep};
use sqlx::PgPool;

fn state(row: Option<(String, Option<String>, String, Option<i32>)>) -> (String, Option<String>) {
    let (state, reason, _, _) = row.expect("the trip became active");
    (state, reason)
}

fn active() -> (String, Option<String>) {
    ("active".into(), None)
}

fn ended(reason: &str) -> (String, Option<String>) {
    ("ended".into(), Some(reason.into()))
}

#[sqlx::test]
async fn the_first_matching_position_or_stop_event_activates_a_trip(pool: PgPool) {
    load_network(&pool).await;
    let now = at("2026-11-16T08:01:00Z");
    send_position(
        &pool,
        "bus-01",
        1,
        Some(S1_TRIP),
        at("2026-11-16T08:00:30Z"),
        now,
    )
    .await;
    assert_eq!(state(trip_row(&pool, S1_TRIP).await), active());
    stop(
        &pool,
        "bus-02",
        1,
        S1_TRIP_2,
        "s1-a",
        Departure,
        at("2026-11-16T09:00:20Z"),
        at("2026-11-16T09:01:00Z"),
    )
    .await;
    assert_eq!(
        trip_row(&pool, S1_TRIP_2).await.unwrap(),
        ("active".into(), None, "bus-02".into(), Some(20))
    );
    send_position(
        &pool,
        "bus-03",
        1,
        Some("ghost@2026-11-16"),
        at("2026-11-16T08:00:30Z"),
        now,
    )
    .await;
    assert_eq!(
        trip_row(&pool, "ghost@2026-11-16").await,
        None,
        "unmatched trips never activate"
    );
}

#[sqlx::test]
async fn an_event_at_the_last_stop_ends_the_trip_and_later_events_are_history(pool: PgPool) {
    load_network(&pool).await;
    let now = at("2026-11-16T08:20:00Z");
    stop(
        &pool,
        "bus-01",
        1,
        S1_TRIP,
        "s1-b",
        Arrival,
        at("2026-11-16T08:11:00Z"),
        now,
    )
    .await;
    assert_eq!(state(trip_row(&pool, S1_TRIP).await), ended("last_stop"));
    stop(
        &pool,
        "bus-01",
        2,
        S1_TRIP,
        "s1-b",
        Departure,
        at("2026-11-16T08:12:00Z"),
        now,
    )
    .await;
    stop(
        &pool,
        "bus-02",
        1,
        S1_TRIP,
        "hub",
        Departure,
        at("2026-11-16T08:13:00Z"),
        now,
    )
    .await;
    assert_eq!(
        trip_row(&pool, S1_TRIP).await.unwrap(),
        (
            "ended".into(),
            Some("last_stop".into()),
            "bus-01".into(),
            Some(60)
        )
    );
    assert_eq!(count(&pool, "SELECT count(*) FROM stop_events").await, 3);
}

#[sqlx::test]
async fn the_current_vehicle_moving_on_ends_the_trip(pool: PgPool) {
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
        at("2026-11-16T08:05:00Z"),
        now,
    )
    .await;
    assert_eq!(
        state(trip_row(&pool, S1_TRIP).await),
        ended("vehicle_moved_on")
    );
    assert_eq!(state(trip_row(&pool, S1_TRIP_2).await), active());
    send_position(&pool, "bus-01", 3, None, at("2026-11-16T08:06:00Z"), now).await;
    assert_eq!(
        state(trip_row(&pool, S1_TRIP_2).await),
        ended("vehicle_moved_on")
    );
    assert_eq!(current_trip(&pool, "bus-01").await, (None, Some(3), true));

    // A late stop event naming the first trip (lower sequence) changes neither the vehicle's
    // current trip nor the ended trip; it is history.
    stop(
        &pool,
        "bus-01",
        1,
        S1_TRIP,
        "s1-a",
        Departure,
        at("2026-11-16T08:00:10Z"),
        now,
    )
    .await;
    assert_eq!(current_trip(&pool, "bus-01").await, (None, Some(3), true));
    assert_eq!(
        state(trip_row(&pool, S1_TRIP).await),
        ended("vehicle_moved_on")
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM stop_events WHERE unmatched_reason IS NULL"
        )
        .await,
        1
    );
}

#[sqlx::test]
async fn thirty_minutes_without_telemetry_end_a_trip_and_new_telemetry_revives_it(pool: PgPool) {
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
    sweep(&pool, at("2026-11-16T08:30:00Z")).await.unwrap();
    assert_eq!(
        state(trip_row(&pool, S1_TRIP).await),
        active(),
        "exactly 30 min is not silence"
    );
    sweep(&pool, at("2026-11-16T08:30:01Z")).await.unwrap();
    assert_eq!(state(trip_row(&pool, S1_TRIP).await), ended("silence"));

    // An old message from a backlog is history only.
    let late = at("2026-11-16T09:00:00Z");
    stop(
        &pool,
        "bus-01",
        2,
        S1_TRIP,
        "s1-a",
        Departure,
        at("2026-11-16T08:00:30Z"),
        late,
    )
    .await;
    assert_eq!(state(trip_row(&pool, S1_TRIP).await), ended("silence"));
    // New telemetry from the same bus revives it.
    send_position(
        &pool,
        "bus-01",
        3,
        Some(S1_TRIP),
        at("2026-11-16T08:59:50Z"),
        late,
    )
    .await;
    assert_eq!(state(trip_row(&pool, S1_TRIP).await), active());
}

#[sqlx::test]
async fn two_concurrent_writers_on_one_trip_serialise(pool: PgPool) {
    load_network(&pool).await;
    let now = at("2026-11-16T08:10:00Z");
    for round in 0..10u64 {
        // DELETE, not TRUNCATE: 012's passenger_counts references telemetry_inbox (see inbox.rs).
        sqlx::raw_sql(
            "DELETE FROM trip_delay_log; DELETE FROM stop_events; DELETE FROM telemetry_inbox;
             DELETE FROM live_trips; DELETE FROM vehicle_live;",
        )
        .execute(&pool)
        .await
        .unwrap();
        let (a, b) = tokio::join!(
            stop(
                &pool,
                "bus-01",
                1 + round,
                S1_TRIP,
                "s1-a",
                Departure,
                at("2026-11-16T08:01:00Z"),
                now
            ),
            stop(
                &pool,
                "bus-02",
                1 + round,
                S1_TRIP,
                "hub",
                Departure,
                at("2026-11-16T08:07:00Z"),
                now
            )
        );
        let _ = (a, b);
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM stop_events WHERE unmatched_reason IS NULL"
            )
            .await,
            2
        );
        assert_eq!(
            trip_row(&pool, S1_TRIP).await.unwrap().3,
            Some(120),
            "08:07 at hub is the latest"
        );
    }
}

#[sqlx::test]
async fn the_current_trip_follows_the_highest_sequence_that_names_a_trip(pool: PgPool) {
    load_network(&pool).await;
    let now = at("2026-11-16T08:10:00Z");
    send_position(
        &pool,
        "bus-01",
        5,
        Some(S1_TRIP),
        at("2026-11-16T08:00:00Z"),
        now,
    )
    .await;
    assert_eq!(
        current_trip(&pool, "bus-01").await,
        (Some(S1_TRIP.into()), Some(5), true)
    );

    let bytes = status(
        "bus-01",
        6,
        VehicleStatus::Breakdown,
        at("2026-11-16T08:01:00Z"),
    );
    handle_operational_at(&pool, ACTIVE, &bytes, now)
        .await
        .unwrap();
    assert_eq!(
        current_trip(&pool, "bus-01").await,
        (Some(S1_TRIP.into()), Some(5), true),
        "status"
    );

    stop(
        &pool,
        "bus-01",
        4,
        S1_TRIP_2,
        "s1-a",
        Departure,
        at("2026-11-16T08:00:30Z"),
        now,
    )
    .await;
    assert_eq!(
        current_trip(&pool, "bus-01").await.0.as_deref(),
        Some(S1_TRIP),
        "lower sequence"
    );

    // A trip outside the active timetable still becomes the current trip and ends the previous
    // one, because this bus is its current vehicle (owner, 2026-11-13).
    send_position(
        &pool,
        "bus-01",
        7,
        Some("ghost@2026-11-16"),
        at("2026-11-16T08:02:00Z"),
        now,
    )
    .await;
    assert_eq!(
        current_trip(&pool, "bus-01").await,
        (Some("ghost@2026-11-16".into()), Some(7), false)
    );
    assert_eq!(
        state(trip_row(&pool, S1_TRIP).await),
        ended("vehicle_moved_on")
    );

    send_position(&pool, "bus-01", 8, None, at("2026-11-16T08:03:00Z"), now).await;
    assert_eq!(current_trip(&pool, "bus-01").await, (None, Some(8), true));
}

/// The reactivation window is exactly 30 minutes (LIV-019, research R5): a message recorded
/// 30 min ago revives a trip ended by silence, one recorded 30 min and 1 s ago does not.
#[sqlx::test]
async fn the_reactivation_window_ends_at_exactly_thirty_minutes(pool: PgPool) {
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
    sweep(&pool, at("2026-11-16T08:31:00Z")).await.unwrap();
    assert_eq!(state(trip_row(&pool, S1_TRIP).await), ended("silence"));

    let now = at("2026-11-16T09:00:00Z");
    send_position(
        &pool,
        "bus-01",
        2,
        Some(S1_TRIP),
        at("2026-11-16T08:29:59Z"),
        now,
    )
    .await;
    assert_eq!(
        state(trip_row(&pool, S1_TRIP).await),
        ended("silence"),
        "30 min 1 s ago"
    );
    send_position(
        &pool,
        "bus-01",
        3,
        Some(S1_TRIP),
        at("2026-11-16T08:30:00Z"),
        now,
    )
    .await;
    assert_eq!(
        state(trip_row(&pool, S1_TRIP).await),
        active(),
        "exactly 30 min ago"
    );
}
