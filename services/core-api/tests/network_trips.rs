//! US3: schedules and planned trips (NET-017, NET-018, NET-020, NET-028, SC-005).

mod common;

use axum::http::StatusCode;
use common::{
    Api, Reply,
    network::{
        assert_contract, bytes, mini_snapshot, mini_without_timetables, set_times,
        with_extra_variant,
    },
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
    set_times(
        &mut snapshot.timetables[0].trips[0],
        vec![90_000, 90_300, 90_600],
    );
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

async fn one(api: &Api, id: &str, date: &str) -> TripAnswer {
    let reply = api
        .get(&format!("/api/v1/trips/{id}?date={date}"), &[])
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
    serde_json::from_value(reply.json).unwrap()
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_holiday_selects_the_sunday_table_on_the_stop_and_one_trip_routes(pool: PgPool) {
    let api = api_with(&pool, &mini_snapshot()).await;
    // 2026-12-08 is a Tuesday and a national holiday.
    let answer = trips(&api, "stop=hub&date=2026-12-08").await;
    assert_eq!(answer.day_type, DayType::SundayHoliday);
    assert_eq!(answer.trips.len(), 15);
    assert!(
        answer
            .trips
            .iter()
            .all(|t| t.planned_trip_id.contains(".sh."))
    );
    let sunday = one(&api, "S1-out.sh.1", "2026-12-08").await;
    assert_eq!(sunday.availability, Availability::Service);
    assert!(sunday.trip.is_some());
    let working = one(&api, "S1-out.wd.1", "2026-12-08").await;
    assert_eq!(working.day_type, DayType::SundayHoliday);
    assert_eq!(working.availability, Availability::NoService);
    assert!(working.trip.is_none());
}

/// NET-014, NET-017: a trip of Friday's table that departs after midnight stays on Friday.
#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_trip_after_midnight_belongs_to_the_previous_service_date_on_every_route(pool: PgPool) {
    let mut snapshot = mini_snapshot();
    set_times(
        &mut snapshot.timetables[0].trips[0],
        vec![87_000, 87_300, 87_600],
    );
    let api = api_with(&pool, &snapshot).await;
    let friday = "2026-11-13";
    let dated = "S1-out.wd.1@2026-11-13";

    let line = trips(&api, &format!("line=S1&date={friday}")).await;
    assert_eq!(line.day_type, DayType::WorkingDay);
    let late = line
        .trips
        .iter()
        .find(|t| t.planned_trip_id == "S1-out.wd.1")
        .unwrap();
    assert_eq!(late.dated_trip_id, dated);
    assert_eq!(
        late.stop_times[0].expected_local.to_rfc3339(),
        "2026-11-14T00:10:00+00:00"
    );

    let stop = trips(&api, &format!("stop=hub&date={friday}")).await;
    let late = stop.trips.last().unwrap();
    assert_eq!(late.planned_trip_id, "S1-out.wd.1");
    assert_eq!(late.dated_trip_id, dated);

    let single = one(&api, "S1-out.wd.1", friday).await;
    assert_eq!(single.service_date.to_string(), friday);
    assert_eq!(single.day_type, DayType::WorkingDay);
    assert_eq!(single.availability, Availability::Service);
    assert_eq!(single.trip.unwrap().dated_trip_id, dated);

    // On the calendar date it really departs, it is not a trip of that service date.
    let saturday = one(&api, "S1-out.wd.1", "2026-11-14").await;
    assert_eq!(saturday.availability, Availability::NoService);
    assert!(saturday.trip.is_none());
    let line = trips(&api, "line=S1&date=2026-11-14").await;
    assert!(
        line.trips
            .iter()
            .all(|t| t.planned_trip_id != "S1-out.wd.1")
    );
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn the_valid_from_date_itself_is_served_on_every_route(pool: PgPool) {
    let api = api_with(&pool, &mini_snapshot()).await;
    // 2026-09-10 is a Thursday.
    for query in ["line=S1&date=2026-09-10", "stop=hub&date=2026-09-10"] {
        let answer = trips(&api, query).await;
        assert_eq!(answer.availability, Availability::Service, "{query}");
        assert!(!answer.trips.is_empty(), "{query}");
    }
    let single = one(&api, "S1-out.wd.1", "2026-09-10").await;
    assert_eq!(single.availability, Availability::Service);
    assert!(single.trip.is_some());
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn before_valid_from_every_route_answers_no_timetable(pool: PgPool) {
    let api = api_with(&pool, &mini_snapshot()).await;
    for query in ["line=S1&date=2026-09-09", "stop=hub&date=2026-09-09"] {
        let answer = trips(&api, query).await;
        assert_eq!(answer.availability, Availability::NoTimetable, "{query}");
        assert!(
            answer.timetable.is_none() && answer.trips.is_empty(),
            "{query}"
        );
    }
    // 2026-09-05 is a Saturday: valid_from is checked before the trip's day type (NET-028).
    let single = one(&api, "S1-out.wd.1", "2026-09-05").await;
    assert_eq!(single.availability, Availability::NoTimetable);
    assert!(single.timetable.is_none() && single.trip.is_none());
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn before_any_load_the_trips_are_not_loaded(pool: PgPool) {
    let api = Api::new(state(pool));
    for path in [
        "/api/v1/trips?line=S1&date=2026-11-10",
        "/api/v1/trips?stop=hub&date=2026-11-10",
        "/api/v1/trips/S1-out.wd.1?date=2026-11-10",
    ] {
        assert_error(
            api.get(path, &[]).await,
            StatusCode::SERVICE_UNAVAILABLE,
            "network_not_loaded",
        );
    }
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

// 001b US1 (NET-029, NET-033, NET-034, NET-035, SC-011).

/// The mini snapshot with arrivals that differ from departures. On 2026-11-10 Lisbon is at UTC.
/// - `S1-out.wd.1`: no arrival at `s1-a`; at `hub`, arrival 08:10:00 and departure 08:11:30.
/// - `S1-out.wd.2`: at `hub`, arrival 23:59:40 and departure 00:00:20 the next day.
/// - `S2-out.wd.1`: reaches `hub` after `S1-out.wd.1` and leaves it before.
fn with_arrivals() -> Snapshot {
    let mut snapshot = mini_snapshot();
    let s1 = &mut snapshot.timetables[0].trips;
    s1[0].times = vec![28_800, 29_490, 30_000];
    s1[0].arrivals = vec![None, Some(29_400), Some(30_000)];
    s1[1].times = vec![32_400, 86_420, 86_500];
    s1[1].arrivals = vec![Some(32_400), Some(86_380), Some(86_500)];
    let s2 = &mut snapshot.timetables[3].trips;
    assert_eq!(s2[0].id, "S2-out.wd.1");
    s2[0].times = vec![29_000, 29_450, 29_700];
    s2[0].arrivals = vec![Some(29_000), Some(29_450), Some(29_700)];
    snapshot
}

fn rfc3339(time: Option<chrono::DateTime<chrono::FixedOffset>>) -> Option<String> {
    time.map(|t| t.to_rfc3339())
}

/// The stop time of `trip` at `stop` from the line, stop and single-trip routes.
async fn at_stop_on_every_route(
    api: &Api,
    trip: &str,
    stop: &str,
) -> Vec<contracts::network::StopTime> {
    let date = "2026-11-10";
    let by_line = trips(api, &format!("line=S1&date={date}")).await;
    let by_stop = trips(api, &format!("stop={stop}&date={date}")).await;
    let single = one(api, trip, date).await.trip.unwrap();
    [by_line.trips, by_stop.trips, vec![single]]
        .into_iter()
        .map(|list| {
            let found = list
                .into_iter()
                .find(|t| t.planned_trip_id == trip)
                .unwrap();
            found
                .stop_times
                .into_iter()
                .find(|s| s.stop_id == stop)
                .unwrap()
        })
        .collect()
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn an_arrival_before_its_departure_is_answered_on_every_route(pool: PgPool) {
    let api = api_with(&pool, &with_arrivals()).await;
    for stop in at_stop_on_every_route(&api, "S1-out.wd.1", "hub").await {
        assert_eq!(
            rfc3339(stop.arrival_local).as_deref(),
            Some("2026-11-10T08:10:00+00:00")
        );
        assert_eq!(
            stop.arrival_at.map(|t| t.to_rfc3339()).as_deref(),
            Some("2026-11-10T08:10:00+00:00")
        );
        assert_eq!(
            stop.expected_local.to_rfc3339(),
            "2026-11-10T08:11:30+00:00"
        );
    }
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn an_arrival_and_its_departure_may_fall_on_different_dates(pool: PgPool) {
    let api = api_with(&pool, &with_arrivals()).await;
    for stop in at_stop_on_every_route(&api, "S1-out.wd.2", "hub").await {
        assert_eq!(
            rfc3339(stop.arrival_local).as_deref(),
            Some("2026-11-10T23:59:40+00:00")
        );
        assert_eq!(
            stop.expected_local.to_rfc3339(),
            "2026-11-11T00:00:20+00:00"
        );
    }
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn an_unknown_arrival_is_null_in_both_fields_on_every_route(pool: PgPool) {
    let api = api_with(&pool, &with_arrivals()).await;
    for stop in at_stop_on_every_route(&api, "S1-out.wd.1", "s1-a").await {
        assert_eq!(stop.arrival_local, None);
        assert_eq!(stop.arrival_at, None);
        assert_eq!(
            stop.expected_local.to_rfc3339(),
            "2026-11-10T08:00:00+00:00"
        );
    }
    let reply = api
        .get("/api/v1/trips/S1-out.wd.1?date=2026-11-10", &[])
        .await;
    let first = &reply.json["trip"]["stop_times"][0];
    assert!(first["arrival_local"].is_null() && first["arrival_at"].is_null());
    assert!(first.as_object().unwrap().contains_key("arrival_local"));
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_stop_lists_trips_by_departure_not_by_arrival(pool: PgPool) {
    let api = api_with(&pool, &with_arrivals()).await;
    let answer = trips(&api, "stop=hub&date=2026-11-10").await;
    let ids: Vec<&str> = answer
        .trips
        .iter()
        .map(|t| t.planned_trip_id.as_str())
        .collect();
    let position = |id: &str| ids.iter().position(|x| *x == id).unwrap();
    // S1-out.wd.1 arrives first (08:10:00 against 08:10:50) and leaves last (08:11:30 against 08:10:50).
    assert!(position("S2-out.wd.1") < position("S1-out.wd.1"), "{ids:?}");
}

// 001b US3 (NET-037, SC-015): the duration rule of the contract, applied to real answers.

/// From stop `a` to a later stop `b` of the same trip: the arrival at `b`, or its departure when
/// the arrival is unknown, minus the departure at `a`, on the UTC fields.
fn duration(
    a: &contracts::network::StopTime,
    b: &contracts::network::StopTime,
) -> chrono::Duration {
    b.arrival_at.unwrap_or(b.expected_at) - a.expected_at
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_duration_runs_from_a_departure_to_a_later_arrival_of_the_same_trip(pool: PgPool) {
    let mut snapshot = mini_snapshot();
    let s1 = &mut snapshot.timetables[0].trips;
    // 07:20:00 from s1-a; hub reached 07:40:00 and left 07:41:00; s1-b reached 08:24:00, left 08:25:00.
    s1[0].times = vec![26_400, 27_660, 30_300];
    s1[0].arrivals = vec![Some(26_400), Some(27_600), Some(30_240)];
    s1[1].times = vec![30_000, 31_260, 33_900];
    s1[1].arrivals = vec![Some(30_000), Some(31_200), None];
    let api = api_with(&pool, &snapshot).await;
    let known = one(&api, "S1-out.wd.1", "2026-11-10").await.trip.unwrap();
    let stops = &known.stop_times;
    assert_eq!(duration(&stops[0], &stops[2]).num_minutes(), 64);
    assert_eq!(duration(&stops[0], &stops[1]).num_minutes(), 20);
    assert_eq!(duration(&stops[1], &stops[2]).num_minutes(), 43);
    let unknown = one(&api, "S1-out.wd.2", "2026-11-10").await.trip.unwrap();
    assert_eq!(unknown.stop_times[2].arrival_at, None);
    assert_eq!(
        duration(&unknown.stop_times[0], &unknown.stop_times[2]).num_minutes(),
        65
    );
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_duration_across_the_spring_change_is_measured_on_utc(pool: PgPool) {
    let mut snapshot = mini_snapshot();
    // 2027-03-28 is a Sunday: 00:50 from s1-a, s1-b reached at 01:10, which does not exist on the
    // clock. By the GTFS rule (NET-014) the service day counts from noon minus 12 hours, 23:00Z the
    // day before, so 01:10 is 00:10Z, shown as 00:10 WET, and the journey takes 20 minutes.
    let trip = &mut snapshot.timetables[2].trips[0];
    assert_eq!(trip.id, "S1-out.sh.1");
    trip.times = vec![3_000, 3_600, 4_300];
    trip.arrivals = vec![Some(3_000), Some(3_600), Some(4_200)];
    let api = api_with(&pool, &snapshot).await;
    let answer = one(&api, "S1-out.sh.1", "2027-03-28").await.trip.unwrap();
    let stops = &answer.stop_times;
    assert_eq!(
        rfc3339(stops[2].arrival_local).as_deref(),
        Some("2027-03-28T00:10:00+00:00")
    );
    assert_eq!(duration(&stops[0], &stops[2]).num_minutes(), 20);
}
