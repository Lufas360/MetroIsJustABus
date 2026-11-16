//! The transaction behind `POST /api/v1/validations` (research R5, R6, R8): lock the ticket row,
//! decide with [`decide`] using the database clock, record the answer and the event, commit.
//! One locked row serialises every concurrent scan of a ticket, across any number of
//! `core-api` instances.

use chrono::{DateTime, Utc};
use contracts::{
    Envelope,
    core_events::TicketValidated,
    validation::{AcceptedKind, JourneyKind, RejectionReason, ValidationResponse},
};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::decide::{Decision, TicketState, decide, valid_until};
use crate::{AppState, outbox, qr};

/// What the handler turns into an HTTP answer.
#[derive(Debug)]
pub enum Answer {
    Decided(ValidationResponse),
    /// The key was already used by this validator with a different token.
    Conflict,
}

/// Namespace of the deterministic event id of a validation.
pub const VALIDATION_EVENT_NAMESPACE: Uuid =
    Uuid::from_u128(0x6d65_7472_6f69_7361_6275_7300_0007_0001);

/// The event id of the `TicketValidated` event of validation `id`.
pub fn validation_event_id(id: i64) -> Uuid {
    Uuid::new_v5(&VALIDATION_EVENT_NAMESPACE, &id.to_be_bytes())
}

/// One `validations` row to write.
struct Row<'a> {
    key: Uuid,
    validator: &'a str,
    bus: &'a str,
    fingerprint: &'a [u8],
    ticket_id: Option<Uuid>,
    kind: &'static str,
    reason: Option<RejectionReason>,
    of_validation_id: Option<i64>,
    occurred_at: DateTime<Utc>,
    valid_until: Option<DateTime<Utc>>,
}

fn reason_name(reason: RejectionReason) -> &'static str {
    match reason {
        RejectionReason::Expired => "expired",
        RejectionReason::Used => "used",
        RejectionReason::Invalid => "invalid",
        RejectionReason::Unknown => "unknown",
    }
}

async fn insert(tx: &mut Transaction<'_, Postgres>, row: &Row<'_>) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO validations (idempotency_key, validator_id, bus_id, token_fingerprint,
                                  ticket_id, kind, outcome, reason, of_validation_id,
                                  occurred_at, valid_until)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
         RETURNING id",
    )
    .bind(row.key)
    .bind(row.validator)
    .bind(row.bus)
    .bind(row.fingerprint)
    .bind(row.ticket_id)
    .bind(row.kind)
    .bind(if row.reason.is_some() {
        "rejected"
    } else {
        "accepted"
    })
    .bind(row.reason.map(reason_name))
    .bind(row.of_validation_id)
    .bind(row.occurred_at)
    .bind(row.valid_until)
    .fetch_one(&mut **tx)
    .await
}

/// Records a rejection and builds its answer. `ticket_id` is set only for `expired` and `used`.
async fn reject(
    tx: &mut Transaction<'_, Postgres>,
    mut row: Row<'_>,
    reason: RejectionReason,
) -> Result<ValidationResponse, sqlx::Error> {
    row.kind = "rejected";
    row.reason = Some(reason);
    let validation_id = insert(tx, &row).await?;
    Ok(ValidationResponse::Rejected {
        reason,
        ticket_id: row.ticket_id,
        validation_id,
    })
}

/// Enqueues the journey event in the caller's transaction (NFR-09): a rolled-back validation
/// publishes nothing.
async fn announce(
    tx: &mut Transaction<'_, Postgres>,
    validation_id: i64,
    ticket_id: Uuid,
    kind: JourneyKind,
    bus: &str,
    validated_at: DateTime<Utc>,
    valid_until: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    let event = Envelope::with_id(
        validation_event_id(validation_id),
        TicketValidated {
            validation_id,
            ticket_id,
            kind,
            bus_id: bus.to_owned(),
            validated_at,
            valid_until,
        },
    );
    outbox::enqueue(tx, &event)
        .await
        .map_err(|error| match error.downcast::<sqlx::Error>() {
            Ok(error) => *error,
            Err(other) => sqlx::Error::Protocol(format!("outbox: {other}")),
        })
}

/// Decides, records and announces one validation request. An `Err` means the database could
/// not decide: nothing was recorded, and the caller must not imply a result (QRV-007).
pub async fn validate(
    state: &AppState,
    validator: &str,
    bus: &str,
    key: Uuid,
    token: &str,
) -> Result<Answer, sqlx::Error> {
    let secret = state.config.qr_secret.as_bytes();
    let fingerprint = qr::fingerprint(secret, token);
    let mut tx = state.db.begin().await?;
    let now: DateTime<Utc> = sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(&mut *tx)
        .await?;
    let row = Row {
        key,
        validator,
        bus,
        fingerprint: &fingerprint,
        ticket_id: None,
        kind: "rejected",
        reason: None,
        of_validation_id: None,
        occurred_at: now,
        valid_until: None,
    };
    let response = match qr::parse_and_verify(secret, token) {
        Err(_) => reject(&mut tx, row, RejectionReason::Invalid).await?,
        Ok((ticket_id, issued_at)) => decide_for_ticket(&mut tx, row, ticket_id, issued_at).await?,
    };
    tx.commit().await?;
    Ok(Answer::Decided(response))
}

