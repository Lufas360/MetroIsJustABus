//! The renewal step decision (PAS-005, PAS-007, PAS-008, PAS-010, PAS-016; research R6 to R9,
//! data-model "Renewal state machine"). Pure: the state of one pass and `now` in, the next
//! step out. No clock, no database, no payment call.

use chrono::{DateTime, Duration, Utc};

/// The grace period after the first failed charge (FR-22, D-03).
pub const GRACE_HOURS: i64 = 72;
/// Retries after the first failure, in hours: attempts 2, 3 and 4. The last is an hour before
/// the grace ends so an approval leaves no gap and an unknown outcome has an hour to resolve.
pub const RETRY_HOURS: [i64; 3] = [24, 48, 71];
/// How long after a period ended the first charge may still be made (research R8).
pub const RENEWAL_WINDOW_HOURS: i64 = 24;
/// The last attempt number: the first charge plus three retries.
pub const LAST_ATTEMPT: u8 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Active,
    Grace,
    Expired,
}

/// What the step decision needs to know about one monthly pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PassState {
    pub status: Status,
    pub renewal_enabled: bool,
    pub period_end: DateTime<Utc>,
    /// The last attempt number made in the current period, 0 to 4.
    pub attempt: u8,
    pub first_failed_at: Option<DateTime<Utc>>,
    pub grace_ends_at: Option<DateTime<Utc>>,
    pub next_attempt_at: DateTime<Utc>,
    /// An attempt of this pass is `pending`: charged or started, outcome not known.
    pub pending_attempt: bool,
}

/// What to do with the pass now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Nothing is due.
    Wait,
    /// Make this attempt (a charge).
    Charge { attempt: u8 },
    /// Ask the provider what happened to the pending attempt.
    Lookup,
    /// The pass stops being valid.
    Expire,
}

/// The next step for `state` at `now`.
pub fn next_step(state: &PassState, now: DateTime<Utc>) -> Step {
    if state.status == Status::Expired {
        // A charge that was still unknown at expiry may be found approved later; that is
        // recorded, never granted (research R9).
        return if state.pending_attempt {
            Step::Lookup
        } else {
            Step::Wait
        };
    }
    if state.pending_attempt {
        return if now >= deadline(state) {
            Step::Expire
        } else {
            Step::Lookup
        };
    }
    match state.status {
        Status::Expired => Step::Wait,
        Status::Active => {
            if now < state.next_attempt_at {
                Step::Wait
            } else if !state.renewal_enabled
                || now >= state.period_end + Duration::hours(RENEWAL_WINDOW_HOURS)
            {
                Step::Expire
            } else {
                Step::Charge { attempt: 1 }
            }
        }
        Status::Grace => {
            let end = state.grace_ends_at.unwrap_or(state.next_attempt_at);
            if now >= end {
                Step::Expire
            } else if !state.renewal_enabled
                || now < state.next_attempt_at
                || state.attempt >= LAST_ATTEMPT
            {
                Step::Wait
            } else {
                Step::Charge {
                    attempt: state.attempt + 1,
                }
            }
        }
    }
}

/// When a pending attempt stops being able to extend the pass: the grace end, or the end of
/// the renewal window for the first charge.
fn deadline(state: &PassState) -> DateTime<Utc> {
    match state.status {
        Status::Grace => state.grace_ends_at.unwrap_or(state.next_attempt_at),
        Status::Active | Status::Expired => {
            state.period_end + Duration::hours(RENEWAL_WINDOW_HOURS)
        }
    }
}

/// When the next charge is due after `attempt` was declined: 24, 48 and 71 hours after the
/// first failure, then the grace end, which is when the pass expires. Without renewal there
/// is no further charge, so the next step is the expiry at the grace end.
pub fn next_attempt_after_decline(
    first_failed_at: DateTime<Utc>,
    grace_ends_at: DateTime<Utc>,
    attempt: u8,
    renewal_enabled: bool,
) -> DateTime<Utc> {
    if !renewal_enabled {
        return grace_ends_at;
    }
    let retry = usize::from(attempt)
        .checked_sub(1)
        .and_then(|index| RETRY_HOURS.get(index));
    match retry {
        Some(hours) => (first_failed_at + Duration::hours(*hours)).min(grace_ends_at),
        None => grace_ends_at,
    }
}

