//! 004 T019: stop events matched to the schedule, stored with the scheduled time they were
//! compared with (LIV-003, LIV-004, LIV-005, LIV-008, LIV-009, LIV-018; quickstart 3, 4, 6, 7).

use crate::common;

use chrono::{DateTime, NaiveDate, Utc};
use common::{
    count,
    live::{run::*, *},
};
use contracts::telemetry::StopEventKind::{Arrival, Departure};
use core_api::{live::consumer::Outcome, network::time::expected};
use sqlx::PgPool;

type StoredEvent = (
    Option<i32>,
    Option<DateTime<Utc>>,
    Option<i32>,
    Option<String>,
);

/// `(stop_position, scheduled_at, delay_seconds, unmatched_reason)` of the stop events of a
/// dated trip, in processing order.
async fn events(pool: &PgPool, dated_trip_id: &str) -> Vec<StoredEvent> {
    sqlx::query_as(
        "SELECT stop_position, scheduled_at, delay_seconds, unmatched_reason
         FROM stop_events WHERE dated_trip_id = $1 ORDER BY created_at, sequence",
    )
    .bind(dated_trip_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[sqlx::test]
async fn a_late_and_an_early_departure_are_stored_with_their_scheduled_time(pool: PgPool) {
    load_network(&pool).await;
    let now = at("2026-11-16T08:10:00Z");
    stop(
        &pool,
        "bus-01",
        1,
        S1_TRIP,
        "s1-a",
        Departure,
        at("2026-11-16T08:03:20Z"),
        now,
    )
    .await;
    assert_eq!(
        events(&pool, S1_TRIP).await,
        vec![(Some(1), Some(at("2026-11-16T08:00:00Z")), Some(200), None)]
    );
    assert_eq!(trip_row(&pool, S1_TRIP).await.unwrap().3, Some(200));

    stop(
        &pool,
        "bus-02",
        1,
        S1_TRIP_2,
        "s1-a",
        Departure,
        at("2026-11-16T08:58:30Z"),
        now,
    )
    .await;
    assert_eq!(
        events(&pool, S1_TRIP_2).await[0].2,
        Some(-90),
        "early is negative"
    );
    assert_eq!(trip_row(&pool, S1_TRIP_2).await.unwrap().3, Some(-90));
}

#[sqlx::test]
async fn arrival_and_departure_at_one_stop_compare_with_the_same_time(pool: PgPool) {
    load_network(&pool).await;
    let now = at("2026-11-16T08:10:00Z");
    stop(
        &pool,
        "bus-01",
        1,
        S1_TRIP,
        "hub",
        Arrival,
        at("2026-11-16T08:04:00Z"),
        now,
    )
    .await;
    stop(
        &pool,
        "bus-01",
        2,
        S1_TRIP,
        "hub",
        Departure,
        at("2026-11-16T08:05:30Z"),
        now,
    )
    .await;
    let hub = Some(at("2026-11-16T08:05:00Z"));
    assert_eq!(
        events(&pool, S1_TRIP).await,
        vec![
            (Some(2), hub, Some(-60), None),
            (Some(2), hub, Some(30), None)
        ]
    );
}

#[sqlx::test]
async fn the_scheduled_instant_is_the_one_passengers_see_across_midnight_and_dst(pool: PgPool) {
    load_network(&pool).await;
    let night = insert_after_midnight_trip(&pool).await;
    let id = format!("{night}@{MONDAY}");
    stop(
        &pool,
        "bus-01",
        1,
        &id,
        "hub",
        Arrival,
        at("2026-11-17T00:01:00Z"),
        at("2026-11-17T00:02:00Z"),
    )
    .await;
    let monday = NaiveDate::from_ymd_opt(2026, 11, 16).unwrap();
    assert_eq!(
        events(&pool, &id).await,
        vec![(Some(2), Some(expected(monday, 86400).1), Some(60), None)]
    );
    assert_eq!(expected(monday, 86400).1, at("2026-11-17T00:00:00Z"));

    // Saturday before the clocks go back (WEST, UTC+1): 08:10 local is 07:10 UTC.
    let saturday = NaiveDate::from_ymd_opt(2026, 10, 24).unwrap();
    let id = "S1-out.sa.1@2026-10-24";
    stop(
        &pool,
        "bus-02",
        1,
        id,
        "s1-a",
        Departure,
        at("2026-10-24T07:12:00Z"),
        at("2026-10-24T07:13:00Z"),
    )
    .await;
    assert_eq!(
        events(&pool, id).await,
        vec![(Some(1), Some(expected(saturday, 29400).1), Some(120), None)]
    );
    assert_eq!(expected(saturday, 29400).1, at("2026-10-24T07:10:00Z"));
}

#[sqlx::test]
async fn a_schedule_edit_never_changes_stored_events(pool: PgPool) {
    load_network(&pool).await;
    let now = at("2026-11-16T08:10:00Z");
    stop(
        &pool,
        "bus-01",
        1,
        S1_TRIP,
        "s1-a",
        Departure,
        at("2026-11-16T08:03:20Z"),
        now,
    )
    .await;
    let before = events(&pool, S1_TRIP).await;
    shift_schedule(&pool, "S1-out.wd.1", 600).await;
    assert_eq!(events(&pool, S1_TRIP).await, before, "SC-004");
    // A later event compares with the schedule in effect when it is processed.
    stop(
        &pool,
        "bus-01",
        2,
        S1_TRIP,
        "hub",
        Arrival,
        at("2026-11-16T08:16:00Z"),
        now,
    )
    .await;
    assert_eq!(
        events(&pool, S1_TRIP).await[1],
        (Some(2), Some(at("2026-11-16T08:15:00Z")), Some(60), None)
    );
}

#[sqlx::test]
async fn out_of_order_events_are_each_stored_once_and_the_latest_recorded_sets_the_delay(
    pool: PgPool,
) {
    load_network(&pool).await;
    let now = at("2026-11-16T08:10:00Z");
    stop(
        &pool,
        "bus-01",
        5,
        S1_TRIP,
        "hub",
        Departure,
        at("2026-11-16T08:06:00Z"),
        now,
    )
    .await;
    stop(
        &pool,
        "bus-01",
        3,
        S1_TRIP,
        "s1-a",
        Departure,
        at("2026-11-16T08:02:00Z"),
        now,
    )
    .await;
    stop(
        &pool,
        "bus-01",
        3,
        S1_TRIP,
        "s1-a",
        Departure,
        at("2026-11-16T08:02:00Z"),
        now,
    )
    .await;
    assert_eq!(count(&pool, "SELECT count(*) FROM stop_events").await, 2);
    assert_eq!(
        trip_row(&pool, S1_TRIP).await.unwrap().3,
        Some(60),
        "08:06 at hub, not 08:02"
    );
}

#[sqlx::test]
async fn unmatched_events_are_history_without_a_delay_or_an_active_trip(pool: PgPool) {
    load_network(&pool).await;
    let derived = format!("{}@{MONDAY}", insert_derived_trip(&pool).await);
    retire_trip(&pool, "S1-out.wd.2").await;
    let now = at("2026-11-16T08:10:00Z");
    let t = at("2026-11-16T08:05:00Z");
    let cases = [
        ("ghost@2026-11-16", "hub", "unknown_trip"),
        (derived.as_str(), "hub", "inactive_timetable"),
        (S1_TRIP_2, "hub", "retired_trip"),
        ("S1-out.wd.1@2026-11-14", "hub", "no_service"),
        (S1_TRIP, "u1-a", "unknown_stop"),
    ];
    for (sequence, (trip, stop_id, reason)) in (1..).zip(cases) {
        assert_eq!(
            stop(&pool, "bus-01", sequence, trip, stop_id, Arrival, t, now).await,
            Outcome::Applied
        );
        assert_eq!(
            events(&pool, trip).await,
            vec![(None, None, None, Some(reason.to_owned()))],
            "{reason}"
        );
    }
    // The unknown stop named an active trip; it activated it but set no delay.
    assert_eq!(count(&pool, "SELECT count(*) FROM live_trips").await, 1);
    assert_eq!(trip_row(&pool, S1_TRIP).await.unwrap().3, None);
}

#[sqlx::test]
async fn a_repeated_stop_takes_the_lowest_free_position(pool: PgPool) {
    load_network(&pool).await;
    let id = format!("{}@{MONDAY}", insert_trip_visiting_hub_twice(&pool).await);
    let now = at("2026-11-16T11:30:00Z");
    stop(
        &pool,
        "bus-01",
        1,
        &id,
        "hub",
        Arrival,
        at("2026-11-16T11:05:00Z"),
        now,
    )
    .await;
    stop(
        &pool,
        "bus-01",
        2,
        &id,
        "hub",
        Arrival,
        at("2026-11-16T11:16:00Z"),
        now,
    )
    .await;
    stop(
        &pool,
        "bus-01",
        3,
        &id,
        "hub",
        Arrival,
        at("2026-11-16T11:17:00Z"),
        now,
    )
    .await;
    assert_eq!(
        events(&pool, &id).await,
        vec![
            (Some(2), Some(at("2026-11-16T11:05:00Z")), Some(0), None),
            (Some(4), Some(at("2026-11-16T11:15:00Z")), Some(60), None),
            (None, None, None, Some("stop_already_recorded".to_owned())),
        ]
    );
}

#[sqlx::test]
async fn an_active_trip_without_a_matched_event_has_an_unknown_delay(pool: PgPool) {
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
    let (state, _, _, delay) = trip_row(&pool, S1_TRIP).await.unwrap();
    assert_eq!((state.as_str(), delay), ("active", None));
}

#[sqlx::test]
async fn a_stop_event_below_the_position_watermark_is_still_processed(pool: PgPool) {
    load_network(&pool).await;
    let now = at("2026-11-16T08:10:00Z");
    send_position(
        &pool,
        "bus-01",
        10,
        Some(S1_TRIP),
        at("2026-11-16T08:06:00Z"),
        now,
    )
    .await;
    stop(
        &pool,
        "bus-01",
        4,
        S1_TRIP,
        "s1-a",
        Departure,
        at("2026-11-16T08:01:00Z"),
        now,
    )
    .await;
    assert_eq!(events(&pool, S1_TRIP).await.len(), 1);
    assert_eq!(trip_row(&pool, S1_TRIP).await.unwrap().3, Some(60));
}

/// André's review of #66 (2026-11-30), with #89's arrivals: an Arrival event is compared with the
/// stop's arrival time, and with its departure only when the arrival is unknown. At `hub` the bus
/// arrives at 08:24 and leaves at 08:25, both on time.
#[sqlx::test]
async fn an_arrival_is_compared_with_the_arrival_time_and_falls_back_to_the_departure(
    pool: PgPool,
) {
    let mut snapshot = common::network::mini_snapshot();
    let trip = &mut snapshot.timetables[0].trips[0];
    assert_eq!(trip.id, "S1-out.wd.1");
    trip.times = vec![30_000, 30_300, 30_600];
    trip.arrivals = vec![Some(30_000), Some(30_240), None];
    core_api::network::load::load(&pool, &common::network::bytes(&snapshot))
        .await
        .unwrap();
    let now = at("2026-11-16T08:40:00Z");
    for (sequence, stop_id, kind, recorded) in [
        (1, "s1-a", Departure, "2026-11-16T08:20:00Z"),
        (2, "hub", Arrival, "2026-11-16T08:24:00Z"),
        (3, "hub", Departure, "2026-11-16T08:25:00Z"),
        (4, "s1-b", Arrival, "2026-11-16T08:30:30Z"),
    ] {
        stop(
            &pool,
            "bus-01",
            sequence,
            S1_TRIP,
            stop_id,
            kind,
            at(recorded),
            now,
        )
        .await;
    }
    assert_eq!(
        events(&pool, S1_TRIP).await,
        [
            (Some(1), Some(at("2026-11-16T08:20:00Z")), Some(0), None),
            (Some(2), Some(at("2026-11-16T08:24:00Z")), Some(0), None),
            (Some(2), Some(at("2026-11-16T08:25:00Z")), Some(0), None),
            // No arrival is known at s1-b, so the arrival is compared with the departure.
            (Some(3), Some(at("2026-11-16T08:30:00Z")), Some(30), None),
        ]
    );
}
