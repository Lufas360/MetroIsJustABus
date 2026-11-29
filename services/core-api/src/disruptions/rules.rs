//! The automatic-disruption state machine (DIS-001 to DIS-007, DIS-010, DIS-026; research R3,
//! R4). Pure: it takes the stored state of one dated trip and its unread feed entries, in `seq`
//! order, and returns the new state. [`super::store`] reads and writes the rows around it.

use chrono::{DateTime, Duration, Utc};
use contracts::{
    api::TripEndReason,
    disruptions::{CloseCause, DisruptionStatus},
};
use uuid::Uuid;

use super::THRESHOLD_SECONDS;

/// One entry of 004's delay feed, as the rules need it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub seq: i64,
    pub change: Change,
    /// The trip's current delay after the entry: signed, `None` when unknown.
    pub delay_seconds: Option<i32>,
    /// `trip_delay_log.created_at`: the time the rules use inside a batch (research R3).
    pub at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Activated,
    DelayChanged,
    Ended(TripEndReason),
}

impl Change {
    /// From the feed's `change` and `ended_reason` columns; `None` for a value 004 does not write.
    pub fn parse(change: &str, ended_reason: Option<TripEndReason>) -> Option<Self> {
        match (change, ended_reason) {
            ("trip_activated", _) => Some(Self::Activated),
            ("delay_changed", _) => Some(Self::DelayChanged),
            ("trip_ended", Some(reason)) => Some(Self::Ended(reason)),
            _ => None,
        }
    }
}

/// The latest automatic disruption of one dated trip, as stored or as the rules leave it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Automatic {
    /// `None` until the store inserts it.
    pub id: Option<Uuid>,
    pub status: DisruptionStatus,
    pub operator_controlled: bool,
    pub starts_at: DateTime<Utc>,
    pub ends_at: Option<DateTime<Utc>>,
    pub close_pending_since: Option<DateTime<Utc>>,
    pub close_cause: Option<CloseCause>,
    pub delay_seconds: Option<i32>,
}

impl Automatic {
    fn is_open(&self) -> bool {
        self.status == DisruptionStatus::Active
    }

    /// Open and still under telemetry control.
    fn is_automatic_open(&self) -> bool {
        self.is_open() && !self.operator_controlled
    }

    /// Closed by telemetry and never taken over: a later crossing reopens it (DIS-003).
    fn is_reopenable(&self) -> bool {
        self.status == DisruptionStatus::Closed
            && !self.operator_controlled
            && matches!(
                self.close_cause,
                Some(CloseCause::HoldEnd | CloseCause::LastStop)
            )
    }

    fn close(&mut self, cause: CloseCause, at: DateTime<Utc>) {
        self.status = DisruptionStatus::Closed;
        self.close_cause = Some(cause);
        self.close_pending_since = None;
        self.ends_at = Some(at.max(self.starts_at));
    }
}

/// Facts from other rows that block opening (DIS-010, DIS-026).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Blocks {
    /// An operator dismissed an automatic disruption of this dated trip: nothing opens again.
    pub dismissed: bool,
    /// Periods of active operator cancellations or delays on this trip's planned trip id.
    pub operator_periods: Vec<(DateTime<Utc>, Option<DateTime<Utc>>)>,
}

impl Blocks {
    fn blocks_at(&self, at: DateTime<Utc>) -> bool {
        self.dismissed
            || self
                .operator_periods
                .iter()
                .any(|&(start, end)| start <= at && end.is_none_or(|end| at < end))
    }
}

/// The result for one trip after a batch of entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// The trip's delay after the last entry, for the next batch's crossing test.
    pub last_delay: Option<i32>,
    /// The trip's latest automatic disruption.
    pub current: Option<Automatic>,
    /// `current` is a new disruption, not the one passed in (which is then left unchanged).
    pub created: bool,
}

fn above(delay: Option<i32>) -> bool {
    delay.is_some_and(|delay| delay > THRESHOLD_SECONDS)
}

