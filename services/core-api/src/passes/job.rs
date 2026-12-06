//! The renewal job (PAS-005..010, PAS-016; research R6 to R9, R12, R13). [`renew_once`] takes
//! the passes with a step due, claims each with a lease, and decides one step with the pure
//! [`step::next_step`]: charge, look up an unknown charge, or expire. The payment call is made
//! outside any transaction with the key of the attempt, so a repeated or concurrent run sends
//! the identical request and the provider records one charge. The time is an argument: tests
//! pass the instant they want, production passes `Utc::now()`.

use chrono::{DateTime, Utc};
use contracts::payment::ChargeRequest;
use uuid::Uuid;

use super::{
    step::{self, Step},
    store::{self, Applied, AttemptRow, PassRow},
};
use crate::{
    AppState,
    purchase::payment::{ChargeOutcome, LookupOutcome},
};

/// Passes examined per run.
const BATCH: i64 = 50;

/// What one run did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    /// Charges approved: a new period was granted.
    pub renewed: usize,
    /// Charges declined: the pass is in grace and `retry_scheduled` was announced.
    pub retries: usize,
    /// Charges declined with no retry to announce (last retry, or renewal switched off).
    pub declined: usize,
    /// Passes expired.
    pub expired: usize,
    /// Approvals found too late to extend an expired pass.
    pub late: usize,
    /// Passes looked at and left as they were: not due, outcome still unknown, provider down.
    pub left: usize,
    /// Passes skipped because another actor holds the lease.
    pub busy: usize,
}

enum Outcome {
    Renewed,
    Retry,
    Declined,
    Expired,
    Late,
    Left,
}

/// One run over the passes with a step due at `now`.
pub async fn renew_once(state: &AppState, now: DateTime<Utc>) -> Result<Report, sqlx::Error> {
    let ids = store::due(&state.db, now, BATCH).await?;
    let mut report = Report::default();
    for id in ids {
        // The claim, not the scan above, is what serializes actors.
        let Some(pass) = store::claim(&state.db, id, state.passes.renewal_lease).await? else {
            report.busy += 1;
            continue;
        };
        let result = process(state, &pass, now).await;
        let released = store::release(&state.db, id).await;
        match result {
            Ok(Outcome::Renewed) => report.renewed += 1,
            Ok(Outcome::Retry) => report.retries += 1,
            Ok(Outcome::Declined) => report.declined += 1,
            Ok(Outcome::Expired) => report.expired += 1,
            Ok(Outcome::Late) => report.late += 1,
            Ok(Outcome::Left) => report.left += 1,
            Err(error) => {
                tracing::warn!(ticket_id = %id, %error, "cannot renew pass");
                report.left += 1;
            }
        }
        if let Err(error) = released {
            tracing::warn!(ticket_id = %id, %error, "cannot release pass lease");
        }
    }
    Ok(report)
}

async fn process(
    state: &AppState,
    pass: &PassRow,
    now: DateTime<Utc>,
) -> Result<Outcome, sqlx::Error> {
    let pending = store::pending_attempt(&state.db, pass.ticket_id).await?;
    let mut pass_state = pass.state(pending.is_some());
    // A disabled (or missing) account is never charged: its pass runs to the end of what was
    // paid, or of the grace period, and expires (PAS-016). The switch-off is stored, so a later
    // decline schedules and announces no retry and the idle pass is not due on every tick. An
    // unresolved charge is still looked up, so a payment that was approved is not discarded
    // (PAS-018).
    if pass_state.renewal_enabled && store::account_disabled(&state.db, pass.account_id).await? {
        store::disable_renewal(&state.db, pass.ticket_id).await?;
        pass_state.renewal_enabled = false;
        pass_state.next_attempt_at = match pass_state.status {
            step::Status::Grace => pass_state
                .grace_ends_at
                .unwrap_or(pass_state.next_attempt_at),
            _ => pass_state.period_end,
        };
    }
    match step::next_step(&pass_state, now) {
        Step::Wait => Ok(Outcome::Left),
        Step::Expire => match store::expire(&state.db, pass.ticket_id).await? {
            Applied::Done | Applied::Retry => Ok(Outcome::Expired),
            _ => Ok(Outcome::Left),
        },
        Step::Lookup => match pending {
            Some(attempt) => lookup(state, &attempt, now).await,
            None => Ok(Outcome::Left),
        },
        Step::Charge { attempt } => charge(state, pass, attempt, now).await,
    }
}

