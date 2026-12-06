//! The purchase saga (FR-19): order primitives and the charge and issue steps. Every
//! transition is one guarded `UPDATE ... WHERE state = <expected>`, so a step that lost a
//! race changes zero rows and is safe to repeat after a crash. Only one actor works on an
//! order at a time, through a lease (research R4), and the provider is idempotent on the
//! key as a second line of defence. The card number is never logged; it is stored only for
//! an open monthly-pass order (and then its renewal row) so the pass can renew (011
//! research R3).

use std::time::Duration;

use chrono::{DateTime, Utc};
use contracts::{
    Envelope,
    api::{FailureReason, OrderResponse, OrderState},
    core_events::TicketIssued,
    payment::ChargeRequest,
};
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use sqlx::PgPool;
use sqlx::Row;
use uuid::Uuid;

use super::payment::ChargeOutcome;
use crate::passes::period;
use crate::{AppState, http::is_unique_violation, outbox};

/// Namespace of the deterministic `core.v1.ticket.issued` event ids: the event id is the
/// UUIDv5 of the ticket id, so republishing the same ticket reuses the id and JetStream and
/// the consumers' inboxes drop the duplicate (research R9). Never change it.
pub const TICKET_EVENT_NAMESPACE: Uuid = Uuid::from_u128(0x6d65_7472_6f69_7361_6275_7300_0006_0001);

/// The event id of the ticket-issued event for `ticket_id`.
pub fn ticket_event_id(ticket_id: Uuid) -> Uuid {
    Uuid::new_v5(&TICKET_EVENT_NAMESPACE, ticket_id.as_bytes())
}

/// An order with its ticket id, when one exists.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct OrderRow {
    pub id: Uuid,
    pub account_id: Uuid,
    pub ticket_type_id: String,
    pub amount_cents: i32,
    pub currency: String,
    pub request_fingerprint: Vec<u8>,
    pub state: String,
    pub failure_reason: Option<String>,
    pub charge_id: Option<Uuid>,
    pub lease_until: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub ticket_id: Option<Uuid>,
}

const SELECT_WITH_TICKET: &str = "SELECT o.id, o.account_id, o.ticket_type_id, o.amount_cents,
    o.currency, o.request_fingerprint, o.state, o.failure_reason, o.charge_id, o.lease_until,
    o.created_at, o.updated_at, t.id AS ticket_id
    FROM orders o LEFT JOIN tickets t ON t.order_id = o.id";

pub fn state_name(state: OrderState) -> &'static str {
    match state {
        OrderState::Pending => "pending",
        OrderState::Paid => "paid",
        OrderState::Issued => "issued",
        OrderState::Failed => "failed",
    }
}

pub fn parse_state(text: &str) -> Option<OrderState> {
    match text {
        "pending" => Some(OrderState::Pending),
        "paid" => Some(OrderState::Paid),
        "issued" => Some(OrderState::Issued),
        "failed" => Some(OrderState::Failed),
        _ => None,
    }
}

fn reason_name(reason: FailureReason) -> &'static str {
    match reason {
        FailureReason::CardDeclined => "card_declined",
        FailureReason::PaymentNotRecorded => "payment_not_recorded",
    }
}

fn parse_reason(text: &str) -> Option<FailureReason> {
    match text {
        "card_declined" => Some(FailureReason::CardDeclined),
        "payment_not_recorded" => Some(FailureReason::PaymentNotRecorded),
        _ => None,
    }
}

impl OrderRow {
    pub fn order_state(&self) -> Option<OrderState> {
        parse_state(&self.state)
    }

    /// True for `issued` and `failed`, which never change again for the key.
    pub fn is_final(&self) -> bool {
        matches!(self.state.as_str(), "issued" | "failed")
    }

    /// The wire form; `None` only if the stored state or reason is unknown.
    pub fn to_response(&self) -> Option<OrderResponse> {
        Some(OrderResponse {
            order_id: self.id,
            state: self.order_state()?,
            ticket_type_id: self.ticket_type_id.clone(),
            amount_cents: i64::from(self.amount_cents),
            currency: self.currency.clone(),
            ticket_id: self.ticket_id,
            failure_reason: match &self.failure_reason {
                Some(text) => Some(parse_reason(text)?),
                None => None,
            },
            created_at: self.created_at,
            updated_at: self.updated_at,
        })
    }
}

