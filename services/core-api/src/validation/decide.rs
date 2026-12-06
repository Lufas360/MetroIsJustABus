//! The decision of a validation as a pure function of the stored state and the clock
//! (research R5; QRV-004, QRV-006, QRV-009, QRV-010). No database, no clock of its own: the
//! caller passes `now` read from the database after it holds the ticket row lock (R8), so the
//! exact boundaries are tested here without waiting.
//!
//! Order of the rules, which matters:
//! 1. a voided ticket is `used`;
//! 2. a ticket never validated is a `First`;
//! 3. an accepted journey on this bus less than [`RESCAN_SECONDS`] seconds ago makes this scan a
//!    `Rescan` of it, even when the window ended in between (plan decision 3);
//! 4. at or after the first validation plus [`VALIDITY_MINUTES`] minutes the ticket is `expired`;
//! 5. otherwise it is a `Transfer`.
//!
//! A pass (feature 011, PAS-012) has the same first, voided and rescan rules but no 60 minute
//! window: it is valid until its own `valid_until`, any number of times, and is never used up.
//! Its first journey is a `First` and every later one a `Transfer`, on any bus.

use chrono::{DateTime, Duration, Utc};
use contracts::validation::{RESCAN_SECONDS, RejectionReason, VALIDITY_MINUTES};

/// What the ticket row says (read under its lock).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TicketState {
    pub first_validated_at: Option<DateTime<Utc>>,
    pub voided: bool,
    /// The end of a pass's validity (`tickets.valid_until`); `None` for a single ride, whose
    /// window comes from `first_validated_at` (011 PAS-012).
    pub pass_valid_until: Option<DateTime<Utc>>,
}

/// The latest accepted `first` or `transfer` record of this ticket on the validator's bus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LastJourney {
    pub id: i64,
    pub occurred_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Sets `first_validated_at` and starts the window.
    First,
    /// A later scan inside the window; the window does not move.
    Transfer,
    /// The same validation as journey `of`; nothing new is a journey.
    Rescan {
        of: i64,
    },
    Rejected(RejectionReason),
}

/// End of the window that starts at `first_validated_at`.
pub fn valid_until(first_validated_at: DateTime<Utc>) -> DateTime<Utc> {
    first_validated_at + Duration::minutes(VALIDITY_MINUTES)
}

pub fn decide(
    ticket: &TicketState,
    last_on_this_bus: Option<&LastJourney>,
    now: DateTime<Utc>,
) -> Decision {
    if ticket.voided {
        return Decision::Rejected(RejectionReason::Used);
    }
    if let Some(until) = ticket.pass_valid_until {
        return decide_pass(ticket, until, last_on_this_bus, now);
    }
    let Some(first_validated_at) = ticket.first_validated_at else {
        return Decision::First;
    };
    if let Some(journey) = last_on_this_bus
        && now - journey.occurred_at < Duration::seconds(RESCAN_SECONDS)
    {
        return Decision::Rescan { of: journey.id };
    }
    if now >= valid_until(first_validated_at) {
        return Decision::Rejected(RejectionReason::Expired);
    }
    Decision::Transfer
}

