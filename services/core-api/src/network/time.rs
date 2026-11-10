//! From a service date and elapsed seconds to an instant (NET-014, R10).

use chrono::{DateTime, Duration, FixedOffset, NaiveDate, Offset, TimeZone, Utc};
use chrono_tz::Europe::Lisbon;

/// The local time and the UTC instant of a stop time. The clock time is taken on the service
/// date plus any day offset. A local time that does not exist moves forward by the gap, and an
/// ambiguous one uses its first occurrence.
pub fn expected(
    service_date: NaiveDate,
    elapsed_seconds: i32,
) -> (DateTime<FixedOffset>, DateTime<Utc>) {
    let wall_clock = service_date
        .and_hms_opt(0, 0, 0)
        .expect("midnight is a real time")
        + Duration::seconds(i64::from(elapsed_seconds));
    let local = match Lisbon.from_local_datetime(&wall_clock) {
        chrono::LocalResult::Single(time) => time,
        chrono::LocalResult::Ambiguous(first, second) => first.min(second),
        chrono::LocalResult::None => {
            let before = Lisbon
                .from_utc_datetime(&(wall_clock - Duration::days(1)))
                .offset()
                .fix();
            Lisbon.from_utc_datetime(&(wall_clock - before))
        }
    };
    (local.fixed_offset(), local.with_timezone(&Utc))
}
