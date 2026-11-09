//! NET-014, R10, SC-005: expected instants from a service date and elapsed seconds.

use chrono::NaiveDate;
use core_api::network::time::expected;

fn at(date: &str, hours: i32, minutes: i32) -> (String, String) {
    let date: NaiveDate = date.parse().unwrap();
    let (local, utc) = expected(date, hours * 3600 + minutes * 60);
    (local.to_rfc3339(), utc.to_rfc3339())
}

#[test]
fn a_time_after_midnight_is_on_the_next_calendar_date() {
    assert_eq!(at("2026-11-10", 24, 8).0, "2026-11-11T00:08:00+00:00");
}

#[test]
fn a_time_that_does_not_exist_moves_forward_by_the_gap() {
    let (local, utc) = at("2027-03-27", 25, 20);
    assert_eq!(local, "2027-03-28T02:20:00+01:00");
    assert_eq!(utc, "2027-03-28T01:20:00+00:00");
}

#[test]
fn an_ambiguous_time_uses_its_first_occurrence() {
    let (local, utc) = at("2026-10-24", 25, 20);
    assert_eq!(local, "2026-10-25T01:20:00+01:00");
    assert_eq!(utc, "2026-10-25T00:20:00+00:00");
}

#[test]
fn ordinary_dates_use_the_offset_of_the_season() {
    assert_eq!(at("2026-07-01", 8, 30).1, "2026-07-01T07:30:00+00:00");
    assert_eq!(at("2026-12-01", 8, 30).1, "2026-12-01T08:30:00+00:00");
}
