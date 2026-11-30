//! NET-014, NET-033, R10, SC-005: expected instants from a service date and elapsed seconds.
//!
//! The rule is GTFS's (André's review of #89, 2026-11-30): the instant is local noon of the
//! service date minus 12 hours, plus the elapsed seconds. On every date the difference between two
//! instants of a trip is the difference of their elapsed times, so times along a trip never go
//! backwards across a clock change and durations stay usable.

mod common;

use axum::http::StatusCode;
use chrono::{DateTime, Duration, NaiveDate, Utc};
use common::{Api, network::bytes, state};
use core_api::network::{load::load, time::expected, validate::validate};
use sqlx::PgPool;

fn at(date: &str, hours: i32, minutes: i32) -> (String, String) {
    let date: NaiveDate = date.parse().unwrap();
    let (local, utc) = expected(date, hours * 3600 + minutes * 60);
    (local.to_rfc3339(), utc.to_rfc3339())
}

fn utc(date: &str, hours: i32, minutes: i32) -> DateTime<Utc> {
    expected(date.parse().unwrap(), hours * 3600 + minutes * 60).1
}

#[test]
fn a_time_after_midnight_is_on_the_next_calendar_date() {
    assert_eq!(at("2026-11-10", 24, 8).0, "2026-11-11T00:08:00+00:00");
}

#[test]
fn ordinary_dates_use_the_offset_of_the_season() {
    assert_eq!(at("2026-07-01", 8, 30).1, "2026-07-01T07:30:00+00:00");
    assert_eq!(at("2026-12-01", 8, 30).1, "2026-12-01T08:30:00+00:00");
}

/// André's example: on the spring-forward date, a departure at 01:55 from stop A and an arrival
/// at 02:05 at stop B are ten minutes apart, never −50 minutes.
#[test]
fn on_the_spring_change_date_a_departure_before_and_an_arrival_after_it_are_ten_minutes_apart() {
    let departure = utc("2026-03-29", 1, 55);
    let arrival = utc("2026-03-29", 2, 5);
    assert_eq!(arrival - departure, Duration::minutes(10));
    // Noon is 12:00 WEST (11:00Z), so the service day's counting starts at 23:00Z the day before.
    assert_eq!(at("2026-03-29", 1, 55).1, "2026-03-29T00:55:00+00:00");
    assert_eq!(at("2026-03-29", 2, 5).1, "2026-03-29T01:05:00+00:00");
    // Each local time is the real Lisbon clock at that instant.
    assert_eq!(at("2026-03-29", 1, 55).0, "2026-03-29T00:55:00+00:00");
    assert_eq!(at("2026-03-29", 2, 5).0, "2026-03-29T02:05:00+01:00");
}

/// On the autumn date the hour from 01:00 to 02:00 is not counted twice: each hour of timetable
/// time is one hour of real time.
#[test]
fn on_the_autumn_change_date_each_timetable_hour_is_one_real_hour() {
    let times = [(0, 30), (1, 30), (2, 30)].map(|(h, m)| utc("2026-10-25", h, m));
    assert_eq!(times[1] - times[0], Duration::hours(1));
    assert_eq!(times[2] - times[1], Duration::hours(1));
    // Noon is 12:00 WET (12:00Z), so counting starts at 00:00Z, which is 01:00 WEST.
    assert_eq!(at("2026-10-25", 0, 30).0, "2026-10-25T01:30:00+01:00");
    assert_eq!(at("2026-10-25", 1, 30).0, "2026-10-25T01:30:00+00:00");
    assert_eq!(at("2026-10-25", 2, 30).0, "2026-10-25T02:30:00+00:00");
}

