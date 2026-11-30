//! NET-021, SC-006: trips across snapshots.

mod common;

use axum::http::StatusCode;
use common::{
    Api, count,
    network::{bytes, mini_snapshot, set_times},
    state,
};
use contracts::network::{Availability, TripsAnswer};
use core_api::network::load::load;
use sqlx::PgPool;

async fn trips(api: &Api, query: &str) -> TripsAnswer {
    serde_json::from_value(api.get(&format!("/api/v1/trips?{query}"), &[]).await.json).unwrap()
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_removed_trip_is_retired_with_its_row_and_times_kept(pool: PgPool) {
    load(&pool, &bytes(&mini_snapshot())).await.unwrap();
    let mut next = mini_snapshot();
    next.timetables[0].trips.remove(0);
    load(&pool, &bytes(&next)).await.unwrap();
    let api = Api::new(state(pool.clone()));

    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM stop_times WHERE planned_trip_id = 'S1-out.wd.1'"
        )
        .await,
        3
    );
    let answer = trips(&api, "line=S1&date=2026-11-10").await;
    assert!(
        answer
            .trips
            .iter()
            .all(|t| t.planned_trip_id != "S1-out.wd.1")
    );
    let reply = api
        .get("/api/v1/trips/S1-out.wd.1?date=2026-11-10", &[])
        .await;
    assert_eq!(reply.status, StatusCode::GONE);
    assert_eq!(reply.json["error"], "trip_out_of_service");
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_removed_trip_is_not_listed_at_a_stop(pool: PgPool) {
    load(&pool, &bytes(&mini_snapshot())).await.unwrap();
    let mut next = mini_snapshot();
    next.timetables[0].trips.remove(0);
    load(&pool, &bytes(&next)).await.unwrap();
    let answer = trips(&Api::new(state(pool.clone())), "stop=hub&date=2026-11-10").await;
    assert_eq!(answer.trips.len(), 14);
    assert!(
        answer
            .trips
            .iter()
            .all(|t| t.planned_trip_id != "S1-out.wd.1")
    );
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_trip_with_only_its_times_changed_keeps_its_id(pool: PgPool) {
    load(&pool, &bytes(&mini_snapshot())).await.unwrap();
    let mut next = mini_snapshot();
    set_times(
        &mut next.timetables[0].trips[0],
        vec![28_860, 29_160, 29_460],
    );
    load(&pool, &bytes(&next)).await.unwrap();
    let api = Api::new(state(pool.clone()));
    let answer = trips(&api, "line=S1&date=2026-11-10").await;
    let trip = answer
        .trips
        .iter()
        .find(|t| t.planned_trip_id == "S1-out.wd.1")
        .unwrap();
    assert_eq!(
        trip.stop_times[0].expected_local.to_rfc3339(),
        "2026-11-10T08:01:00+00:00"
    );
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_timetable_with_no_in_service_trip_counts_as_none(pool: PgPool) {
    load(&pool, &bytes(&mini_snapshot())).await.unwrap();
    let mut next = mini_snapshot();
    next.timetables.retain(|t| t.id != "S1.wd.official");
    load(&pool, &bytes(&next)).await.unwrap();
    let api = Api::new(state(pool.clone()));
    assert_eq!(
        trips(&api, "line=S1&date=2026-11-10").await.availability,
        Availability::NoTimetable
    );
}

/// 001b NET-040: a change limited to arrivals keeps the trip's id and replaces its arrivals.
#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_trip_with_only_its_arrivals_changed_keeps_its_id(pool: PgPool) {
    load(&pool, &bytes(&mini_snapshot())).await.unwrap();
    let mut next = mini_snapshot();
    next.timetables[0].trips[0].arrivals = vec![Some(28_780), Some(29_080), Some(29_380)];
    load(&pool, &bytes(&next)).await.unwrap();
    let api = Api::new(state(pool.clone()));
    let answer = trips(&api, "line=S1&date=2026-11-10").await;
    let trip = answer
        .trips
        .iter()
        .find(|t| t.planned_trip_id == "S1-out.wd.1")
        .unwrap();
    assert_eq!(
        trip.stop_times[0]
            .arrival_local
            .map(|t| t.to_rfc3339())
            .as_deref(),
        Some("2026-11-10T07:59:40+00:00")
    );
    assert_eq!(
        trip.stop_times[0].expected_local.to_rfc3339(),
        "2026-11-10T08:00:00+00:00"
    );
}
