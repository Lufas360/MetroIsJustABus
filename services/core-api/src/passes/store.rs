//! Renewal storage (PAS-005..010, PAS-017; research R6, R9, R13): the lease on a pass, the
//! attempt rows and the decided steps. Every decided step is one transaction guarded by the
//! attempt still being `pending`, so a step that lost a race changes nothing and a repeat
//! after a crash is safe. The payment call is never inside a transaction. The card is read
//! only by [`card`] and never logged.

use std::time::Duration;

use chrono::{DateTime, Utc};
use contracts::{
    Envelope,
    core_events::{PassRenewal, RenewalOutcome, pass_event_id},
};
use sqlx::PgPool;
use uuid::Uuid;

use super::{
    period,
    step::{self, PassState, Status},
};
use crate::outbox;

/// Namespace of the idempotency keys of renewal charges. Never change it.
pub const ATTEMPT_NAMESPACE: Uuid = Uuid::from_u128(0x6d65_7472_6f69_7361_6275_7300_0011_0002);

/// The idempotency key of the charge of one attempt of one period of one pass (research R6):
/// the same attempt always sends the same request, so the provider records one charge.
pub fn attempt_key(ticket_id: Uuid, period_no: i32, attempt: u8) -> Uuid {
    let mut name = Vec::with_capacity(21);
    name.extend_from_slice(ticket_id.as_bytes());
    name.extend_from_slice(&period_no.to_be_bytes());
    name.push(attempt);
    Uuid::new_v5(&ATTEMPT_NAMESPACE, &name)
}

/// A monthly pass's renewal state, without the card.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct PassRow {
    pub ticket_id: Uuid,
    pub account_id: Uuid,
    pub anchor_at: DateTime<Utc>,
    pub period_no: i32,
    pub period_end: DateTime<Utc>,
    pub status: String,
    pub renewal_enabled: bool,
    pub attempt: i32,
    pub first_failed_at: Option<DateTime<Utc>>,
    pub grace_ends_at: Option<DateTime<Utc>>,
    pub next_attempt_at: DateTime<Utc>,
}

const PASS_COLUMNS: &str = "ticket_id, account_id, anchor_at, period_no, period_end, status,
    renewal_enabled, attempt, first_failed_at, grace_ends_at, next_attempt_at";

impl PassRow {
    pub fn status(&self) -> Status {
        match self.status.as_str() {
            "grace" => Status::Grace,
            "expired" => Status::Expired,
            _ => Status::Active,
        }
    }

    /// The input of the pure step decision.
    pub fn state(&self, pending_attempt: bool) -> PassState {
        PassState {
            status: self.status(),
            renewal_enabled: self.renewal_enabled,
            period_end: self.period_end,
            attempt: u8::try_from(self.attempt).unwrap_or(step::LAST_ATTEMPT),
            first_failed_at: self.first_failed_at,
            grace_ends_at: self.grace_ends_at,
            next_attempt_at: self.next_attempt_at,
            pending_attempt,
        }
    }
}

/// A renewal charge: its key is [`attempt_key`] of the pass, period and attempt.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct AttemptRow {
    pub id: Uuid,
    pub ticket_id: Uuid,
    pub period_no: i32,
    pub attempt: i32,
    pub amount_cents: i32,
    pub created_at: DateTime<Utc>,
}

const ATTEMPT_COLUMNS: &str = "id, ticket_id, period_no, attempt, amount_cents, created_at";

/// What a decided step did to the stored state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    /// The step was applied and, where the state machine says so, announced.
    Done,
    /// A decline was applied and `retry_scheduled` was announced.
    Retry,
    /// An approval that cannot extend the pass (it expired, or the period moved on): the
    /// attempt is recorded as `late_approved` for staff follow-up and nothing else changes.
    Late,
    /// The pass had no state to change (an expired pass): the attempt was only settled.
    Settled,
    /// Another actor decided the attempt first; nothing changed.
    Stale,
}

fn event_error(error: platform::BoxError) -> sqlx::Error {
    match error.downcast::<sqlx::Error>() {
        Ok(error) => *error,
        Err(other) => sqlx::Error::Protocol(format!("outbox: {other}")),
    }
}

/// The passes with something due, oldest first: a step is due when `next_attempt_at` has
/// passed, and a pass with an attempt still `pending` is always listed so its outcome is
/// looked up whatever else is scheduled (an expired pass, or one the passenger cancelled
/// while the charge was unknown).
pub async fn due(db: &PgPool, now: DateTime<Utc>, limit: i64) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT p.ticket_id FROM pass_renewals p
         WHERE (p.status <> 'expired' AND p.next_attempt_at <= $1)
            OR EXISTS (
                  SELECT 1 FROM renewal_attempts a
                  WHERE a.ticket_id = p.ticket_id AND a.state = 'pending')
         ORDER BY p.next_attempt_at, p.ticket_id LIMIT $2",
    )
    .bind(now)
    .bind(limit)
    .fetch_all(db)
    .await
}

