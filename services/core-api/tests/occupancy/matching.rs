//! 012 T015: matching a count to a dated trip and stop with 004's rules (quickstart 5, OCC-006,
//! research R4).

use crate::common;

use chrono::NaiveDate;
use common::{
    count,
    live::{occupancy::*, *},
};
use core_api::live::consumer::Outcome;
use sqlx::PgPool;

/// `(planned_trip_id, service_date, unmatched_reason)` of the count of `vehicle`.
async fn stored(
    pool: &PgPool,
    vehicle: &str,
) -> (Option<String>, Option<NaiveDate>, Option<String>) {
    sqlx::query_as(
        "SELECT planned_trip_id, service_date, unmatched_reason FROM passenger_counts
         WHERE vehicle_id = $1",
    )
    .bind(vehicle)
    .fetch_one(pool)
    .await
    .unwrap()
}

fn date(text: &str) -> Option<NaiveDate> {
    Some(text.parse().unwrap())
}

#[sqlx::test]
async fn counts_that_match_no_trip_or_stop_are_stored_with_their_reason(pool: PgPool) {
    load_network(&pool).await;
    let derived = insert_derived_trip(&pool).await;
    let derived_trip = format!("{derived}@{MONDAY}");
    retire_trip(&pool, "S1-out.wd.2").await;
    let recorded = at("2026-11-16T08:05:00Z");
    let cases = [
        ("bus-01", "S9-out.wd.1@2026-11-16", "hub", "unknown_trip"),
        ("bus-02", derived_trip.as_str(), "hub", "inactive_timetable"),
        ("bus-03", S1_TRIP_2, "hub", "retired_trip"),
        // 2026-11-15 is a Sunday: the working-day trip does not run.
        ("bus-04", "S1-out.wd.1@2026-11-15", "hub", "no_service"),
        ("bus-05", S1_TRIP, "nowhere", "unknown_stop"),
        ("bus-06", "", "hub", "unknown_trip"),
    ];
    for (vehicle, trip, stop, _) in cases {
        assert_eq!(
            send_count(&pool, vehicle, 1, trip, stop, 9, 0, recorded).await,
            Outcome::Applied,
            "{vehicle}"
        );
    }
    for (vehicle, _, _, reason) in cases {
        assert_eq!(
            stored(&pool, vehicle).await.2.as_deref(),
            Some(reason),
            "{vehicle}"
        );
    }
    // The ids that parse keep their planned trip and date; the empty one keeps neither.
    assert_eq!(
        stored(&pool, "bus-04").await,
        (
            Some("S1-out.wd.1".into()),
            date("2026-11-15"),
            Some("no_service".into())
        )
    );
    assert_eq!(
        stored(&pool, "bus-06").await,
        (None, None, Some("unknown_trip".into()))
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM passenger_counts").await,
        6
    );
    assert_eq!(occupancy_dump(&pool).await, Vec::<String>::new());
}

#[sqlx::test]
async fn an_after_midnight_count_is_matched_to_its_own_service_date(pool: PgPool) {
    load_network(&pool).await;
    let planned = insert_after_midnight_trip(&pool).await;
    let trip = format!("{planned}@{MONDAY}");
    // s1-b is at 24:05 of the Monday service date, 00:05 UTC on Tuesday.
    assert_eq!(
        send_count(
            &pool,
            "bus-01",
            1,
            &trip,
            "s1-b",
            3,
            0,
            at("2026-11-17T00:05:00Z")
        )
        .await,
        Outcome::Applied
    );
    assert_eq!(
        stored(&pool, "bus-01").await,
        (Some(planned.into()), date(MONDAY), None)
    );
    assert_eq!(summary(&pool, &trip, "bus-01").await.unwrap().raw_count, 3);
}

#[sqlx::test]
async fn a_count_before_the_trip_is_active_is_matched_and_stored(pool: PgPool) {
    load_network(&pool).await;
    assert_eq!(
        send_count(
            &pool,
            "bus-01",
            1,
            S1_TRIP,
            "s1-a",
            6,
            0,
            at("2026-11-16T07:58:00Z")
        )
        .await,
        Outcome::Applied
    );
    assert!(trip_row(&pool, S1_TRIP).await.is_none());
    assert_eq!(stored(&pool, "bus-01").await.2, None);
    assert_eq!(
        summary(&pool, S1_TRIP, "bus-01").await.unwrap().raw_count,
        6
    );
    // Counts take no part in activity (LIV-019): the trip is still not active.
    assert!(trip_row(&pool, S1_TRIP).await.is_none());
}