/// Applies `entries` (in `seq` order) to the trip's stored state.
///
/// - A crossing (a delay above 300 seconds after one of 300 or less, or unknown; a trip ended by
///   silence or by its vehicle moving on counts as unknown) opens a new
///   automatic disruption, or reopens the latest one when telemetry closed it, unless it is
///   blocked or an operator-controlled one is open.
/// - A delay of 300 or less, or the trip ending by silence or by its vehicle moving on, starts the
///   hold; a delay above 300 cancels it; the hold closes the disruption once an entry's time is
///   past its end (the worker closes it on the database clock otherwise). The last stop closes it
///   at once.
/// - Operator-controlled disruptions are never changed (DIS-010).
pub fn apply(
    last_delay: Option<i32>,
    current: Option<Automatic>,
    blocks: &Blocks,
    entries: &[Entry],
    hold: Duration,
) -> Outcome {
    let mut current = current;
    let mut created = false;
    let mut last = last_delay;
    for entry in entries {
        if let Some(open) = current.as_mut().filter(|a| a.is_automatic_open())
            && let Some(end) = open.close_pending_since.map(|since| since + hold)
            && entry.at >= end
        {
            open.close(CloseCause::HoldEnd, end);
        }
        let previous = last;
        match entry.change {
            Change::Activated | Change::DelayChanged => {
                last = entry.delay_seconds;
                if let Some(open) = current.as_mut().filter(|a| a.is_automatic_open()) {
                    if entry.delay_seconds.is_some() {
                        open.delay_seconds = entry.delay_seconds;
                    }
                    if above(entry.delay_seconds) {
                        open.close_pending_since = None;
                    } else if open.close_pending_since.is_none() {
                        open.close_pending_since = Some(entry.at);
                    }
                    continue;
                }
                let crossing = above(entry.delay_seconds) && !above(previous);
                let taken_over_open = current
                    .as_ref()
                    .is_some_and(|a| a.is_open() && a.operator_controlled);
                if !crossing || taken_over_open || blocks.blocks_at(entry.at) {
                    continue;
                }
                match current.as_mut().filter(|a| a.is_reopenable()) {
                    Some(closed) => {
                        closed.status = DisruptionStatus::Active;
                        closed.starts_at = entry.at;
                        closed.ends_at = None;
                        closed.close_cause = None;
                        closed.close_pending_since = None;
                        closed.delay_seconds = entry.delay_seconds;
                    }
                    None => {
                        current = Some(Automatic {
                            id: None,
                            status: DisruptionStatus::Active,
                            operator_controlled: false,
                            starts_at: entry.at,
                            ends_at: None,
                            close_pending_since: None,
                            close_cause: None,
                            delay_seconds: entry.delay_seconds,
                        });
                        created = true;
                    }
                }
            }
            Change::Ended(reason) => {
                // Owner decision (2026-11-29): a trip ended by silence or by its vehicle moving on
                // has an unknown delay for the crossing test, so coming back late after the
                // close is a crossing. The last stop keeps its delay: the trip stays ended.
                last = match reason {
                    TripEndReason::LastStop => entry.delay_seconds.or(last),
                    TripEndReason::Silence | TripEndReason::VehicleMovedOn => None,
                };
                if let Some(open) = current.as_mut().filter(|a| a.is_automatic_open()) {
                    match reason {
                        TripEndReason::LastStop => open.close(CloseCause::LastStop, entry.at),
                        TripEndReason::Silence | TripEndReason::VehicleMovedOn => {
                            if open.close_pending_since.is_none() {
                                open.close_pending_since = Some(entry.at);
                            }
                        }
                    }
                }
            }
        }
    }
    Outcome {
        last_delay: last,
        current,
        created,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOLD: i64 = 300;

    fn t(minute: i64) -> DateTime<Utc> {
        "2026-12-01T08:00:00Z".parse::<DateTime<Utc>>().unwrap() + Duration::minutes(minute)
    }

    fn delay(seq: i64, minute: i64, seconds: i32) -> Entry {
        Entry {
            seq,
            change: Change::DelayChanged,
            delay_seconds: Some(seconds),
            at: t(minute),
        }
    }

    fn ended(seq: i64, minute: i64, reason: TripEndReason, last: i32) -> Entry {
        Entry {
            seq,
            change: Change::Ended(reason),
            delay_seconds: Some(last),
            at: t(minute),
        }
    }

    fn activated(seq: i64, minute: i64, seconds: Option<i32>) -> Entry {
        Entry {
            seq,
            change: Change::Activated,
            delay_seconds: seconds,
            at: t(minute),
        }
    }

    fn run(
        last: Option<i32>,
        current: Option<Automatic>,
        blocks: &Blocks,
        entries: &[Entry],
    ) -> Outcome {
        apply(last, current, blocks, entries, Duration::seconds(HOLD))
    }

    fn fresh(entries: &[Entry]) -> Outcome {
        run(None, None, &Blocks::default(), entries)
    }

    fn status(outcome: &Outcome) -> Option<DisruptionStatus> {
        outcome.current.as_ref().map(|a| a.status)
    }

    fn stored(outcome: Outcome) -> Automatic {
        let mut current = outcome.current.unwrap();
        current.id = Some(Uuid::from_u128(1));
        current
    }

    #[test]
    fn the_threshold_is_more_than_300_seconds() {
        assert_eq!(status(&fresh(&[delay(1, 0, 299)])), None);
        assert_eq!(status(&fresh(&[delay(1, 0, 300)])), None);
        let outcome = fresh(&[delay(1, 0, 301)]);
        assert!(outcome.created);
        assert_eq!(status(&outcome), Some(DisruptionStatus::Active));
        assert_eq!(outcome.current.unwrap().starts_at, t(0));
    }

    #[test]
    fn unknown_and_negative_delays_open_nothing() {
        assert_eq!(status(&fresh(&[activated(1, 0, None)])), None);
        assert_eq!(status(&fresh(&[delay(1, 0, -600)])), None);
    }

    #[test]
    fn a_crossing_needs_the_previous_delay_at_or_under_300_or_unknown() {
        // Already above 300 when the batch starts: no crossing.
        assert_eq!(
            status(&run(
                Some(360),
                None,
                &Blocks::default(),
                &[delay(1, 0, 420)]
            )),
            None
        );
        // Unknown before: a crossing.
        assert!(run(None, None, &Blocks::default(), &[delay(1, 0, 420)]).created);
    }

    #[test]
    fn changes_above_300_only_update_the_stored_delay() {
        let outcome = fresh(&[delay(1, 0, 301), delay(2, 1, 360), delay(3, 2, 420)]);
        let current = outcome.current.unwrap();
        assert_eq!(current.status, DisruptionStatus::Active);
        assert_eq!(current.delay_seconds, Some(420));
        assert_eq!(current.close_pending_since, None);
    }

    #[test]
    fn a_dip_starts_the_hold_and_a_crossing_cancels_it() {
        let outcome = fresh(&[delay(1, 0, 301), delay(2, 1, 290)]);
        assert_eq!(
            outcome.current.as_ref().unwrap().close_pending_since,
            Some(t(1))
        );
        let outcome = fresh(&[delay(1, 0, 301), delay(2, 1, 290), delay(3, 3, 305)]);
        let current = outcome.current.unwrap();
        assert_eq!(current.status, DisruptionStatus::Active);
        assert_eq!(current.close_pending_since, None);
    }

    #[test]
    fn the_hold_closes_when_a_later_entry_is_past_its_end() {
        let outcome = fresh(&[delay(1, 0, 301), delay(2, 1, 290), delay(3, 6, 200)]);
        let current = outcome.current.unwrap();
        assert_eq!(current.status, DisruptionStatus::Closed);
        assert_eq!(current.close_cause, Some(CloseCause::HoldEnd));
        // Closed at the end of the hold, not at the entry that revealed it.
        assert_eq!(current.ends_at, Some(t(6)));
    }

    #[test]
    fn an_entry_exactly_at_the_end_of_the_hold_closes() {
        let outcome = fresh(&[delay(1, 0, 301), delay(2, 1, 290), delay(3, 6, 290)]);
        assert_eq!(status(&outcome), Some(DisruptionStatus::Closed));
        let outcome = fresh(&[delay(1, 0, 301), delay(2, 1, 290), delay(3, 5, 290)]);
        assert_eq!(status(&outcome), Some(DisruptionStatus::Active));
    }

    #[test]
    fn the_last_stop_closes_at_once_even_during_a_hold() {
        let outcome = fresh(&[
            delay(1, 0, 301),
            delay(2, 1, 290),
            ended(3, 2, TripEndReason::LastStop, 290),
        ]);
        let current = outcome.current.unwrap();
        assert_eq!(current.close_cause, Some(CloseCause::LastStop));
        assert_eq!(current.ends_at, Some(t(2)));
    }

    #[test]
    fn opening_and_closing_at_the_same_instant_keeps_the_end_at_the_start() {
        let mut close = ended(2, 0, TripEndReason::LastStop, 400);
        close.at = t(0);
        let outcome = fresh(&[delay(1, 0, 400), close]);
        let current = outcome.current.unwrap();
        assert_eq!(current.status, DisruptionStatus::Closed);
        assert_eq!(current.ends_at, Some(current.starts_at));
    }

    #[test]
    fn after_an_end_by_silence_or_moving_on_a_late_reactivation_is_a_crossing() {
        // Owner decision (2026-11-29): an ended trip's delay counts as unknown for DIS-003.
        for reason in [TripEndReason::Silence, TripEndReason::VehicleMovedOn] {
            // Open, end, the hold completes (an entry 10 minutes later is past it), then the trip
            // comes back still late: the same disruption reopens.
            let closed = stored(fresh(&[delay(1, 0, 400), ended(2, 1, reason, 400)]));
            let outcome = run(Some(400), Some(closed.clone()), &Blocks::default(), &[]);
            assert_eq!(
                outcome.current,
                Some(closed.clone()),
                "nothing to apply yet"
            );
            let outcome = fresh(&[
                delay(1, 0, 400),
                ended(2, 1, reason, 400),
                activated(3, 10, Some(400)),
            ]);
            let current = outcome.current.unwrap();
            assert_eq!(current.status, DisruptionStatus::Active, "{reason:?}");
            assert_eq!(current.starts_at, t(10));
            // Across batches: the end is stored, and the reactivation arrives in the next batch.
            let first = fresh(&[
                delay(1, 0, 400),
                ended(2, 1, reason, 400),
                delay(3, 10, 200),
            ]);
            assert_eq!(first.last_delay, Some(200));
            let ended_only = fresh(&[delay(1, 0, 400), ended(2, 1, reason, 400)]);
            assert_eq!(
                ended_only.last_delay, None,
                "an ended trip's delay is unknown"
            );
        }
    }

    #[test]
    fn a_late_reactivation_after_the_end_is_still_blocked_by_a_dismissal_or_an_operator_period() {
        let dismissed = Blocks {
            dismissed: true,
            ..Blocks::default()
        };
        let cancelled = Blocks {
            dismissed: false,
            operator_periods: vec![(t(5), None)],
        };
        for blocks in [dismissed, cancelled] {
            let outcome = run(
                Some(400),
                None,
                &blocks,
                &[
                    ended(1, 1, TripEndReason::Silence, 400),
                    activated(2, 10, Some(400)),
                ],
            );
            assert!(!outcome.created, "{blocks:?}");
        }
    }

    #[test]
    fn the_last_stop_keeps_the_last_delay_so_nothing_reopens_without_a_crossing() {
        let outcome = fresh(&[
            delay(1, 0, 400),
            ended(2, 1, TripEndReason::LastStop, 400),
            delay(3, 2, 410),
        ]);
        assert_eq!(outcome.current.unwrap().status, DisruptionStatus::Closed);
        assert_eq!(outcome.last_delay, Some(410));
    }

    #[test]
    fn silence_or_a_vehicle_moving_on_starts_the_hold_and_reactivation_above_300_cancels_it() {
        for reason in [TripEndReason::Silence, TripEndReason::VehicleMovedOn] {
            let outcome = fresh(&[delay(1, 0, 301), ended(2, 1, reason, 301)]);
            assert_eq!(
                outcome.current.as_ref().unwrap().close_pending_since,
                Some(t(1))
            );
            let outcome = fresh(&[
                delay(1, 0, 301),
                ended(2, 1, reason, 301),
                activated(3, 3, Some(320)),
            ]);
            let current = outcome.current.unwrap();
            assert_eq!(current.status, DisruptionStatus::Active);
            assert_eq!(current.close_pending_since, None);
        }
    }

    #[test]
    fn a_crossing_after_a_telemetry_close_reopens_the_same_disruption_with_a_new_period() {
        for close in [
            vec![delay(2, 1, 290), delay(3, 7, 200)],
            vec![ended(2, 1, TripEndReason::LastStop, 290)],
        ] {
            let first = stored(fresh(&[&[delay(1, 0, 301)][..], &close].concat()));
            assert_eq!(first.status, DisruptionStatus::Closed);
            let outcome = run(
                Some(200),
                Some(first.clone()),
                &Blocks::default(),
                &[delay(9, 20, 305)],
            );
            assert!(!outcome.created);
            let reopened = outcome.current.unwrap();
            assert_eq!(reopened.id, first.id);
            assert_eq!(reopened.status, DisruptionStatus::Active);
            assert_eq!(reopened.starts_at, t(20));
            assert_eq!(reopened.ends_at, None);
            assert_eq!(reopened.close_cause, None);
        }
    }

    #[test]
    fn after_an_operator_close_or_a_closed_takeover_or_a_replacement_a_crossing_opens_a_new_one() {
        for cause in [
            CloseCause::Operator,
            CloseCause::PeriodEnd,
            CloseCause::ReplacedBy,
        ] {
            let mut closed = stored(fresh(&[delay(1, 0, 301)]));
            closed.status = DisruptionStatus::Closed;
            closed.close_cause = Some(cause);
            closed.operator_controlled = cause != CloseCause::ReplacedBy;
            closed.ends_at = Some(t(1));
            let outcome = run(
                Some(200),
                Some(closed.clone()),
                &Blocks::default(),
                &[delay(9, 20, 305)],
            );
            assert!(outcome.created, "{cause:?}");
            assert_eq!(outcome.current.unwrap().id, None);
        }
    }

    #[test]
    fn a_taken_over_disruption_is_never_changed_and_blocks_new_ones_while_active() {
        let mut taken = stored(fresh(&[delay(1, 0, 301)]));
        taken.operator_controlled = true;
        let outcome = run(
            Some(301),
            Some(taken.clone()),
            &Blocks::default(),
            &[
                delay(2, 1, 100),
                delay(3, 10, 400),
                ended(4, 12, TripEndReason::LastStop, 400),
            ],
        );
        assert!(!outcome.created);
        assert_eq!(outcome.current, Some(taken));
        assert_eq!(outcome.last_delay, Some(400));
    }

    #[test]
    fn a_dismissal_blocks_the_dated_trip_for_good() {
        let mut dismissed = stored(fresh(&[delay(1, 0, 301)]));
        dismissed.status = DisruptionStatus::Dismissed;
        dismissed.operator_controlled = true;
        let blocks = Blocks {
            dismissed: true,
            ..Blocks::default()
        };
        let outcome = run(
            Some(100),
            Some(dismissed.clone()),
            &blocks,
            &[delay(9, 30, 500)],
        );
        assert!(!outcome.created);
        assert_eq!(outcome.current, Some(dismissed));
    }

    #[test]
    fn an_operator_cancellation_or_delay_blocks_only_during_its_period() {
        let blocks = Blocks {
            dismissed: false,
            operator_periods: vec![(t(10), Some(t(20)))],
        };
        assert!(
            run(None, None, &blocks, &[delay(1, 5, 400)]).created,
            "before the period"
        );
        assert!(
            !run(None, None, &blocks, &[delay(1, 10, 400)]).created,
            "at its start"
        );
        assert!(
            !run(None, None, &blocks, &[delay(1, 15, 400)]).created,
            "inside it"
        );
        assert!(
            run(None, None, &blocks, &[delay(1, 20, 400)]).created,
            "at its end"
        );
        let open_ended = Blocks {
            dismissed: false,
            operator_periods: vec![(t(10), None)],
        };
        assert!(!run(None, None, &open_ended, &[delay(1, 90, 400)]).created);
    }

    #[test]
    fn a_backlog_that_opens_and_closes_ends_closed_and_one_ending_in_a_hold_ends_pending() {
        // 301, 200 and 400 more than a hold later (close, then reopen), 100 then a hold later.
        let outcome = fresh(&[
            delay(1, 0, 301),
            delay(2, 1, 200),
            delay(3, 10, 400),
            delay(4, 11, 100),
            delay(5, 20, 90),
        ]);
        let current = outcome.current.unwrap();
        assert!(outcome.created);
        assert_eq!(current.status, DisruptionStatus::Closed);
        assert_eq!(current.starts_at, t(10));
        let outcome = fresh(&[delay(1, 0, 301), delay(2, 1, 250)]);
        let current = outcome.current.unwrap();
        assert_eq!(current.status, DisruptionStatus::Active);
        assert_eq!(current.close_pending_since, Some(t(1)));
    }

    #[test]
    fn change_names_follow_the_feed() {
        assert_eq!(
            Change::parse("trip_activated", None),
            Some(Change::Activated)
        );
        assert_eq!(
            Change::parse("delay_changed", None),
            Some(Change::DelayChanged)
        );
        assert_eq!(
            Change::parse("trip_ended", Some(TripEndReason::Silence)),
            Some(Change::Ended(TripEndReason::Silence))
        );
        assert_eq!(Change::parse("trip_ended", None), None);
        assert_eq!(Change::parse("other", None), None);
    }
}