/// Takes the single-flight lease on a pass. `None` means another actor holds an unexpired
/// lease (or the pass does not exist).
pub async fn claim(
    db: &PgPool,
    ticket_id: Uuid,
    lease: Duration,
) -> Result<Option<PassRow>, sqlx::Error> {
    let millis = i64::try_from(lease.as_millis()).unwrap_or(i64::MAX);
    sqlx::query_as::<_, PassRow>(&format!(
        "UPDATE pass_renewals SET lease_until = now() + $2::bigint * interval '1 millisecond'
         WHERE ticket_id = $1 AND (lease_until IS NULL OR lease_until < now())
         RETURNING {PASS_COLUMNS}"
    ))
    .bind(ticket_id)
    .bind(millis)
    .fetch_optional(db)
    .await
}

pub async fn release(db: &PgPool, ticket_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE pass_renewals SET lease_until = NULL WHERE ticket_id = $1")
        .bind(ticket_id)
        .execute(db)
        .await?;
    Ok(())
}

/// The attempt of this pass whose outcome is not known, if any.
pub async fn pending_attempt(
    db: &PgPool,
    ticket_id: Uuid,
) -> Result<Option<AttemptRow>, sqlx::Error> {
    sqlx::query_as::<_, AttemptRow>(&format!(
        "SELECT {ATTEMPT_COLUMNS} FROM renewal_attempts
         WHERE ticket_id = $1 AND state = 'pending' ORDER BY created_at, attempt LIMIT 1"
    ))
    .bind(ticket_id)
    .fetch_optional(db)
    .await
}

/// Switches renewal off for the pass `ticket_id` of `account_id`: the card is erased and the
/// next step becomes the end of what was paid, or the grace end while retrying. `true` when
/// the pass is now (or already was) cancelled; `false` for a pass that is not the account's,
/// not a monthly pass, or expired. One guarded statement, safe under any race with the job.
pub async fn cancel(db: &PgPool, account_id: Uuid, ticket_id: Uuid) -> Result<bool, sqlx::Error> {
    let changed = sqlx::query(
        "UPDATE pass_renewals
         SET renewal_enabled = false, card_number = NULL, updated_at = now(),
             next_attempt_at = CASE WHEN status = 'grace' THEN grace_ends_at ELSE period_end END
         WHERE ticket_id = $1 AND account_id = $2 AND status <> 'expired' AND renewal_enabled",
    )
    .bind(ticket_id)
    .bind(account_id)
    .execute(db)
    .await?
    .rows_affected();
    if changed == 1 {
        return Ok(true);
    }
    let already: Option<(String, bool)> = sqlx::query_as(
        "SELECT status, renewal_enabled FROM pass_renewals WHERE ticket_id = $1 AND account_id = $2",
    )
    .bind(ticket_id)
    .bind(account_id)
    .fetch_optional(db)
    .await?;
    Ok(matches!(already, Some((status, false)) if status != "expired"))
}

/// Whether the account that owns the pass has been disabled (PAS-016): a disabled account is
/// never charged, so its pass is treated as having renewal switched off.
pub async fn account_disabled(db: &PgPool, account_id: Uuid) -> Result<bool, sqlx::Error> {
    Ok(
        sqlx::query_scalar("SELECT disabled_at IS NOT NULL FROM accounts WHERE id = $1")
            .bind(account_id)
            .fetch_optional(db)
            .await?
            .unwrap_or(true),
    )
}

/// Stores the switch-off for a pass whose account was disabled (PAS-016), as `cancel` does for
/// the owner: the card is erased and the next step becomes the end of what was paid, or the
/// grace end while retrying. Without it the job would only decide in memory, so a later decline
/// would still announce a retry and `due` would list the idle pass on every tick. One guarded
/// statement, safe under any race with the job.
///
/// Staff voiding a ticket (010f) uses it too, inside the transaction that voids.
pub async fn disable_renewal(
    db: impl sqlx::PgExecutor<'_>,
    ticket_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE pass_renewals
         SET renewal_enabled = false, card_number = NULL, updated_at = now(),
             next_attempt_at = CASE WHEN status = 'grace' THEN grace_ends_at ELSE period_end END
         WHERE ticket_id = $1 AND status <> 'expired' AND renewal_enabled",
    )
    .bind(ticket_id)
    .execute(db)
    .await?;
    Ok(())
}