async fn charge(
    state: &AppState,
    pass: &PassRow,
    attempt: u8,
    now: DateTime<Utc>,
) -> Result<Outcome, sqlx::Error> {
    let Some(card) = store::card(&state.db, pass.ticket_id).await? else {
        tracing::warn!(ticket_id = %pass.ticket_id, "renewing pass has no card; not charging");
        return Ok(Outcome::Left);
    };
    // A row already there is `pending` (a crash after this insert): the next run finds and
    // looks it up, it is not charged from here.
    let Some(row) = store::begin_attempt(&state.db, pass, attempt, now).await? else {
        return Ok(Outcome::Left);
    };
    let request = ChargeRequest {
        idempotency_key: row.id,
        amount_cents: i64::from(row.amount_cents),
        currency: "EUR".to_owned(),
        card_number: card,
        description: format!(
            "pass renewal {} period {} attempt {}",
            pass.ticket_id, row.period_no, row.attempt
        ),
    };
    match state.payment.charge(&request).await {
        ChargeOutcome::Approved { charge_id } => approved(state, &row, charge_id, now).await,
        ChargeOutcome::Declined => declined(state, &row, "declined", now).await,
        ChargeOutcome::Conflict | ChargeOutcome::Rejected => {
            tracing::error!(attempt_id = %row.id, "payment provider refused a renewal charge");
            Ok(Outcome::Left)
        }
        ChargeOutcome::Unknown => Ok(Outcome::Left),
    }
}

/// Asks the provider what became of a pending attempt, as 006's reconciler does for an order.
async fn lookup(
    state: &AppState,
    attempt: &AttemptRow,
    now: DateTime<Utc>,
) -> Result<Outcome, sqlx::Error> {
    match state.payment.lookup(attempt.id).await {
        LookupOutcome::Approved { charge_id } => approved(state, attempt, charge_id, now).await,
        LookupOutcome::Declined => declined(state, attempt, "declined", now).await,
        LookupOutcome::NotRecorded => {
            let age = now.signed_duration_since(attempt.created_at);
            let stuck = chrono::Duration::from_std(state.purchase.pending_stuck)
                .unwrap_or(chrono::Duration::MAX);
            if age <= stuck {
                Ok(Outcome::Left)
            } else {
                declined(state, attempt, "failed", now).await
            }
        }
        LookupOutcome::Unknown => Ok(Outcome::Left),
    }
}

async fn approved(
    state: &AppState,
    attempt: &AttemptRow,
    charge_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Outcome, sqlx::Error> {
    Ok(
        match store::complete_approved(&state.db, attempt, charge_id, now).await? {
            Applied::Done | Applied::Retry => Outcome::Renewed,
            Applied::Late => {
                // For staff follow-up: no refund exists, and the pass is not extended.
                tracing::warn!(
                    ticket_id = %attempt.ticket_id,
                    attempt_id = %attempt.id,
                    "charge approved after the pass expired; recorded as late_approved"
                );
                Outcome::Late
            }
            Applied::Settled | Applied::Stale => Outcome::Left,
        },
    )
}

async fn declined(
    state: &AppState,
    attempt: &AttemptRow,
    settled_as: &str,
    now: DateTime<Utc>,
) -> Result<Outcome, sqlx::Error> {
    Ok(
        match store::complete_declined(&state.db, attempt, settled_as, now).await? {
            Applied::Retry => Outcome::Retry,
            Applied::Done => Outcome::Declined,
            Applied::Late | Applied::Settled | Applied::Stale => Outcome::Left,
        },
    )
}

/// Runs [`renew_once`] forever. A database error only delays the next run, like the
/// purchase reconciler, so the service keeps serving when the database is briefly down.
pub async fn run(state: AppState) {
    loop {
        match renew_once(&state, Utc::now()).await {
            Ok(report) if report != Report::default() => {
                tracing::debug!(?report, "pass renewal run");
            }
            Ok(_) => {}
            Err(error) => tracing::warn!(%error, "pass renewal failed; retrying"),
        }
        tokio::time::sleep(state.passes.renewal_interval).await;
    }
}