async fn decide_for_ticket(
    tx: &mut Transaction<'_, Postgres>,
    mut row: Row<'_>,
    ticket_id: Uuid,
    token_issued_at: i64,
) -> Result<ValidationResponse, sqlx::Error> {
    // The row lock is what makes exactly one concurrent scan the first validation (R5).
    let ticket = sqlx::query_as::<_, (Option<DateTime<Utc>>, bool, i64)>(
        "SELECT first_validated_at, voided_at IS NOT NULL,
                floor(extract(epoch FROM issued_at))::bigint
         FROM tickets WHERE id = $1 FOR UPDATE",
    )
    .bind(ticket_id)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((first_validated_at, voided, stored_issued_at)) = ticket else {
        return reject(tx, row, RejectionReason::Unknown).await;
    };
    if stored_issued_at != token_issued_at {
        return reject(tx, row, RejectionReason::Invalid).await;
    }
    // The decision uses the clock after the lock is held, so a queued request does not decide
    // on a time from before it waited (R8).
    let now: DateTime<Utc> = sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(&mut **tx)
        .await?;
    row.occurred_at = now;
    row.ticket_id = Some(ticket_id);
    let state = TicketState {
        first_validated_at,
        voided,
    };
    match decide(&state, None, now) {
        Decision::Rejected(reason) => reject(tx, row, reason).await,
        Decision::First => {
            let moved = sqlx::query(
                "UPDATE tickets SET first_validated_at = $2
                 WHERE id = $1 AND first_validated_at IS NULL",
            )
            .bind(ticket_id)
            .bind(now)
            .execute(&mut **tx)
            .await?
            .rows_affected();
            if moved != 1 {
                // Impossible while the row is locked; never answer "first" on a guess.
                return Err(sqlx::Error::Protocol(
                    "first validation lost under the ticket lock".to_owned(),
                ));
            }
            accept(tx, row, AcceptedKind::First, now, valid_until(now)).await
        }
        Decision::Transfer => {
            let started = first_validated_at.ok_or_else(|| {
                sqlx::Error::Protocol("transfer decided for an unvalidated ticket".to_owned())
            })?;
            accept(tx, row, AcceptedKind::Transfer, now, valid_until(started)).await
        }
        Decision::Rescan { of } => {
            let (validated_at, until): (DateTime<Utc>, DateTime<Utc>) =
                sqlx::query_as("SELECT occurred_at, valid_until FROM validations WHERE id = $1")
                    .bind(of)
                    .fetch_one(&mut **tx)
                    .await?;
            row.kind = "rescan";
            row.of_validation_id = Some(of);
            row.valid_until = Some(until);
            insert(tx, &row).await?;
            Ok(ValidationResponse::Accepted {
                kind: AcceptedKind::Rescan,
                validation_id: of,
                ticket_id,
                validated_at,
                valid_until: until,
                bus_id: row.bus.to_owned(),
            })
        }
    }
}

/// Records a `first` or `transfer` journey and its event.
async fn accept(
    tx: &mut Transaction<'_, Postgres>,
    mut row: Row<'_>,
    kind: AcceptedKind,
    validated_at: DateTime<Utc>,
    until: DateTime<Utc>,
) -> Result<ValidationResponse, sqlx::Error> {
    let (journey, kind_name) = match kind {
        AcceptedKind::First => (JourneyKind::First, "first"),
        AcceptedKind::Transfer => (JourneyKind::Transfer, "transfer"),
        AcceptedKind::Rescan => {
            return Err(sqlx::Error::Protocol(
                "a rescan is not a journey".to_owned(),
            ));
        }
    };
    let ticket_id = row
        .ticket_id
        .ok_or_else(|| sqlx::Error::Protocol("an accepted validation has a ticket".to_owned()))?;
    row.kind = kind_name;
    row.valid_until = Some(until);
    let validation_id = insert(tx, &row).await?;
    announce(
        tx,
        validation_id,
        ticket_id,
        journey,
        row.bus,
        validated_at,
        until,
    )
    .await?;
    Ok(ValidationResponse::Accepted {
        kind,
        validation_id,
        ticket_id,
        validated_at,
        valid_until: until,
        bus_id: row.bus.to_owned(),
    })
}
