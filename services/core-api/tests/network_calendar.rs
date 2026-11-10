//! NET-010, R11: the day type of a date, in Europe/Lisbon terms.

use chrono::NaiveDate;
use contracts::network::DayType;
use core_api::network::calendar::{day_type, is_national_holiday};

fn date(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

#[test]
fn ordinary_dates_use_their_own_day_type() {
    assert_eq!(day_type(date("2026-11-10")), DayType::WorkingDay);
    assert_eq!(day_type(date("2026-11-14")), DayType::Saturday);
    assert_eq!(day_type(date("2026-11-15")), DayType::SundayHoliday);
}

#[test]
fn a_holiday_on_a_working_day_or_saturday_uses_the_sunday_table() {
    assert_eq!(day_type(date("2026-12-08")), DayType::SundayHoliday);
    assert_eq!(day_type(date("2027-05-01")), DayType::SundayHoliday);
}

#[test]
fn movable_holidays_follow_easter() {
    for movable in [
        "2026-04-03",
        "2026-04-05",
        "2026-06-04",
        "2027-03-26",
        "2027-03-28",
        "2027-05-27",
    ] {
        assert!(is_national_holiday(date(movable)), "{movable}");
    }
    assert!(!is_national_holiday(date("2026-04-02")));
    assert!(!is_national_holiday(date("2026-06-05")));
}

#[test]
fn every_fixed_holiday_counts_in_two_years() {
    for year in [2026, 2027] {
        for day in [
            "01-01", "04-25", "05-01", "06-10", "08-15", "10-05", "11-01", "12-01", "12-08",
            "12-25",
        ] {
            assert!(
                is_national_holiday(date(&format!("{year}-{day}"))),
                "{year}-{day}"
            );
        }
    }
}

#[test]
fn a_municipal_holiday_is_not_a_holiday() {
    // 4 July is the municipal holiday of Coimbra (ASM-22); 2026-07-04 is a Saturday.
    assert!(!is_national_holiday(date("2026-07-04")));
    assert_eq!(day_type(date("2026-07-04")), DayType::Saturday);
}
