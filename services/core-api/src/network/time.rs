//! From a service date and elapsed seconds to an instant (NET-014, NET-033, R10).

use chrono::{DateTime, Duration, FixedOffset, NaiveDate, TimeZone, Utc};
use chrono_tz::Europe::Lisbon;

/// The local time and the UTC instant of a stop time, by the GTFS rule: local noon of the service
/// date minus 12 hours, plus the elapsed seconds. Noon is never in a Europe/Lisbon clock change,
/// so the instant is always defined, and two times of one trip are always as far apart as their
/// elapsed times: times along a trip never go backwards across a clock change (André's review of
/// #89). On a change date, times before the change are therefore an hour off the wall clock, as in
/// GTFS. The local time is the Europe/Lisbon clock at that instant.
pub fn expected(
    service_date: NaiveDate,
    elapsed_seconds: i32,
) -> (DateTime<FixedOffset>, DateTime<Utc>) {
    let noon = service_date
        .and_hms_opt(12, 0, 0)
        .expect("noon is a real time");
    let noon = Lisbon
        .from_local_datetime(&noon)
        .earliest()
        .expect("noon is never in a Europe/Lisbon clock change")
        .with_timezone(&Utc);
    let instant = noon - Duration::hours(12) + Duration::seconds(i64::from(elapsed_seconds));
    (instant.with_timezone(&Lisbon).fixed_offset(), instant)
}