/// The card kept for this pass's renewal. Used only to build the charge request.
pub async fn card(db: &PgPool, ticket_id: Uuid) -> Result<Option<String>, sqlx::Error> {
    Ok(
        sqlx::query_scalar("SELECT card_number FROM pass_renewals WHERE ticket_id = $1")
            .bind(ticket_id)
            .fetch_optional(db)
            .await?
            .flatten(),
    )
}

/// Records that `attempt` of the pass's current period is about to be charged, with the
/// price of the pass's type. `None` means a row for that attempt already exists and is not
/// this actor's to charge (a repeat after a crash is found as `pending` and looked up).
pub async fn begin_attempt(
    db: &PgPool,
    pass: &PassRow,
    attempt: u8,
    now: DateTime<Utc>,
) -> Result<Option<AttemptRow>, sqlx::Error> {
    sqlx::query_as::<_, AttemptRow>(&format!(
        "INSERT INTO renewal_attempts (id, ticket_id, period_no, attempt, amount_cents, state,
                                       created_at)
         SELECT $1, t.id, $3, $4, tt.price_cents, 'pending', $5
         FROM tickets t JOIN ticket_types tt ON tt.id = t.ticket_type_id WHERE t.id = $2
         ON CONFLICT (ticket_id, period_no, attempt) DO NOTHING
         RETURNING {ATTEMPT_COLUMNS}"
    ))
    .bind(attempt_key(pass.ticket_id, pass.period_no, attempt))
    .bind(pass.ticket_id)
    .bind(pass.period_no)
    .bind(i32::from(attempt))
    .bind(now)
    .fetch_optional(db)
    .await
}

#[derive(sqlx::FromRow)]
struct Locked {
    account_id: Uuid,
    anchor_at: DateTime<Utc>,
    period_no: i32,
    status: String,
    renewal_enabled: bool,
    attempt: i32,
    first_failed_at: Option<DateTime<Utc>>,
    grace_ends_at: Option<DateTime<Utc>>,
}

async fn lock_pass(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    ticket_id: Uuid,
) -> Result<Locked, sqlx::Error> {
    sqlx::query_as::<_, Locked>(
        "SELECT account_id, anchor_at, period_no, status, renewal_enabled, attempt,
                first_failed_at, grace_ends_at
         FROM pass_renewals WHERE ticket_id = $1 FOR UPDATE",
    )
    .bind(ticket_id)
    .fetch_one(&mut **tx)
    .await
}

/// Settles `attempt` from `pending` to `state`. `false` means it was no longer pending.
async fn settle(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    attempt: &AttemptRow,
    state: &str,
    charge_id: Option<Uuid>,
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let changed = sqlx::query(
        "UPDATE renewal_attempts SET state = $2, charge_id = $3, decided_at = $4
         WHERE id = $1 AND state = 'pending'",
    )
    .bind(attempt.id)
    .bind(state)
    .bind(charge_id)
    .bind(now)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    Ok(changed == 1)
}

async fn announce(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    ticket_id: Uuid,
    account_id: Uuid,
    period_no: i32,
    attempt: i32,
    outcome: RenewalOutcome,
    next_attempt_at: Option<DateTime<Utc>>,
) -> Result<(), sqlx::Error> {
    let attempt = u8::try_from(attempt).unwrap_or(step::LAST_ATTEMPT);
    let event = Envelope::with_id(
        pass_event_id(
            ticket_id,
            u32::try_from(period_no).unwrap_or(0),
            attempt,
            outcome,
        ),
        PassRenewal {
            ticket_id,
            account_id,
            attempt,
            outcome,
            next_attempt_at,
        },
    );
    outbox::enqueue(tx, &event).await.map_err(event_error)
}

