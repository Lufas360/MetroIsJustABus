//! Pure rules of live tracking (research R10). Nothing here reads the clock: callers pass `now`.

use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use contracts::api::TripEndReason;

/// A vehicle whose latest position is older than this is "position unknown" (FR-13, LIV-002).
pub const STALE_AFTER: TimeDelta = TimeDelta::seconds(30);

/// A trip with no telemetry for longer than this stops being active, and only messages recorded
/// within it may revive a trip (LIV-019 c, ASM-11; proposed value, confirm at review).
pub const SILENCE: TimeDelta = TimeDelta::minutes(30);

/// True only when `now - recorded_at` is more than 30 s. Exactly 30 s is still live, and a
/// `recorded_at` in the future counts as fresh until 30 s after it.
pub fn is_stale(recorded_at: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    now - recorded_at > STALE_AFTER
}

/// Splits `{planned_trip_id}@{service_date}` at the last `@`, the one parse feature 001 allows
/// (`identifiers.md`). `None` for anything that is not exactly that shape.
pub fn split_dated_trip_id(id: &str) -> Option<(&str, NaiveDate)> {
    let (planned, date) = id.rsplit_once('@')?;
    let valid_planned = !planned.is_empty()
        && planned
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.');
    let valid_date = date.len() == 10
        && date.as_bytes()[4] == b'-'
        && date.as_bytes()[7] == b'-'
        && date
            .chars()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
    if !valid_planned || !valid_date {
        return None;
    }
    let date = NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    Some((planned, date))
}

/// Actual minus scheduled, in whole seconds, signed (negative when early) and truncated toward
/// zero (LIV-003, LIV-018).
pub fn delay_seconds(recorded_at: DateTime<Utc>, scheduled_at: DateTime<Utc>) -> i64 {
    (recorded_at - scheduled_at).num_seconds()
}

/// Whether a matched stop event becomes the trip's current delay: the latest `recorded_at`
/// wins, ties broken by sequence (LIV-005).
pub fn replaces_current(new: (DateTime<Utc>, i64), current: Option<(DateTime<Utc>, i64)>) -> bool {
    current.is_none_or(|current| new > current)
}

/// "New telemetry" of LIV-019: recorded within the last 30 minutes (or in the future).
pub fn in_reactivation_window(recorded_at: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    now - recorded_at <= SILENCE
}

/// An active trip whose latest telemetry is more than 30 minutes old ends by silence.
pub fn silence_expired(last_telemetry_at: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    now - last_telemetry_at > SILENCE
}

/// Whether a message may make an ended trip active again (research R5): after `silence`, any
/// vehicle with new telemetry; after `vehicle_moved_on`, only a different vehicle with new
/// telemetry (a replacement bus); after `last_stop`, never.
pub fn may_revive(
    ended_reason: TripEndReason,
    trip_vehicle: &str,
    message_vehicle: &str,
    recorded_at: DateTime<Utc>,
    now: DateTime<Utc>,
) -> bool {
    let new = in_reactivation_window(recorded_at, now);
    match ended_reason {
        TripEndReason::Silence => new,
        TripEndReason::VehicleMovedOn => new && trip_vehicle != message_vehicle,
        TripEndReason::LastStop => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> DateTime<Utc> {
        text.parse().unwrap()
    }

    const NOW: &str = "2026-11-16T10:00:00Z";

    #[test]
    fn a_position_is_stale_only_after_more_than_thirty_seconds() {
        let now = at(NOW);
        assert!(!is_stale(at("2026-11-16T09:59:31Z"), now));
        assert!(
            !is_stale(at("2026-11-16T09:59:30Z"), now),
            "exactly 30 s is live"
        );
        assert!(
            is_stale(at("2026-11-16T09:59:29.999Z"), now),
            "30 s + 1 ms is unknown"
        );
        assert!(
            !is_stale(at("2026-11-16T10:00:45Z"), now),
            "future counts as fresh"
        );
        assert!(!is_stale(
            at("2026-11-16T10:00:45Z"),
            at("2026-11-16T10:01:15Z")
        ));
        assert!(is_stale(
            at("2026-11-16T10:00:45Z"),
            at("2026-11-16T10:01:15.001Z")
        ));
    }

    #[test]
    fn a_dated_trip_id_splits_at_the_last_at_sign() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 16).unwrap();
        assert_eq!(
            split_dated_trip_id("S1-out.wd.1@2026-11-16"),
            Some(("S1-out.wd.1", date))
        );
        for bad in [
            "",
            "S1-out.wd.1",
            "@2026-11-16",
            "S1@2026-11-31",
            "S1@2026-1-16",
            "S1@26-11-16",
            "S1@2026-11-16x",
            "S1@+026-11-16",
            "S 1@2026-11-16",
            "S1@x@2026-11-16",
        ] {
            assert_eq!(split_dated_trip_id(bad), None, "{bad}");
        }
    }

    #[test]
    fn delay_is_signed_and_truncated_toward_zero() {
        let scheduled = at("2026-11-16T10:00:00Z");
        assert_eq!(delay_seconds(at("2026-11-16T10:03:20Z"), scheduled), 200);
        assert_eq!(delay_seconds(at("2026-11-16T09:58:30Z"), scheduled), -90);
        assert_eq!(delay_seconds(scheduled, scheduled), 0);
        assert_eq!(delay_seconds(at("2026-11-16T10:00:00.999Z"), scheduled), 0);
        assert_eq!(delay_seconds(at("2026-11-16T09:59:59.001Z"), scheduled), 0);
        assert_eq!(delay_seconds(at("2026-11-16T09:59:58.500Z"), scheduled), -1);
    }

    #[test]
    fn the_latest_recorded_event_is_the_current_delay() {
        let early = (at("2026-11-16T10:00:00Z"), 5);
        let later = (at("2026-11-16T10:05:00Z"), 3);
        assert!(replaces_current(early, None));
        assert!(replaces_current(later, Some(early)));
        assert!(
            !replaces_current(early, Some(later)),
            "older recorded_at loses"
        );
        assert!(
            replaces_current((early.0, 6), Some(early)),
            "tie broken by sequence"
        );
        assert!(
            !replaces_current(early, Some(early)),
            "the same event is not newer"
        );
    }

    #[test]
    fn silence_and_the_reactivation_window_are_thirty_minutes() {
        let now = at(NOW);
        assert!(!silence_expired(at("2026-11-16T09:30:00Z"), now));
        assert!(silence_expired(at("2026-11-16T09:29:59Z"), now));
        assert!(in_reactivation_window(at("2026-11-16T09:30:00Z"), now));
        assert!(!in_reactivation_window(at("2026-11-16T09:29:59Z"), now));
        assert!(in_reactivation_window(at("2026-11-16T10:00:30Z"), now));
    }

    #[test]
    fn only_silence_and_a_replacement_bus_revive_a_trip() {
        let now = at(NOW);
        let new = at("2026-11-16T09:59:00Z");
        let old = at("2026-11-16T09:00:00Z");
        use TripEndReason::*;
        assert!(may_revive(Silence, "bus-a", "bus-a", new, now));
        assert!(!may_revive(Silence, "bus-a", "bus-a", old, now));
        assert!(may_revive(VehicleMovedOn, "bus-a", "bus-b", new, now));
        assert!(!may_revive(VehicleMovedOn, "bus-a", "bus-a", new, now));
        assert!(!may_revive(VehicleMovedOn, "bus-a", "bus-b", old, now));
        assert!(!may_revive(LastStop, "bus-a", "bus-b", new, now));
    }
}