/// HMAC-SHA-256 over the account, the ticket type and the whole card number (research R2),
/// keyed with `PURCHASE_FINGERPRINT_SECRET`. The key stops anyone holding only the database
/// from guessing a card number by hashing candidates, and the card number never leaves this
/// digest. Variable-length fields are length-prefixed so two requests cannot collide by
/// shifting bytes between fields.
pub fn fingerprint(
    secret: &[u8],
    account_id: Uuid,
    ticket_type_id: &str,
    card_number: &str,
) -> Vec<u8> {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("HMAC accepts any key length");
    mac.update(account_id.as_bytes());
    for field in [ticket_type_id, card_number] {
        mac.update(&(field.len() as u64).to_be_bytes());
        mac.update(field.as_bytes());
    }
    mac.finalize().into_bytes().to_vec()
}

/// Result of [`create_or_load`].
#[derive(Debug)]
pub enum Created {
    /// This call created the order.
    New(OrderRow),
    /// The key already had an order from the same account and the same content.
    Existing(OrderRow),
    /// The key belongs to another account, or was used with different content.
    Conflict,
    /// The ticket type does not exist or is not active, and the key is new.
    UnknownType,
}

pub async fn load(db: &PgPool, id: Uuid) -> Result<Option<OrderRow>, sqlx::Error> {
    sqlx::query_as::<_, OrderRow>(&format!("{SELECT_WITH_TICKET} WHERE o.id = $1"))
        .bind(id)
        .fetch_optional(db)
        .await
}

fn classify(row: OrderRow, account_id: Uuid, fingerprint: &[u8]) -> Created {
    if row.account_id != account_id || row.request_fingerprint != fingerprint {
        Created::Conflict
    } else {
        Created::Existing(row)
    }
}

/// Creates the order for `key`, or loads the existing one. The amount and currency are
/// read from `ticket_types` in the same statement, never from the request. Two concurrent
/// calls with one key create one row: the loser's insert does nothing and it loads the
/// winner's.
pub async fn create_or_load(
    db: &PgPool,
    account_id: Uuid,
    key: Uuid,
    ticket_type_id: &str,
    fingerprint: &[u8],
) -> Result<Created, sqlx::Error> {
    create_or_load_with_card(db, account_id, key, ticket_type_id, fingerprint, None).await
}

/// [`create_or_load`] that also keeps `card_number` on the order when the type is a monthly
/// pass, in the same statement, so a crash can never leave a monthly order without the card
/// its renewal needs (011 research R3). Other types never keep a card.
pub async fn create_or_load_with_card(
    db: &PgPool,
    account_id: Uuid,
    key: Uuid,
    ticket_type_id: &str,
    fingerprint: &[u8],
    card_number: Option<&str>,
) -> Result<Created, sqlx::Error> {
    if let Some(row) = load(db, key).await? {
        return Ok(classify(row, account_id, fingerprint));
    }
    let inserted = sqlx::query(
        "INSERT INTO orders (id, account_id, ticket_type_id, amount_cents, currency,
                             request_fingerprint, state, renewal_card)
         SELECT $1, $2, id, price_cents, currency, $4, 'pending',
                CASE WHEN kind = 'pass_monthly' THEN $5 END
         FROM ticket_types WHERE id = $3 AND active
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(key)
    .bind(account_id)
    .bind(ticket_type_id)
    .bind(fingerprint)
    .bind(card_number)
    .execute(db)
    .await?
    .rows_affected();
    match load(db, key).await? {
        Some(row) if inserted == 1 => Ok(Created::New(row)),
        Some(row) => Ok(classify(row, account_id, fingerprint)),
        None => Ok(Created::UnknownType),
    }
}

/// Takes the single-flight lease on a `pending` or `paid` order. `None` means the order is
/// final, missing, or another actor holds an unexpired lease.
pub async fn claim(
    db: &PgPool,
    id: Uuid,
    lease: Duration,
) -> Result<Option<OrderRow>, sqlx::Error> {
    let millis = i64::try_from(lease.as_millis()).unwrap_or(i64::MAX);
    sqlx::query_as::<_, OrderRow>(
        "UPDATE orders SET lease_until = now() + $2::bigint * interval '1 millisecond'
         WHERE id = $1 AND state IN ('pending', 'paid')
           AND (lease_until IS NULL OR lease_until < now())
         RETURNING id, account_id, ticket_type_id, amount_cents, currency, request_fingerprint,
                   state, failure_reason, charge_id, lease_until, created_at, updated_at,
                   NULL::uuid AS ticket_id",
    )
    .bind(id)
    .bind(millis)
    .fetch_optional(db)
    .await
}

