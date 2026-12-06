//! Pass periods (PAS-003, PAS-004, PAS-013; research R4, R5): the end of a 3-day pass and the
//! end of each month of a monthly pass. Pure functions: UTC in, UTC out, the Europe/Lisbon
//! calendar inside. No clock is read.

use chrono::{DateTime, Datelike, Duration, LocalResult, NaiveDate, NaiveDateTime, TimeZone, Utc};
use chrono_tz::Europe::Lisbon;

/// A 3-day pass is valid for exactly 72 real hours from its issue (an instant, not three
/// calendar days; research R4).
pub fn three_day_end(issued_at: DateTime<Utc>) -> DateTime<Utc> {
    issued_at + Duration::hours(72)
}

/// A pass of `days` days is valid for `days` times 24 real hours from its issue.
pub fn days_end(issued_at: DateTime<Utc>, days: i32) -> DateTime<Utc> {
    issued_at + Duration::hours(24 * i64::from(days))
}

/// The end of period `n` of a monthly pass anchored at `anchor` (its issue time): `n`
/// calendar months after the anchor in Europe/Lisbon, with the day clamped to the last day of
/// the target month and the wall time kept. Computing from the anchor instead of from the
/// previous end stops the day drifting (31 Jan, 28 Feb, 31 Mar). A wall time that does not
/// exist (spring forward) moves to the first instant after the gap; one that occurs twice
/// (autumn) takes the earlier instant.
pub fn period_end(anchor: DateTime<Utc>, n: u32) -> DateTime<Utc> {
    let local = anchor.with_timezone(&Lisbon).naive_local();
    let date = local.date();
    let months = i64::from(date.year()) * 12 + i64::from(date.month0()) + i64::from(n);
    let year = i32::try_from(months.div_euclid(12)).expect("a year in range");
    let month = u32::try_from(months.rem_euclid(12)).expect("a month index") + 1;
    let day = date.day().min(days_in_month(year, month));
    let target = NaiveDate::from_ymd_opt(year, month, day)
        .expect("a clamped day exists")
        .and_time(local.time());
    resolve(target)
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let (next_year, next_month) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    NaiveDate::from_ymd_opt(next_year, next_month, 1)
        .and_then(|first| first.pred_opt())
        .expect("the month before a valid date exists")
        .day()
}

/// The UTC instant of a Europe/Lisbon wall time: the earlier one when it occurs twice, the
/// first valid instant after the gap when it does not exist.
fn resolve(mut wall: NaiveDateTime) -> DateTime<Utc> {
    // Lisbon's gap is one hour; the bound only keeps the loop finite.
    for _ in 0..=7200 {
        match Lisbon.from_local_datetime(&wall) {
            LocalResult::Single(instant) => return instant.with_timezone(&Utc),
            LocalResult::Ambiguous(earlier, _) => return earlier.with_timezone(&Utc),
            LocalResult::None => wall += Duration::seconds(1),
        }
    }
    Utc.from_utc_datetime(&wall)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, mo, d, h, mi, s).unwrap()
    }

    #[test]
    fn a_three_day_pass_lasts_72_real_hours() {
        let issued = utc(2026, 12, 5, 10, 0, 0);
        assert_eq!(three_day_end(issued), utc(2026, 12, 8, 10, 0, 0));
    }

    #[test]
    fn a_three_day_pass_bought_before_midnight_is_not_three_calendar_days() {
        let issued = utc(2026, 12, 5, 23, 59, 59);
        assert_eq!(three_day_end(issued), utc(2026, 12, 8, 23, 59, 59));
    }

    #[test]
    fn a_three_day_pass_counts_real_hours_across_the_march_clock_change() {
        // The clocks go forward on 2027-03-28; 72 real hours still end 72 hours later.
        let issued = utc(2027, 3, 26, 12, 0, 0);
        assert_eq!(three_day_end(issued), utc(2027, 3, 29, 12, 0, 0));
    }

    #[test]
    fn months_of_28_29_30_and_31_days() {
        // 31 January, winter (UTC+0): 28 days in 2027, 29 in the leap year 2028.
        assert_eq!(
            period_end(utc(2027, 1, 31, 12, 0, 0), 1),
            utc(2027, 2, 28, 12, 0, 0)
        );
        assert_eq!(
            period_end(utc(2028, 1, 31, 12, 0, 0), 1),
            utc(2028, 2, 29, 12, 0, 0)
        );
        // 30 December plus two months clamps to 28 February.
        assert_eq!(
            period_end(utc(2026, 12, 30, 12, 0, 0), 2),
            utc(2027, 2, 28, 12, 0, 0)
        );
        // A 30 day target month and a 31 day one.
        assert_eq!(
            period_end(utc(2027, 3, 31, 10, 0, 0), 1),
            utc(2027, 4, 30, 10, 0, 0)
        );
        assert_eq!(
            period_end(utc(2026, 12, 31, 12, 0, 0), 1),
            utc(2027, 1, 31, 12, 0, 0)
        );
    }

    #[test]
    fn the_day_does_not_drift_along_a_chain_of_periods() {
        let anchor = utc(2027, 1, 31, 12, 0, 0);
        // Summer time (UTC+1) from 28 March keeps 12:00 on the wall clock: 11:00 UTC.
        assert_eq!(period_end(anchor, 1), utc(2027, 2, 28, 12, 0, 0));
        assert_eq!(period_end(anchor, 2), utc(2027, 3, 31, 11, 0, 0));
        assert_eq!(period_end(anchor, 3), utc(2027, 4, 30, 11, 0, 0));
        assert_eq!(period_end(anchor, 4), utc(2027, 5, 31, 11, 0, 0));
    }

    #[test]
    fn a_boundary_is_exact_to_the_second_and_across_midnight() {
        let anchor = utc(2026, 12, 5, 23, 59, 30);
        let end = period_end(anchor, 1);
        assert_eq!(end, utc(2027, 1, 5, 23, 59, 30));
        assert!(end - Duration::seconds(1) < end);
        assert_eq!(
            (end + Duration::seconds(30)).date_naive(),
            NaiveDate::from_ymd_opt(2027, 1, 6).unwrap()
        );
    }

    #[test]
    fn a_wall_time_inside_the_spring_forward_gap_moves_to_the_first_instant_after_it() {
        // 01:30 Lisbon on 2027-03-28 does not exist: 01:00 becomes 02:00 at 01:00 UTC.
        let anchor = utc(2027, 2, 28, 1, 30, 0);
        assert_eq!(period_end(anchor, 1), utc(2027, 3, 28, 1, 0, 0));
    }

    #[test]
    fn a_wall_time_that_occurs_twice_in_autumn_takes_the_earlier_instant() {
        // 01:30 Lisbon on 2027-10-31 happens at 00:30 UTC (summer) and at 01:30 UTC (winter).
        let anchor = utc(2027, 8, 31, 0, 30, 0); // 01:30 summer time
        assert_eq!(period_end(anchor, 2), utc(2027, 10, 31, 0, 30, 0));
    }

    #[test]
    fn ends_increase_for_every_period_and_every_anchor_day() {
        for day in 1..=31u32 {
            for month in [1u32, 3, 5, 7, 8, 10, 12] {
                let anchor = utc(2027, month, day, 1, 30, 0);
                let mut last = anchor;
                for n in 1..=26 {
                    let end = period_end(anchor, n);
                    assert!(end > last, "anchor {anchor} period {n}: {end} after {last}");
                    last = end;
                }
            }
        }
    }
}
