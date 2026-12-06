//! The transaction behind `POST /api/v1/validations` (research R5, R6, R8): look for an earlier
//! answer to the same key, lock the ticket row, decide with [`decide`] using the database clock,
//! record the answer and the event, commit. One locked row serialises every concurrent scan of a
//! ticket, and the unique `(validator, key)` claim serialises a repeated key, across any number
//! of `core-api` instances.

use chrono::{DateTime, Utc};
use contracts::{
    Envelope,
    core_events::TicketValidated,
    validation::{AcceptedKind, JourneyKind, RejectionReason, ValidationResponse},
};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::decide::{Decision, LastJourney, TicketState, decide, valid_until};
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

/// Why a decision could not be recorded.
enum Failure {
    /// The database could not decide (QRV-007).
    Db(sqlx::Error),
    /// Another request with the same `(validator, key)` committed first (R6).
    Duplicate,
}

impl From<sqlx::Error> for Failure {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error)
    }
}

fn protocol(message: &str) -> Failure {
    Failure::Db(sqlx::Error::Protocol(message.to_owned()))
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

fn parse_reason(name: &str) -> Option<RejectionReason> {
    Some(match name {
        "expired" => RejectionReason::Expired,
        "used" => RejectionReason::Used,
        "invalid" => RejectionReason::Invalid,
        "unknown" => RejectionReason::Unknown,
        _ => return None,
    })
}

/// Inserts the row as the claim of its `(validator, key)`; `Duplicate` when a concurrent request
/// holds it.
async fn insert(tx: &mut Transaction<'_, Postgres>, row: &Row<'_>) -> Result<i64, Failure> {
    let id: Option<i64> = sqlx::query_scalar(
        "INSERT INTO validations (idempotency_key, validator_id, bus_id, token_fingerprint,
                                  ticket_id, kind, outcome, reason, of_validation_id,
                                  occurred_at, valid_until)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
         ON CONFLICT (validator_id, idempotency_key) DO NOTHING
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
    .fetch_optional(&mut **tx)
    .await?;
    id.ok_or(Failure::Duplicate)
}

/// Records a rejection and builds its answer. `ticket_id` is set only for `expired` and `used`.
async fn reject(
    tx: &mut Transaction<'_, Postgres>,
    mut row: Row<'_>,
    reason: RejectionReason,
) -> Result<ValidationResponse, Failure> {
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

/// An answer already stored under a `(validator, key)`.
struct Stored {
    id: i64,
    bus: String,
    fingerprint: Vec<u8>,
    ticket_id: Option<Uuid>,
    kind: String,
    reason: Option<String>,
    of_validation_id: Option<i64>,
    occurred_at: DateTime<Utc>,
    valid_until: Option<DateTime<Utc>>,
}

async fn stored(db: &PgPool, validator: &str, key: Uuid) -> Result<Option<Stored>, sqlx::Error> {
    let row = sqlx::query_as::<
        _,
        (
            i64,
            String,
            Vec<u8>,
            Option<Uuid>,
            String,
            Option<String>,
            Option<i64>,
            DateTime<Utc>,
            Option<DateTime<Utc>>,
        ),
    >(
        "SELECT id, bus_id, token_fingerprint, ticket_id, kind, reason, of_validation_id,
                occurred_at, valid_until
         FROM validations WHERE validator_id = $1 AND idempotency_key = $2",
    )
    .bind(validator)
    .bind(key)
    .fetch_optional(db)
    .await?;
    Ok(row.map(
        |(
            id,
            bus,
            fingerprint,
            ticket_id,
            kind,
            reason,
            of_validation_id,
            occurred_at,
            valid_until,
        )| {
            Stored {
                id,
                bus,
                fingerprint,
                ticket_id,
                kind,
                reason,
                of_validation_id,
                occurred_at,
                valid_until,
            }
        },
    ))
}

/// Same bytes, compared without stopping at the first difference.
fn same_fingerprint(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// The answer a stored row stands for: exactly what the request got the first time.
async fn replay(db: &PgPool, row: Stored) -> Result<ValidationResponse, sqlx::Error> {
    let corrupt =
        |what: &str| sqlx::Error::Protocol(format!("stored validation {}: {what}", row.id));
    match row.kind.as_str() {
        "rejected" => Ok(ValidationResponse::Rejected {
            reason: row
                .reason
                .as_deref()
                .and_then(parse_reason)
                .ok_or_else(|| corrupt("no reason"))?,
            ticket_id: row.ticket_id,
            validation_id: row.id,
        }),
        "first" | "transfer" => Ok(ValidationResponse::Accepted {
            kind: if row.kind == "first" {
                AcceptedKind::First
            } else {
                AcceptedKind::Transfer
            },
            validation_id: row.id,
            ticket_id: row.ticket_id.ok_or_else(|| corrupt("no ticket"))?,
            validated_at: row.occurred_at,
            valid_until: row.valid_until.ok_or_else(|| corrupt("no window"))?,
            bus_id: row.bus,
        }),
        "rescan" => {
            let of = row.of_validation_id.ok_or_else(|| corrupt("no original"))?;
            let (validated_at, valid_until): (DateTime<Utc>, DateTime<Utc>) =
                sqlx::query_as("SELECT occurred_at, valid_until FROM validations WHERE id = $1")
                    .bind(of)
                    .fetch_one(db)
                    .await?;
            Ok(ValidationResponse::Accepted {
                kind: AcceptedKind::Rescan,
                validation_id: of,
                ticket_id: row.ticket_id.ok_or_else(|| corrupt("no ticket"))?,
                validated_at,
                valid_until,
                bus_id: row.bus,
            })
        }
        _ => Err(corrupt("unknown kind")),
    }
}

/// The answer for a request whose key was seen before: the stored answer, or a conflict when the
/// token differs.
async fn answer_for_earlier(
    db: &PgPool,
    row: Stored,
    fingerprint: &[u8],
) -> Result<Answer, sqlx::Error> {
    if !same_fingerprint(&row.fingerprint, fingerprint) {
        return Ok(Answer::Conflict);
    }
    Ok(Answer::Decided(replay(db, row).await?))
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

    // A key seen before is answered from what was stored, without touching the ticket.
    if let Some(earlier) = stored(&state.db, validator, key).await? {
        return answer_for_earlier(&state.db, earlier, &fingerprint).await;
    }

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
    let decided = match qr::parse_and_verify(secret, token) {
        Err(_) => reject(&mut tx, row, RejectionReason::Invalid).await,
        Ok((ticket_id, issued_at)) => decide_for_ticket(&mut tx, row, ticket_id, issued_at).await,
    };
    match decided {
        Ok(response) => {
            tx.commit().await?;
            Ok(Answer::Decided(response))
        }
        Err(Failure::Db(error)) => Err(error),
        Err(Failure::Duplicate) => {
            // A concurrent request with this key committed first: undo this one (including its
            // ticket update) and answer from what it stored.
            tx.rollback().await?;
            match stored(&state.db, validator, key).await? {
                Some(earlier) => answer_for_earlier(&state.db, earlier, &fingerprint).await,
                None => Err(sqlx::Error::Protocol(
                    "idempotency claim lost and no stored answer".to_owned(),
                )),
            }
        }
    }
}

/// The latest accepted journey of `ticket_id` on `bus`, for the rescan rule.
async fn last_journey(
    tx: &mut Transaction<'_, Postgres>,
    ticket_id: Uuid,
    bus: &str,
) -> Result<Option<LastJourney>, sqlx::Error> {
    let row = sqlx::query_as::<_, (i64, DateTime<Utc>)>(
        "SELECT id, occurred_at FROM validations
         WHERE ticket_id = $1 AND bus_id = $2 AND kind IN ('first', 'transfer')
         ORDER BY occurred_at DESC, id DESC LIMIT 1",
    )
    .bind(ticket_id)
    .bind(bus)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(row.map(|(id, occurred_at)| LastJourney { id, occurred_at }))
}

async fn decide_for_ticket(
    tx: &mut Transaction<'_, Postgres>,
    mut row: Row<'_>,
    ticket_id: Uuid,
    token_issued_at: i64,
) -> Result<ValidationResponse, Failure> {
    // The row lock is what makes exactly one concurrent scan the first validation (R5).
    // `valid_until` is set only for a pass (011); a single ride has none and uses its window.
    let ticket = sqlx::query_as::<_, (Option<DateTime<Utc>>, bool, i64, Option<DateTime<Utc>>)>(
        "SELECT first_validated_at, voided_at IS NOT NULL,
                floor(extract(epoch FROM issued_at))::bigint, valid_until
         FROM tickets WHERE id = $1 FOR UPDATE",
    )
    .bind(ticket_id)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((first_validated_at, voided, stored_issued_at, pass_valid_until)) = ticket else {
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
    let last = last_journey(tx, ticket_id, row.bus).await?;
    let state = TicketState {
        first_validated_at,
        voided,
        pass_valid_until,
    };
    // A pass is valid until its own end; a single ride for 60 minutes from its first scan.
    let window_end =
        |started: DateTime<Utc>| pass_valid_until.unwrap_or_else(|| valid_until(started));
    match decide(&state, last.as_ref(), now) {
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
                return Err(protocol("first validation lost under the ticket lock"));
            }
            accept(tx, row, AcceptedKind::First, now, window_end(now)).await
        }
        Decision::Transfer => {
            let started = first_validated_at
                .ok_or_else(|| protocol("transfer decided for an unvalidated ticket"))?;
            accept(tx, row, AcceptedKind::Transfer, now, window_end(started)).await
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
) -> Result<ValidationResponse, Failure> {
    let (journey, kind_name) = match kind {
        AcceptedKind::First => (JourneyKind::First, "first"),
        AcceptedKind::Transfer => (JourneyKind::Transfer, "transfer"),
        AcceptedKind::Rescan => return Err(protocol("a rescan is not a journey")),
    };
    let ticket_id = row
        .ticket_id
        .ok_or_else(|| protocol("an accepted validation has a ticket"))?;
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