pub async fn release(db: &PgPool, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE orders SET lease_until = NULL WHERE id = $1")
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

/// One guarded transition. `false` means the order was no longer in `from`: another actor
/// moved it, so the caller re-reads instead of assuming.
pub async fn transition(
    db: &PgPool,
    id: Uuid,
    from: OrderState,
    to: OrderState,
    charge_id: Option<Uuid>,
    reason: Option<FailureReason>,
) -> Result<bool, sqlx::Error> {
    let changed = sqlx::query(
        "UPDATE orders SET state = $3, charge_id = COALESCE($4, charge_id),
                           failure_reason = $5, updated_at = now(),
                           renewal_card = CASE WHEN $3 = 'failed' THEN NULL ELSE renewal_card END
         WHERE id = $1 AND state = $2",
    )
    .bind(id)
    .bind(state_name(from))
    .bind(state_name(to))
    .bind(charge_id)
    .bind(reason.map(reason_name))
    .execute(db)
    .await?
    .rows_affected();
    Ok(changed == 1)
}

/// Result of [`issue`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueOutcome {
    Issued,
    /// Another actor issued first (or the order is not `paid`); nothing was changed.
    NotIssued,
}

/// Issues the ticket of a `paid` order: inserts the ticket (one per order) and moves the
/// order to `issued` in one transaction (TP-011). A ticket is never created without a
/// recorded `charge_id`: the table constraint refuses `issued` without one.
pub async fn issue(db: &PgPool, order: &OrderRow) -> Result<IssueOutcome, sqlx::Error> {
    let mut tx = db.begin().await?;
    let ticket_id = Uuid::new_v4();
    let inserted = sqlx::query(
        "INSERT INTO tickets (id, order_id, account_id, ticket_type_id) VALUES ($1, $2, $3, $4)
         RETURNING issued_at",
    )
    .bind(ticket_id)
    .bind(order.id)
    .bind(order.account_id)
    .bind(&order.ticket_type_id)
    .fetch_one(&mut *tx)
    .await;
    let issued_at: DateTime<Utc> = match inserted {
        Ok(row) => row.try_get("issued_at")?,
        Err(error) if is_unique_violation(&error) => {
            tx.rollback().await?;
            return Ok(IssueOutcome::NotIssued);
        }
        Err(error) => return Err(error),
    };
    // The card the order kept for renewal, read under the row lock and given up below.
    let card: Option<String> =
        sqlx::query_scalar("SELECT renewal_card FROM orders WHERE id = $1 FOR UPDATE")
            .bind(order.id)
            .fetch_optional(&mut *tx)
            .await?
            .flatten();
    let moved = sqlx::query(
        "UPDATE orders SET state = 'issued', updated_at = now(), renewal_card = NULL
         WHERE id = $1 AND state = 'paid'",
    )
    .bind(order.id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if moved == 0 {
        tx.rollback().await?;
        return Ok(IssueOutcome::NotIssued);
    }
    start_pass(&mut tx, order, ticket_id, issued_at, card.as_deref()).await?;
    // Same transaction as the ticket (NFR-09): a rolled-back issue publishes nothing.
    let event = Envelope::with_id(
        ticket_event_id(ticket_id),
        TicketIssued {
            ticket_id,
            account_id: order.account_id,
            ticket_type: order.ticket_type_id.clone(),
        },
    );
    outbox::enqueue(&mut tx, &event).await.map_err(|error| {
        match error.downcast::<sqlx::Error>() {
            Ok(error) => *error,
            Err(other) => sqlx::Error::Protocol(format!("outbox: {other}")),
        }
    })?;
    tx.commit().await?;
    tracing::info!(order_id = %order.id, account_id = %order.account_id, "ticket issued");
    Ok(IssueOutcome::Issued)
}

/// What the request that ran the saga learned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Advance {
    /// The order is final (or reached `paid`/`issued` as far as this request could take it).
    Done,
    /// Another actor holds the order; the current state is returned.
    Busy,
    /// The provider says the key was used with a different request.
    Conflict,
    /// The provider refused the request itself (a fault of this service).
    Rejected,
    /// The provider did not answer in time; the outcome is not known.
    Unknown,
}