/// A trip of the day before a change that runs past midnight counts from that day's noon, so its
/// times cross the change in real time: past 01:00 on the spring date they are an hour later on
/// the clock, and on the autumn date 01:20 is the first 01:20.
#[test]
fn a_trip_of_the_day_before_a_change_crosses_it_in_real_time() {
    assert_eq!(at("2026-03-28", 24, 55).1, "2026-03-29T00:55:00+00:00");
    assert_eq!(at("2026-03-28", 25, 55).0, "2026-03-29T02:55:00+01:00");
    assert_eq!(
        utc("2026-03-28", 25, 55) - utc("2026-03-28", 24, 55),
        Duration::hours(1)
    );
    let (local, utc) = at("2026-10-24", 25, 20);
    assert_eq!(local, "2026-10-25T01:20:00+01:00");
    assert_eq!(utc, "2026-10-25T00:20:00+00:00");
}

/// NET-014, NET-033: on every date around both changes, instants follow elapsed time exactly,
/// so no later time of a trip maps to an earlier instant.
#[test]
fn instants_never_go_backwards_and_keep_every_duration() {
    for date in [
        "2026-03-28",
        "2026-03-29",
        "2026-03-30",
        "2026-10-24",
        "2026-10-25",
        "2026-10-26",
        "2027-03-28",
        "2027-10-31",
    ] {
        let date: NaiveDate = date.parse().unwrap();
        let start = expected(date, 0).1;
        for elapsed in (0..=129_600).step_by(300) {
            assert_eq!(
                expected(date, elapsed).1 - start,
                Duration::seconds(i64::from(elapsed)),
                "{date} at {elapsed} s"
            );
        }
    }
}

/// 001b NET-032 still orders arrivals and departures on elapsed time, so a trip across the gap is
/// valid, and now its instants keep that order too.
#[test]
fn a_trip_across_the_spring_gap_is_valid_and_its_instants_keep_their_order() {
    let arrival = utc("2027-03-28", 1, 30);
    let departure = utc("2027-03-28", 2, 15);
    assert!(arrival < departure);

    let mut snapshot = common::network::mini_snapshot();
    let trip = &mut snapshot.timetables[0].trips[0];
    trip.times = vec![8_100, 8_400, 8_700];
    trip.arrivals = vec![Some(5_400), Some(8_400), Some(8_700)];
    assert_eq!(validate(&snapshot), vec![]);
}

/// André's regression test through the API: on 2026-03-29 (a Sunday), a trip leaving stop A at
/// 01:55 and reaching stop B at 02:05 gives a ten-minute duration by the 001b contract's formula,
/// `(B.arrival_at ?? B.expected_at) − A.expected_at`.
#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn the_answer_for_the_spring_change_date_gives_a_positive_duration(pool: PgPool) {
    let mut snapshot = common::network::mini_snapshot();
    let table = snapshot
        .timetables
        .iter_mut()
        .find(|t| t.id == "S1.sh.official")
        .unwrap();
    // The mini network's timetables start on 2026-09-10; this one must cover André's date.
    table.valid_from = Some("2026-01-01".parse().unwrap());
    let trip = &mut table.trips[0];
    trip.times = vec![7_200 - 300, 7_560, 8_100];
    trip.arrivals = vec![None, Some(7_500), Some(8_100)];
    let id = trip.id.clone();
    load(&pool, &bytes(&snapshot)).await.unwrap();

    let reply = Api::new(state(pool))
        .get(&format!("/api/v1/trips/{id}?date=2026-03-29"), &[])
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
    let stops = &reply.json["trip"]["stop_times"];
    let instant = |value: &serde_json::Value| {
        value
            .as_str()
            .unwrap()
            .parse::<DateTime<Utc>>()
            .expect("an RFC 3339 instant")
    };
    let a = instant(&stops[0]["expected_at"]);
    let b = instant(&stops[1]["arrival_at"]);
    assert_eq!(b - a, Duration::minutes(10));
    // Every later time of the trip is a later instant.
    let mut previous = a;
    for stop in stops.as_array().unwrap().iter().skip(1) {
        for field in ["arrival_at", "expected_at"] {
            if stop[field].is_string() {
                let next = instant(&stop[field]);
                assert!(next >= previous, "{field} of {stop} goes backwards");
                previous = next;
            }
        }
    }
}