/// The rules of a pass that is not voided: period end instead of the 60 minute window.
fn decide_pass(
    ticket: &TicketState,
    until: DateTime<Utc>,
    last_on_this_bus: Option<&LastJourney>,
    now: DateTime<Utc>,
) -> Decision {
    if ticket.first_validated_at.is_none() {
        return if now >= until {
            Decision::Rejected(RejectionReason::Expired)
        } else {
            Decision::First
        };
    }
    if let Some(journey) = last_on_this_bus
        && now - journey.occurred_at < Duration::seconds(RESCAN_SECONDS)
    {
        return Decision::Rescan { of: journey.id };
    }
    if now >= until {
        return Decision::Rejected(RejectionReason::Expired);
    }
    Decision::Transfer
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> DateTime<Utc> {
        text.parse().unwrap()
    }

    fn unused() -> TicketState {
        TicketState {
            first_validated_at: None,
            voided: false,
            pass_valid_until: None,
        }
    }

    fn validated(first: DateTime<Utc>) -> TicketState {
        TicketState {
            first_validated_at: Some(first),
            voided: false,
            pass_valid_until: None,
        }
    }

    /// A pass valid until `until`, first journey at `first` if any.
    fn pass(first: Option<DateTime<Utc>>, until: DateTime<Utc>) -> TicketState {
        TicketState {
            first_validated_at: first,
            voided: false,
            pass_valid_until: Some(until),
        }
    }

    fn last(id: i64, occurred_at: DateTime<Utc>) -> LastJourney {
        LastJourney { id, occurred_at }
    }

    const FIRST: &str = "2026-11-16T10:00:00Z";

    #[test]
    fn a_ticket_never_validated_is_a_first_validation() {
        assert_eq!(decide(&unused(), None, at(FIRST)), Decision::First);
    }

    #[test]
    fn a_voided_ticket_is_used_whether_or_not_it_was_ever_validated() {
        let never = TicketState {
            first_validated_at: None,
            voided: true,
            pass_valid_until: None,
        };
        assert_eq!(
            decide(&never, None, at(FIRST)),
            Decision::Rejected(RejectionReason::Used)
        );
        let mut validated = validated(at(FIRST));
        validated.voided = true;
        let now = at("2026-11-16T10:10:00Z");
        assert_eq!(
            decide(&validated, None, now),
            Decision::Rejected(RejectionReason::Used)
        );
        // a rescan of a voided ticket is still used
        assert_eq!(
            decide(
                &validated,
                Some(&last(1, at(FIRST))),
                at("2026-11-16T10:00:30Z")
            ),
            Decision::Rejected(RejectionReason::Used)
        );
    }

    #[test]
    fn a_later_scan_on_another_bus_inside_the_window_is_a_transfer() {
        let now = at("2026-11-16T10:30:00Z");
        assert_eq!(decide(&validated(at(FIRST)), None, now), Decision::Transfer);
    }

    #[test]
    fn the_window_ends_exactly_sixty_minutes_after_the_first_validation() {
        let state = validated(at(FIRST));
        assert_eq!(valid_until(at(FIRST)), at("2026-11-16T11:00:00Z"));
        assert_eq!(
            decide(&state, None, at("2026-11-16T10:59:59Z")),
            Decision::Transfer
        );
        assert_eq!(
            decide(&state, None, at("2026-11-16T10:59:59.999Z")),
            Decision::Transfer
        );
        assert_eq!(
            decide(&state, None, at("2026-11-16T11:00:00Z")),
            Decision::Rejected(RejectionReason::Expired)
        );
        assert_eq!(
            decide(&state, None, at("2026-11-16T11:00:00.001Z")),
            Decision::Rejected(RejectionReason::Expired)
        );
    }

    #[test]
    fn a_scan_on_the_same_bus_inside_the_rescan_interval_is_a_rescan() {
        let state = validated(at(FIRST));
        let journey = last(2210, at(FIRST));
        assert_eq!(
            decide(&state, Some(&journey), at("2026-11-16T10:01:59.999Z")),
            Decision::Rescan { of: 2210 }
        );
        assert_eq!(
            decide(&state, Some(&journey), at(FIRST)),
            Decision::Rescan { of: 2210 }
        );
    }

    #[test]
    fn at_exactly_the_rescan_interval_it_is_an_ordinary_transfer() {
        let state = validated(at(FIRST));
        let journey = last(2210, at(FIRST));
        assert_eq!(
            decide(&state, Some(&journey), at("2026-11-16T10:02:00Z")),
            Decision::Transfer
        );
        assert_eq!(
            decide(&state, Some(&journey), at("2026-11-16T10:30:00Z")),
            Decision::Transfer
        );
    }

    #[test]
    fn a_rescan_is_measured_from_the_latest_journey_on_that_bus_not_from_the_first() {
        // First at 10:00, a transfer on this bus at 10:30; a scan at 10:31 is a rescan of the
        // transfer, one at 10:32:00 is not.
        let state = validated(at(FIRST));
        let transfer = last(2299, at("2026-11-16T10:30:00Z"));
        assert_eq!(
            decide(&state, Some(&transfer), at("2026-11-16T10:31:00Z")),
            Decision::Rescan { of: 2299 }
        );
        assert_eq!(
            decide(&state, Some(&transfer), at("2026-11-16T10:32:00Z")),
            Decision::Transfer
        );
    }

    #[test]
    fn a_rescan_shortly_after_a_journey_repeats_the_answer_although_the_window_ended() {
        // Plan decision 3: a transfer accepted at minute 59 is repeated at minute 60 and 20 s,
        // 80 s later, on the same bus. A scan with no such journey at that time is expired.
        let state = validated(at(FIRST));
        let transfer = last(2400, at("2026-11-16T10:59:00Z"));
        let now = at("2026-11-16T11:00:20Z");
        assert_eq!(
            decide(&state, Some(&transfer), now),
            Decision::Rescan { of: 2400 }
        );
        assert_eq!(
            decide(&state, None, now),
            Decision::Rejected(RejectionReason::Expired)
        );
        // and the extra time is bounded: 2 minutes after that journey it is expired
        assert_eq!(
            decide(&state, Some(&transfer), at("2026-11-16T11:01:00Z")),
            Decision::Rejected(RejectionReason::Expired)
        );
    }

    #[test]
    fn an_expired_ticket_with_an_old_journey_on_this_bus_is_expired() {
        let state = validated(at(FIRST));
        let journey = last(1, at(FIRST));
        assert_eq!(
            decide(&state, Some(&journey), at("2026-11-16T11:30:00Z")),
            Decision::Rejected(RejectionReason::Expired)
        );
    }

    #[test]
    fn the_window_is_real_elapsed_time_across_midnight() {
        // 23:59:30 UTC is 30 s before midnight; the window ends at 00:59:30 the next day, not at
        // a calendar boundary.
        let first = at("2026-11-16T23:59:30Z");
        let state = validated(first);
        assert_eq!(valid_until(first), at("2026-11-17T00:59:30Z"));
        assert_eq!(
            decide(&state, None, at("2026-11-17T00:00:00Z")),
            Decision::Transfer
        );
        assert_eq!(
            decide(&state, None, at("2026-11-17T00:59:29.999Z")),
            Decision::Transfer
        );
        assert_eq!(
            decide(&state, None, at("2026-11-17T00:59:30Z")),
            Decision::Rejected(RejectionReason::Expired)
        );
    }

    #[test]
    fn the_window_is_real_elapsed_time_across_the_lisbon_daylight_saving_change() {
        // Europe/Lisbon moves from UTC+0 to UTC+1 at 01:00 UTC on 2026-03-29, so the local
        // clock jumps. A first validation at 00:30 UTC still expires exactly 3600 s later,
        // at 01:30 UTC (02:30 local), not 60 minutes of wall-clock later (01:30 local).
        let first = at("2026-03-29T00:30:00Z");
        let state = validated(first);
        assert_eq!(valid_until(first), at("2026-03-29T01:30:00Z"));
        assert_eq!(
            decide(&state, None, at("2026-03-29T01:29:59.999Z")),
            Decision::Transfer
        );
        assert_eq!(
            decide(&state, None, at("2026-03-29T01:30:00Z")),
            Decision::Rejected(RejectionReason::Expired)
        );
    }

    const UNTIL: &str = "2026-12-05T10:00:00Z";

    #[test]
    fn a_pass_inside_its_period_is_accepted_and_the_first_journey_is_a_first() {
        let until = at(UNTIL);
        let state = pass(None, until);
        assert_eq!(
            decide(&state, None, at("2026-11-05T10:00:00Z")),
            Decision::First
        );
        assert_eq!(
            decide(&state, None, at("2026-12-05T09:59:59.999Z")),
            Decision::First
        );
    }

    #[test]
    fn a_pass_is_expired_at_exactly_its_end_and_after() {
        let until = at(UNTIL);
        for state in [
            pass(None, until),
            pass(Some(at("2026-11-06T08:00:00Z")), until),
        ] {
            assert_eq!(
                decide(&state, None, until),
                Decision::Rejected(RejectionReason::Expired)
            );
            assert_eq!(
                decide(&state, None, at("2026-12-05T10:00:00.001Z")),
                Decision::Rejected(RejectionReason::Expired)
            );
        }
    }

    #[test]
    fn a_pass_is_accepted_for_any_number_of_later_journeys_and_never_used_up() {
        let state = pass(Some(at("2026-11-06T08:00:00Z")), at(UNTIL));
        // Hours and days after the first journey, where a single ride would be expired.
        for now in [
            "2026-11-06T09:00:00Z",
            "2026-11-06T18:30:00Z",
            "2026-11-20T08:00:00Z",
            "2026-12-05T09:59:59Z",
        ] {
            assert_eq!(decide(&state, None, at(now)), Decision::Transfer, "{now}");
        }
        // The same hours for a single ride validated at the same moment are expired.
        assert_eq!(
            decide(
                &validated(at("2026-11-06T08:00:00Z")),
                None,
                at("2026-11-06T18:30:00Z")
            ),
            Decision::Rejected(RejectionReason::Expired)
        );
    }

    #[test]
    fn a_voided_pass_is_used() {
        let mut state = pass(Some(at("2026-11-06T08:00:00Z")), at(UNTIL));
        state.voided = true;
        assert_eq!(
            decide(&state, None, at("2026-11-07T08:00:00Z")),
            Decision::Rejected(RejectionReason::Used)
        );
        let mut never = pass(None, at(UNTIL));
        never.voided = true;
        assert_eq!(
            decide(&never, None, at("2026-11-07T08:00:00Z")),
            Decision::Rejected(RejectionReason::Used)
        );
    }

    #[test]
    fn a_pass_scanned_again_on_the_same_bus_within_two_minutes_is_a_rescan() {
        let state = pass(Some(at("2026-11-06T08:00:00Z")), at(UNTIL));
        let journey = last(77, at("2026-11-20T08:00:00Z"));
        assert_eq!(
            decide(&state, Some(&journey), at("2026-11-20T08:01:59.999Z")),
            Decision::Rescan { of: 77 }
        );
        assert_eq!(
            decide(&state, Some(&journey), at("2026-11-20T08:02:00Z")),
            Decision::Transfer,
            "at exactly two minutes it is an ordinary later journey"
        );
    }

    #[test]
    fn a_rescan_shortly_before_a_pass_ends_still_repeats_the_accepted_answer() {
        let state = pass(Some(at("2026-11-06T08:00:00Z")), at(UNTIL));
        let journey = last(78, at("2026-12-05T09:59:30Z"));
        assert_eq!(
            decide(&state, Some(&journey), at("2026-12-05T10:00:10Z")),
            Decision::Rescan { of: 78 }
        );
        assert_eq!(
            decide(&state, None, at("2026-12-05T10:00:10Z")),
            Decision::Rejected(RejectionReason::Expired)
        );
    }

    #[test]
    fn a_pass_period_is_real_elapsed_time_across_the_lisbon_clock_change() {
        // A pass whose end is 01:30 UTC on the day the clocks go forward.
        let until = at("2026-03-29T01:30:00Z");
        let state = pass(Some(at("2026-03-27T12:00:00Z")), until);
        assert_eq!(
            decide(&state, None, at("2026-03-29T01:29:59.999Z")),
            Decision::Transfer
        );
        assert_eq!(
            decide(&state, None, until),
            Decision::Rejected(RejectionReason::Expired)
        );
    }
}