/// Runs the steps an order still needs, as the single actor holding its lease, and returns
/// what happened with the latest stored order. The lease is released on every exit.
pub async fn advance(
    state: &AppState,
    order: OrderRow,
    card_number: &str,
) -> Result<(Advance, OrderRow), sqlx::Error> {
    if order.is_final() {
        return Ok((Advance::Done, order));
    }
    let Some(claimed) = claim(&state.db, order.id, state.purchase.order_lease).await? else {
        let latest = load(&state.db, order.id).await?.unwrap_or(order);
        let outcome = if latest.is_final() {
            Advance::Done
        } else {
            Advance::Busy
        };
        return Ok((outcome, latest));
    };
    let result = run_steps(state, &claimed, card_number).await;
    let released = release(&state.db, claimed.id).await;
    let outcome = result?;
    released?;
    let latest = load(&state.db, claimed.id)
        .await?
        .ok_or(sqlx::Error::RowNotFound)?;
    Ok((outcome, latest))
}

async fn run_steps(
    state: &AppState,
    order: &OrderRow,
    card_number: &str,
) -> Result<Advance, sqlx::Error> {
    if order.state == "pending" {
        let request = ChargeRequest {
            idempotency_key: order.id,
            amount_cents: i64::from(order.amount_cents),
            currency: order.currency.clone(),
            card_number: card_number.to_owned(),
            description: format!("ticket {}", order.ticket_type_id),
        };
        match state.payment.charge(&request).await {
            ChargeOutcome::Approved { charge_id } => {
                // `false` means another actor already moved the order; the re-read below
                // continues from whatever state it is in now.
                transition(
                    &state.db,
                    order.id,
                    OrderState::Pending,
                    OrderState::Paid,
                    Some(charge_id),
                    None,
                )
                .await?;
            }
            ChargeOutcome::Declined => {
                transition(
                    &state.db,
                    order.id,
                    OrderState::Pending,
                    OrderState::Failed,
                    None,
                    Some(FailureReason::CardDeclined),
                )
                .await?;
                return Ok(Advance::Done);
            }
            ChargeOutcome::Conflict => return Ok(Advance::Conflict),
            ChargeOutcome::Rejected => return Ok(Advance::Rejected),
            ChargeOutcome::Unknown => return Ok(Advance::Unknown),
        }
    }
    if let Some(latest) = load(&state.db, order.id).await?
        && latest.state == "paid"
    {
        issue(&state.db, &latest).await?;
    }
    Ok(Advance::Done)
}

/// Gives a pass its validity at issue and a monthly pass its renewal row, in the issue
/// transaction (PAS-003, PAS-004, PAS-017). A single ride is left as it is: 007 decides its
/// window from the first validation.
async fn start_pass(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    order: &OrderRow,
    ticket_id: Uuid,
    issued_at: DateTime<Utc>,
    card: Option<&str>,
) -> Result<(), sqlx::Error> {
    let kind: Option<(String, Option<i32>)> =
        sqlx::query_as("SELECT kind, period_days FROM ticket_types WHERE id = $1")
            .bind(&order.ticket_type_id)
            .fetch_optional(&mut **tx)
            .await?;
    let monthly = matches!(&kind, Some((kind, _)) if kind == "pass_monthly");
    let valid_until = match &kind {
        Some((kind, Some(days))) if kind == "pass_days" => Some(period::days_end(issued_at, *days)),
        Some((kind, _)) if kind == "pass_monthly" => Some(period::period_end(issued_at, 1)),
        _ => None,
    };
    let Some(valid_until) = valid_until else {
        return Ok(());
    };
    sqlx::query("UPDATE tickets SET valid_until = $2 WHERE id = $1")
        .bind(ticket_id)
        .bind(valid_until)
        .execute(&mut **tx)
        .await?;
    if monthly {
        // Without a card the pass cannot renew; it then simply ends with its first period.
        sqlx::query(
            "INSERT INTO pass_renewals (ticket_id, account_id, anchor_at, period_no, period_end,
                                        status, renewal_enabled, card_number, next_attempt_at)
             VALUES ($1, $2, $3, 1, $4, 'active', $5, $6, $4)",
        )
        .bind(ticket_id)
        .bind(order.account_id)
        .bind(issued_at)
        .bind(valid_until)
        .bind(card.is_some())
        .bind(card)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}
