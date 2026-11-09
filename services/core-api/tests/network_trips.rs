//! US3: schedules and planned trips (NET-017, NET-018, NET-020, NET-028, SC-005).

mod common;

use axum::http::StatusCode;
use common::{
    Api, Reply,
    network::{assert_contract, bytes, mini_snapshot, mini_without_timetables, with_extra_variant},
    state,
};
use contracts::network::{Availability, DayType, TripAnswer, TripsAnswer};
use core_api::network::{load::load, snapshot::Snapshot};
use sqlx::PgPool;

async fn api_with(pool: &PgPool, snapshot: &Snapshot) -> Api {
    load(pool, &bytes(snapshot)).await.unwrap();
    Api::new(state(pool.clone()))
}

async fn trips(api: &Api, query: &str) -> TripsAnswer {
    let reply = api.get(&format!("/api/v1/trips?{query}"), &[]).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
    assert_contract::<TripsAnswer>(&reply.json);
    serde_json::from_value(reply.json).unwrap()
}

fn assert_error(reply: Reply, status: StatusCode, error: &str) {
    assert_eq!(reply.status, status, "{}", reply.json);
    assert_eq!(reply.json["error"], error);
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn each_day_type_returns_only_its_trips(pool: PgPool) {
    let api = api_with(&pool, &mini_snapshot()).await;
    for (date, day_type, code) in [
        ("2026-11-10", DayType::WorkingDay, ".wd."),
        ("2026-11-14", DayType::Saturday, ".sa."),
        ("2026-11-15", DayType::SundayHoliday, ".sh."),
        ("2026-12-08", DayType::SundayHoliday, ".sh."),
        ("2027-05-01", DayType::SundayHoliday, ".sh."),
    ] {
        let answer = trips(&api, &format!("line=S1&date={date}")).await;
        assert_eq!(answer.day_type, day_type, "{date}");
        assert_eq!(answer.availability, Availability::Service);
        assert_eq!(answer.trips.len(), 3);
        assert!(
            answer
                .trips
                .iter()
                .all(|t| t.planned_trip_id.contains(code))
        );
    }
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_line_lists_trips_by_first_departure_with_every_stop(pool: PgPool) {
    let api = api_with(&pool, &mini_snapshot()).await;
    let answer = trips(&api, "line=S1&date=2026-11-10").await;
    let ids: Vec<&str> = answer
        .trips
        .iter()
        .map(|t| t.planned_trip_id.as_str())
        .collect();
    assert_eq!(ids, ["S1-out.wd.1", "S1-out.wd.2", "S1-in.wd.3"]);
    let first = &answer.trips[0];
    assert_eq!(first.dated_trip_id, "S1-out.wd.1@2026-11-10");
    assert_eq!(first.stop_times.len(), 3);
    assert_eq!(first.stop_times[0].stop_id, "s1-a");
    assert_eq!(first.stop_times[0].name, "Stop s1-a");
    assert_eq!(
        first.stop_times[0].expected_local.to_rfc3339(),
        "2026-11-10T08:00:00+00:00"
    );
    assert_eq!(
        answer.timetable.unwrap().valid_from.to_string(),
        "2026-09-10"
    );
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_stop_lists_trips_by_elapsed_time_with_after_midnight_trips_last(pool: PgPool) {
    let mut snapshot = mini_snapshot();
    snapshot.timetables[0].trips[0].times = vec![90_000, 90_300, 90_600];
    let api = api_with(&pool, &snapshot).await;
    let answer = trips(&api, "stop=hub&date=2026-11-10").await;
    assert_eq!(answer.trips.len(), 15);
    assert!(answer.trips.iter().all(|t| t.stop_times.len() == 1));
    let last = answer.trips.last().unwrap();
    assert_eq!(last.planned_trip_id, "S1-out.wd.1");
    assert_eq!(
        last.stop_times[0].expected_local.date_naive().to_string(),
        "2026-11-11"
    );
    assert_eq!(answer.trips[0].planned_trip_id, "S2-out.wd.1");
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn invalid_requests_are_refused(pool: PgPool) {
    let api = api_with(&pool, &mini_snapshot()).await;
    for query in [
        "line=S1",
        "line=S1&date=2026-02-30",
        "line=S1&date=tomorrow",
    ] {
        assert_error(
            api.get(&format!("/api/v1/trips?{query}"), &[]).await,
            StatusCode::BAD_REQUEST,
            "invalid_date",
        );
    }
    for query in ["date=2026-11-10", "line=S1&stop=hub&date=2026-11-10"] {
        assert_error(
            api.get(&format!("/api/v1/trips?{query}"), &[]).await,
            StatusCode::BAD_REQUEST,
            "invalid_query",
        );
    }
    assert_error(
        api.get("/api/v1/trips/S1-out.wd.1", &[]).await,
        StatusCode::BAD_REQUEST,
        "invalid_date",
    );
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn unknown_items_do_not_exist(pool: PgPool) {
    let api = api_with(&pool, &mini_snapshot()).await;
    for path in [
        "/api/v1/trips?line=X9&date=2026-11-10",
        "/api/v1/trips?stop=nowhere&date=2026-11-10",
        "/api/v1/trips/nowhere?date=2026-11-10",
    ] {
        assert_error(api.get(path, &[]).await, StatusCode::NOT_FOUND, "not_found");
    }
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_line_with_no_timetable_has_none_available(pool: PgPool) {
    let api = api_with(&pool, &mini_without_timetables()).await;
    let answer = trips(&api, "line=S1&date=2026-11-10").await;
    assert_eq!(answer.availability, Availability::NoTimetable);
    assert!(answer.timetable.is_none() && answer.trips.is_empty());
    let answer = trips(&api, "stop=hub&date=2026-11-10").await;
    assert_eq!(answer.availability, Availability::NoTimetable);
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_date_before_valid_from_has_no_timetable_and_a_later_date_is_answered(pool: PgPool) {
    let api = api_with(&pool, &mini_snapshot()).await;
    let answer = trips(&api, "line=S1&date=2026-09-09").await;
    assert_eq!(answer.availability, Availability::NoTimetable);
    assert!(answer.trips.is_empty());
    let answer = trips(&api, "line=S1&date=2031-01-07").await;
    assert_eq!(answer.availability, Availability::Service);
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_stop_with_no_trips_that_day_has_no_service(pool: PgPool) {
    let extra = with_extra_variant();
    let mut snapshot = mini_snapshot();
    snapshot.stops.push(extra.stops.last().unwrap().clone());
    snapshot
        .variants
        .push(extra.variants.last().unwrap().clone());
    let api = api_with(&pool, &snapshot).await;
    let answer = trips(&api, "stop=extra&date=2026-11-10").await;
    assert_eq!(answer.availability, Availability::NoService);
    assert!(answer.timetable.is_some() && answer.trips.is_empty());
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_stop_uses_the_earliest_valid_from_of_its_lines(pool: PgPool) {
    let mut snapshot = mini_snapshot();
    for table in snapshot.timetables.iter_mut().filter(|t| t.line_id != "S1") {
        table.valid_from = Some("2027-01-01".parse().unwrap());
    }
    let api = api_with(&pool, &snapshot).await;
    let answer = trips(&api, "stop=hub&date=2026-11-10").await;
    assert_eq!(
        answer.timetable.unwrap().valid_from.to_string(),
        "2026-09-10"
    );
    assert!(answer.trips.iter().all(|t| t.line_id == "S1"));
    assert_eq!(answer.trips.len(), 3);
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn one_trip_is_answered_for_its_day_type(pool: PgPool) {
    let api = api_with(&pool, &mini_snapshot()).await;
    let reply = api
        .get("/api/v1/trips/S1-out.wd.1?date=2026-11-10", &[])
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_contract::<TripAnswer>(&reply.json);
    let answer: TripAnswer = serde_json::from_value(reply.json).unwrap();
    assert_eq!(answer.availability, Availability::Service);
    let trip = answer.trip.unwrap();
    let stops: Vec<&str> = trip.stop_times.iter().map(|s| s.stop_id.as_str()).collect();
    assert_eq!(stops, ["s1-a", "hub", "s1-b"]);

    let other: TripAnswer = serde_json::from_value(
        api.get("/api/v1/trips/S1-out.wd.1?date=2026-11-14", &[])
            .await
            .json,
    )
    .unwrap();
    assert_eq!(other.availability, Availability::NoService);
    assert!(other.trip.is_none());

    let early: TripAnswer = serde_json::from_value(
        api.get("/api/v1/trips/S1-out.wd.1?date=2026-09-09", &[])
            .await
            .json,
    )
    .unwrap();
    assert_eq!(early.availability, Availability::NoTimetable);
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn an_answer_during_a_load_is_entirely_old_or_entirely_new(pool: PgPool) {
    let mut other = mini_snapshot();
    for table in &mut other.timetables {
        for trip in &mut table.trips {
            for time in &mut trip.times {
                *time += 60;
            }
        }
    }
    let path = "/api/v1/trips?stop=hub&date=2026-11-10";
    let new = {
        let api = api_with(&pool, &other).await;
        api.get(path, &[]).await.json
    };
    let api = api_with(&pool, &mini_snapshot()).await;
    let old = api.get(path, &[]).await.json;
    assert_ne!(old, new);
    let (a, b) = (bytes(&mini_snapshot()), bytes(&other));
    let writer = {
        let pool = pool.clone();
        tokio::spawn(async move {
            for round in 0..20 {
                load(&pool, if round % 2 == 0 { &b } else { &a })
                    .await
                    .unwrap();
            }
        })
    };
    while !writer.is_finished() {
        let answer = api.get(path, &[]).await.json;
        assert!(answer == old || answer == new, "mixed answer");
    }
    writer.await.unwrap();
}