/// An approved charge: the next period starts where the last one ended, with no gap and no
/// overlap, and `renewed` is announced in the same transaction. Renewal switched off in the
/// meantime does not discard a payment that was approved (PAS-018): the period is granted
/// and the pass simply does not renew again. An approval for a pass that has expired, or
/// for a period that is no longer current, only records `late_approved` (research R9).
pub async fn complete_approved(
    db: &PgPool,
    attempt: &AttemptRow,
    charge_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Applied, sqlx::Error> {
    let mut tx = db.begin().await?;
    let pass = lock_pass(&mut tx, attempt.ticket_id).await?;
    if pass.status == "expired" || pass.period_no != attempt.period_no {
        let moved = settle(&mut tx, attempt, "late_approved", Some(charge_id), now).await?;
        tx.commit().await?;
        return Ok(if moved { Applied::Late } else { Applied::Stale });
    }
    if !settle(&mut tx, attempt, "approved", Some(charge_id), now).await? {
        tx.rollback().await?;
        return Ok(Applied::Stale);
    }
    let period_no = pass.period_no + 1;
    let end = period::period_end(pass.anchor_at, u32::try_from(period_no).unwrap_or(u32::MAX));
    sqlx::query(
        "UPDATE pass_renewals SET period_no = $2, period_end = $3, status = 'active', attempt = 0,
                first_failed_at = NULL, grace_ends_at = NULL, next_attempt_at = $3,
                updated_at = now()
         WHERE ticket_id = $1",
    )
    .bind(attempt.ticket_id)
    .bind(period_no)
    .bind(end)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE tickets SET valid_until = $2 WHERE id = $1")
        .bind(attempt.ticket_id)
        .bind(end)
        .execute(&mut *tx)
        .await?;
    announce(
        &mut tx,
        attempt.ticket_id,
        pass.account_id,
        attempt.period_no,
        attempt.attempt,
        RenewalOutcome::Renewed,
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(Applied::Done)
}

/// A declined (or never recorded) charge. Attempt 1 starts the grace period and the pass
/// stays valid until its end; each decline schedules the next retry, announced as
/// `retry_scheduled`; the decline of the last retry only waits for the expiry at the grace
/// end. With renewal switched off no retry is scheduled or announced (PAS-008).
pub async fn complete_declined(
    db: &PgPool,
    attempt: &AttemptRow,
    state: &str,
    now: DateTime<Utc>,
) -> Result<Applied, sqlx::Error> {
    let mut tx = db.begin().await?;
    let pass = lock_pass(&mut tx, attempt.ticket_id).await?;
    if !settle(&mut tx, attempt, state, None, now).await? {
        tx.rollback().await?;
        return Ok(Applied::Stale);
    }
    if pass.status == "expired" || pass.period_no != attempt.period_no {
        tx.commit().await?;
        return Ok(Applied::Settled);
    }
    let (first_failed_at, grace_ends_at) = match (pass.first_failed_at, pass.grace_ends_at) {
        (Some(first), Some(end)) => (first, end),
        _ => (now, step::grace_end(now)),
    };
    let next = step::next_attempt_after_decline(
        first_failed_at,
        grace_ends_at,
        u8::try_from(attempt.attempt).unwrap_or(step::LAST_ATTEMPT),
        pass.renewal_enabled,
    );
    sqlx::query(
        "UPDATE pass_renewals SET status = 'grace', attempt = $2, first_failed_at = $3,
                grace_ends_at = $4, next_attempt_at = $5, updated_at = now()
         WHERE ticket_id = $1",
    )
    .bind(attempt.ticket_id)
    .bind(attempt.attempt)
    .bind(first_failed_at)
    .bind(grace_ends_at)
    .bind(next)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE tickets SET valid_until = $2 WHERE id = $1")
        .bind(attempt.ticket_id)
        .bind(grace_ends_at)
        .execute(&mut *tx)
        .await?;
    let retry = pass.renewal_enabled && attempt.attempt < i32::from(step::LAST_ATTEMPT);
    if retry {
        announce(
            &mut tx,
            attempt.ticket_id,
            pass.account_id,
            attempt.period_no,
            attempt.attempt,
            RenewalOutcome::RetryScheduled,
            Some(next),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(if retry { Applied::Retry } else { Applied::Done })
}

/// The pass stops being valid: at the end of a paid period with renewal off, at the end of
/// the renewal window with no charge, or at the end of the grace period. Its validity already
/// ends then, so `valid_until` is not touched. The card is erased and `expired` announced
/// with the last attempt made (0 when none was). A `pending` attempt stays `pending` so a late
/// approval can still be recorded.
pub async fn expire(db: &PgPool, ticket_id: Uuid) -> Result<Applied, sqlx::Error> {
    let mut tx = db.begin().await?;
    let pass = lock_pass(&mut tx, ticket_id).await?;
    if pass.status == "expired" {
        tx.rollback().await?;
        return Ok(Applied::Stale);
    }
    sqlx::query(
        "UPDATE pass_renewals SET status = 'expired', renewal_enabled = false, card_number = NULL,
                updated_at = now()
         WHERE ticket_id = $1",
    )
    .bind(ticket_id)
    .execute(&mut *tx)
    .await?;
    announce(
        &mut tx,
        ticket_id,
        pass.account_id,
        pass.period_no,
        pass.attempt,
        RenewalOutcome::Expired,
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(Applied::Done)
}
