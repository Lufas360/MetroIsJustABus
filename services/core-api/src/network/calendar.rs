//! The day type of a date (NET-010, R11): national holidays only (ASM-22), for any year.
//! The list is article 234 of the Código do Trabalho, as restored by Lei n.º 8/2016.

use chrono::{Datelike, Duration, NaiveDate, Weekday};
use contracts::network::DayType;

const FIXED_HOLIDAYS: [(u32, u32); 10] = [
    (1, 1),
    (4, 25),
    (5, 1),
    (6, 10),
    (8, 15),
    (10, 5),
    (11, 1),
    (12, 1),
    (12, 8),
    (12, 25),
];

/// Easter Sunday of `year`, by the anonymous Gregorian computus.
fn easter(year: i32) -> NaiveDate {
    let a = year % 19;
    let b = year / 100;
    let c = year % 100;
    let d = b / 4;
    let e = b % 4;
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let i = c / 4;
    let k = c % 4;
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let month = (h + l - 7 * m + 114) / 31;
    let day = (h + l - 7 * m + 114) % 31 + 1;
    NaiveDate::from_ymd_opt(year, month as u32, day as u32).expect("the computus gives a real date")
}

pub fn is_national_holiday(date: NaiveDate) -> bool {
    if FIXED_HOLIDAYS.contains(&(date.month(), date.day())) {
        return true;
    }
    let easter = easter(date.year());
    date == easter - Duration::days(2) || date == easter || date == easter + Duration::days(60)
}

/// In order: national holiday, Sunday, Saturday, and anything else is a working day.
pub fn day_type(date: NaiveDate) -> DayType {
    if is_national_holiday(date) || date.weekday() == Weekday::Sun {
        DayType::SundayHoliday
    } else if date.weekday() == Weekday::Sat {
        DayType::Saturday
    } else {
        DayType::WorkingDay
    }
}

/// The value stored in `timetables.day_type`.
pub fn as_str(day_type: DayType) -> &'static str {
    match day_type {
        DayType::WorkingDay => "working_day",
        DayType::Saturday => "saturday",
        DayType::SundayHoliday => "sunday_holiday",
    }
}