/// The end of the grace period that starts with a failure at `first_failed_at`.
pub fn grace_end(first_failed_at: DateTime<Utc>) -> DateTime<Utc> {
    first_failed_at + Duration::hours(GRACE_HOURS)
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    fn at(d: u32, h: u32, mi: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2027, 1, d, h, mi, 0).unwrap()
    }

    /// An active pass whose period ends on 5 January 10:00.
    fn active() -> PassState {
        PassState {
            status: Status::Active,
            renewal_enabled: true,
            period_end: at(5, 10, 0),
            attempt: 0,
            first_failed_at: None,
            grace_ends_at: None,
            next_attempt_at: at(5, 10, 0),
            pending_attempt: false,
        }
    }

    /// A pass in grace after attempt `attempt` was declined at `first_failed_at` (5 January
    /// 10:00:03); `next` is the time of the next charge.
    fn grace(attempt: u8) -> PassState {
        let failed = at(5, 10, 3);
        PassState {
            status: Status::Grace,
            renewal_enabled: true,
            period_end: at(5, 10, 0),
            attempt,
            first_failed_at: Some(failed),
            grace_ends_at: Some(grace_end(failed)),
            next_attempt_at: next_attempt_after_decline(failed, grace_end(failed), attempt, true),
            pending_attempt: false,
        }
    }

    #[test]
    fn nothing_is_due_before_the_period_ends() {
        assert_eq!(next_step(&active(), at(5, 9, 59)), Step::Wait);
    }

    #[test]
    fn the_first_charge_is_made_at_the_period_end() {
        assert_eq!(
            next_step(&active(), at(5, 10, 0)),
            Step::Charge { attempt: 1 }
        );
        assert_eq!(
            next_step(&active(), at(6, 9, 59)),
            Step::Charge { attempt: 1 }
        );
    }

    #[test]
    fn a_charge_more_than_24_hours_late_is_not_made_and_the_pass_expires() {
        assert_eq!(next_step(&active(), at(6, 10, 0)), Step::Expire);
        assert_eq!(next_step(&active(), at(20, 10, 0)), Step::Expire);
    }

    #[test]
    fn without_renewal_the_pass_expires_at_the_period_end_without_a_charge() {
        let mut state = active();
        state.renewal_enabled = false;
        assert_eq!(next_step(&state, at(5, 9, 59)), Step::Wait);
        assert_eq!(next_step(&state, at(5, 10, 0)), Step::Expire);
    }

    #[test]
    fn the_retries_are_24_48_and_71_hours_after_the_first_failure() {
        let failed = at(5, 10, 3);
        let first = grace(1);
        assert_eq!(first.next_attempt_at, failed + Duration::hours(24));
        assert_eq!(next_step(&first, at(6, 10, 2)), Step::Wait);
        assert_eq!(next_step(&first, at(6, 10, 3)), Step::Charge { attempt: 2 });
        let second = grace(2);
        assert_eq!(second.next_attempt_at, failed + Duration::hours(48));
        assert_eq!(
            next_step(&second, at(7, 10, 3)),
            Step::Charge { attempt: 3 }
        );
        let third = grace(3);
        assert_eq!(third.next_attempt_at, failed + Duration::hours(71));
        assert_eq!(next_step(&third, at(8, 9, 2)), Step::Wait);
        assert_eq!(next_step(&third, at(8, 9, 3)), Step::Charge { attempt: 4 });
    }

    #[test]
    fn after_the_last_retry_only_the_expiry_at_the_grace_end_remains() {
        let last = grace(4);
        let end = last.grace_ends_at.unwrap();
        assert_eq!(end, at(8, 10, 3));
        assert_eq!(last.next_attempt_at, end);
        assert_eq!(next_step(&last, end - Duration::seconds(1)), Step::Wait);
        assert_eq!(next_step(&last, end), Step::Expire);
    }

    #[test]
    fn the_grace_end_expires_the_pass_whatever_attempt_was_due() {
        assert_eq!(next_step(&grace(1), at(8, 10, 3)), Step::Expire);
        assert_eq!(next_step(&grace(2), at(30, 0, 0)), Step::Expire);
    }

    #[test]
    fn a_cancelled_pass_in_grace_makes_no_more_charges_and_expires_at_the_grace_end() {
        let mut state = grace(1);
        state.renewal_enabled = false;
        state.next_attempt_at = state.grace_ends_at.unwrap();
        assert_eq!(next_step(&state, at(6, 10, 3)), Step::Wait);
        assert_eq!(next_step(&state, at(7, 10, 3)), Step::Wait);
        assert_eq!(next_step(&state, at(8, 10, 3)), Step::Expire);
    }

    #[test]
    fn a_pending_attempt_is_looked_up_and_blocks_the_next_attempt() {
        let mut state = active();
        state.attempt = 1;
        state.pending_attempt = true;
        assert_eq!(next_step(&state, at(5, 10, 1)), Step::Lookup);
        let mut state = grace(2);
        state.pending_attempt = true;
        assert_eq!(next_step(&state, at(7, 10, 4)), Step::Lookup);
    }

    #[test]
    fn a_pending_attempt_past_its_deadline_expires_the_pass() {
        // Attempt 1 unknown, 24 hours after the period end: no further wait.
        let mut state = active();
        state.attempt = 1;
        state.pending_attempt = true;
        assert_eq!(next_step(&state, at(6, 10, 0)), Step::Expire);
        // Last retry unknown at the grace end.
        let mut state = grace(4);
        state.pending_attempt = true;
        assert_eq!(
            next_step(&state, state.grace_ends_at.unwrap()),
            Step::Expire
        );
    }

    #[test]
    fn an_expired_pass_does_nothing_except_look_up_a_pending_attempt_for_a_late_approval() {
        let mut state = grace(4);
        state.status = Status::Expired;
        state.renewal_enabled = false;
        assert_eq!(next_step(&state, at(20, 0, 0)), Step::Wait);
        state.pending_attempt = true;
        assert_eq!(next_step(&state, at(20, 0, 0)), Step::Lookup);
    }

    #[test]
    fn decline_schedules_follow_the_first_failure_and_never_pass_the_grace_end() {
        let failed = at(5, 10, 3);
        let end = grace_end(failed);
        let hours = |a| next_attempt_after_decline(failed, end, a, true) - failed;
        assert_eq!(hours(1), Duration::hours(24));
        assert_eq!(hours(2), Duration::hours(48));
        assert_eq!(hours(3), Duration::hours(71));
        assert_eq!(next_attempt_after_decline(failed, end, 4, true), end);
        // Renewal off: no further charge, only the expiry.
        for attempt in 1..=4 {
            assert_eq!(next_attempt_after_decline(failed, end, attempt, false), end);
        }
    }
}
