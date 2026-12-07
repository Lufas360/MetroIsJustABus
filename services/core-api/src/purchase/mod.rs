//! Ticket purchase (feature 006): orders, tickets and ticket types for FR-03, FR-18, FR-19
//! and FR-21. The order id is the idempotency key end to end; see
//! `specs/006-ticket-purchase/contracts/` for the HTTP and flow contracts.
//!
//! Handlers take the account id from the verified principal only, so a passenger reaches
//! their own orders and tickets and nothing else (AUTH-009). The request body, the card
//! number and the `Authorization` header are never logged.

pub mod payment;
pub mod reconcile;
pub mod saga;

use axum::{
    Json,
    extract::{Path, RawQuery, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use contracts::api::{
    IDEMPOTENCY_CONFLICT, IDEMPOTENCY_KEY_HEADER, OrderRequest, OrderState, RenewalFailure,
    RenewalStatus, RenewalView, TicketKind, TicketResponse, TicketTypeResponse,
};
use platform::auth::{Caller, PrincipalExt};
use uuid::Uuid;

use crate::{
    AppState,
    accounts::internal_error,
    http::{ApiJson, conflict, database_unavailable, invalid_request, not_found, unauthenticated},
};
use saga::{Advance, Created, OrderRow};

/// Default and largest page of `GET /api/v1/tickets`.
const DEFAULT_LIMIT: i64 = 50;
const MAX_LIMIT: i64 = 100;

/// Card numbers are 12 to 19 ASCII digits (the provider decides which are accepted).
fn valid_card_number(card: &str) -> bool {
    (12..=19).contains(&card.len()) && card.bytes().all(|b| b.is_ascii_digit())
}

/// The `Idempotency-Key` header as a UUID, `None` when missing or malformed.
pub(crate) fn idempotency_key(headers: &HeaderMap) -> Option<Uuid> {
    let value = headers.get(IDEMPOTENCY_KEY_HEADER)?.to_str().ok()?;
    Uuid::parse_str(value.trim()).ok()
}

/// HTTP status for an order (http-api.md): `201` only for the request that created the
/// order and saw it issued, `200` for any other issued order, `402` for a failed one, `202`
/// while the outcome is still open.
pub fn status_for(state: OrderState, created_now: bool) -> StatusCode {
    match state {
        OrderState::Issued if created_now => StatusCode::CREATED,
        OrderState::Issued => StatusCode::OK,
        OrderState::Failed => StatusCode::PAYMENT_REQUIRED,
        OrderState::Pending | OrderState::Paid => StatusCode::ACCEPTED,
    }
}

fn order_reply(order: &OrderRow, created_now: bool) -> Response {
    match (order.order_state(), order.to_response()) {
        (Some(state), Some(body)) => (status_for(state, created_now), Json(body)).into_response(),
        _ => {
            tracing::error!(order_id = %order.id, "order has an unknown state");
            internal_error()
        }
    }
}

/// `POST /api/v1/orders` (FR-19): idempotent on the `Idempotency-Key` header.
pub async fn create_order(
    State(state): State<AppState>,
    Caller(principal): Caller,
    headers: HeaderMap,
    ApiJson(body): ApiJson<OrderRequest>,
) -> Response {
    let Some(account_id) = principal.account_id() else {
        return unauthenticated();
    };
    let Some(key) = idempotency_key(&headers) else {
        return invalid_request("Idempotency-Key header must be a UUID");
    };
    if !valid_card_number(&body.card_number) {
        return invalid_request("card_number must be 12 to 19 digits");
    }
    let fingerprint = saga::fingerprint(
        state.purchase.fingerprint_secret.as_bytes(),
        account_id,
        &body.ticket_type_id,
        &body.card_number,
    );
    // The card is kept on the order only for a monthly pass, for its renewal (011 R3).
    let created = saga::create_or_load_with_card(
        &state.db,
        account_id,
        key,
        &body.ticket_type_id,
        &fingerprint,
        Some(&body.card_number),
    )
    .await;
    let (order, created_now) = match created {
        Err(error) => return database_unavailable(&error),
        Ok(Created::Conflict) => {
            return conflict(
                IDEMPOTENCY_CONFLICT,
                "this Idempotency-Key was used with different content",
            );
        }
        Ok(Created::UnknownType) => {
            return invalid_request("unknown or inactive ticket_type_id");
        }
        Ok(Created::New(order)) => (order, true),
        Ok(Created::Existing(order)) => (order, false),
    };
    match saga::advance(&state, order, &body.card_number).await {
        Err(error) => database_unavailable(&error),
        Ok((Advance::Conflict, _)) => conflict(
            IDEMPOTENCY_CONFLICT,
            "the payment provider already has this key with a different request",
        ),
        Ok((Advance::Rejected, order)) => {
            tracing::error!(order_id = %order.id, "payment provider rejected the charge request");
            internal_error()
        }
        // Done, Busy and Unknown all report the stored order; `202` carries "not yet known".
        Ok((_, order)) => order_reply(&order, created_now),
    }
}

/// `GET /api/v1/orders/{id}`: the caller's own order. Another account's order, a missing
/// one and a malformed id are all `404`.
pub async fn get_order(
    State(state): State<AppState>,
    Caller(principal): Caller,
    Path(id): Path<String>,
) -> Response {
    let Some(account_id) = principal.account_id() else {
        return unauthenticated();
    };
    let Ok(id) = Uuid::parse_str(&id) else {
        return not_found("no such order");
    };
    match saga::load(&state.db, id).await {
        Err(error) => database_unavailable(&error),
        // A lookup always answers `200` with the state; only the purchase request maps the
        // state to `202` or `402`.
        Ok(Some(order)) if order.account_id == account_id => match order.to_response() {
            Some(body) => Json(body).into_response(),
            None => {
                tracing::error!(order_id = %order.id, "order has an unknown state");
                internal_error()
            }
        },
        Ok(_) => not_found("no such order"),
    }
}

/// `limit` from a raw query string; `Err(())` when present but not an integer in range.
fn parse_limit(query: Option<&str>) -> Result<i64, ()> {
    let Some(query) = query else {
        return Ok(DEFAULT_LIMIT);
    };
    for pair in query.split('&') {
        if let Some(("limit", value)) = pair.split_once('=') {
            return match value.parse::<i64>() {
                Ok(limit) if (1..=MAX_LIMIT).contains(&limit) => Ok(limit),
                _ => Err(()),
            };
        }
    }
    Ok(DEFAULT_LIMIT)
}

/// `GET /api/v1/tickets` (FR-03): the caller's tickets, newest first.
pub async fn list_tickets(
    State(state): State<AppState>,
    Caller(principal): Caller,
    RawQuery(query): RawQuery,
) -> Response {
    let Some(account_id) = principal.account_id() else {
        return unauthenticated();
    };
    let Ok(limit) = parse_limit(query.as_deref()) else {
        return invalid_request("limit must be an integer from 1 to 100");
    };
    let rows = sqlx::query_as::<_, TicketRow>(
        "SELECT t.id, t.order_id, t.ticket_type_id, t.issued_at, t.valid_until,
                r.renewal_enabled, r.status AS renewal_status, r.attempt AS renewal_attempt,
                r.next_attempt_at, r.grace_ends_at,
                (SELECT CASE a.state WHEN 'pending' THEN 'unknown'
                                     WHEN 'declined' THEN 'declined'
                                     WHEN 'failed' THEN 'declined' END
                 FROM renewal_attempts a
                 WHERE a.ticket_id = t.id AND a.period_no = r.period_no
                 ORDER BY a.attempt DESC LIMIT 1) AS last_failure
         FROM tickets t LEFT JOIN pass_renewals r ON r.ticket_id = t.id
         WHERE t.account_id = $1 ORDER BY t.issued_at DESC, t.id LIMIT $2",
    )
    .bind(account_id)
    .bind(limit)
    .fetch_all(&state.db)
    .await;
    match rows {
        Err(error) => database_unavailable(&error),
        Ok(rows) => Json(
            rows.into_iter()
                .map(TicketRow::into_response)
                .collect::<Vec<_>>(),
        )
        .into_response(),
    }
}

/// A ticket with its pass state, if it is a monthly pass. The card is not selected.
#[derive(sqlx::FromRow)]
struct TicketRow {
    id: Uuid,
    order_id: Uuid,
    ticket_type_id: String,
    issued_at: chrono::DateTime<chrono::Utc>,
    valid_until: Option<chrono::DateTime<chrono::Utc>>,
    renewal_enabled: Option<bool>,
    renewal_status: Option<String>,
    renewal_attempt: Option<i32>,
    next_attempt_at: Option<chrono::DateTime<chrono::Utc>>,
    grace_ends_at: Option<chrono::DateTime<chrono::Utc>>,
    last_failure: Option<String>,
}

impl TicketRow {
    fn into_response(self) -> TicketResponse {
        let status = match self.renewal_status.as_deref() {
            Some("active") => Some(RenewalStatus::Active),
            Some("grace") => Some(RenewalStatus::Grace),
            Some("expired") => Some(RenewalStatus::Expired),
            _ => None,
        };
        let renewal = status.map(|status| RenewalView {
            enabled: self.renewal_enabled.unwrap_or(false),
            status,
            attempt: u8::try_from(self.renewal_attempt.unwrap_or(0)).unwrap_or(0),
            next_attempt_at: if status == RenewalStatus::Expired {
                None
            } else {
                self.next_attempt_at
            },
            grace_ends_at: if status == RenewalStatus::Grace {
                self.grace_ends_at
            } else {
                None
            },
            last_failure: match self.last_failure.as_deref() {
                Some("declined") => Some(RenewalFailure::Declined),
                Some("unknown") => Some(RenewalFailure::Unknown),
                _ => None,
            },
        });
        TicketResponse {
            ticket_id: self.id,
            order_id: self.order_id,
            ticket_type_id: self.ticket_type_id,
            issued_at: self.issued_at,
            valid_until: self.valid_until,
            renewal,
        }
    }
}

pub(crate) fn ticket_kind(text: &str) -> TicketKind {
    match text {
        "pass_days" => TicketKind::PassDays,
        "pass_monthly" => TicketKind::PassMonthly,
        _ => TicketKind::SingleRide,
    }
}

/// `GET /api/v1/ticket-types` (FR-18): the active types and their prices in cents.
pub async fn list_ticket_types(State(state): State<AppState>) -> Response {
    let rows = sqlx::query_as::<_, (String, String, i32, String, String)>(
        "SELECT id, name, price_cents, currency, kind FROM ticket_types WHERE active ORDER BY id",
    )
    .fetch_all(&state.db)
    .await;
    match rows {
        Err(error) => database_unavailable(&error),
        Ok(rows) => Json(
            rows.into_iter()
                .map(
                    |(id, name, price_cents, currency, kind)| TicketTypeResponse {
                        id,
                        name,
                        price_cents: i64::from(price_cents),
                        currency,
                        kind: ticket_kind(&kind),
                    },
                )
                .collect::<Vec<_>>(),
        )
        .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_follows_the_http_contract() {
        assert_eq!(status_for(OrderState::Issued, true), StatusCode::CREATED);
        assert_eq!(status_for(OrderState::Issued, false), StatusCode::OK);
        assert_eq!(
            status_for(OrderState::Failed, true),
            StatusCode::PAYMENT_REQUIRED
        );
        assert_eq!(
            status_for(OrderState::Failed, false),
            StatusCode::PAYMENT_REQUIRED
        );
        for created in [true, false] {
            assert_eq!(
                status_for(OrderState::Pending, created),
                StatusCode::ACCEPTED
            );
            assert_eq!(status_for(OrderState::Paid, created), StatusCode::ACCEPTED);
        }
    }

    #[test]
    fn the_idempotency_key_must_be_a_uuid() {
        let mut headers = HeaderMap::new();
        assert_eq!(idempotency_key(&headers), None);
        headers.insert(IDEMPOTENCY_KEY_HEADER, "not-a-uuid".parse().unwrap());
        assert_eq!(idempotency_key(&headers), None);
        let key = "123e4567-e89b-12d3-a456-426614174000";
        headers.insert(IDEMPOTENCY_KEY_HEADER, key.parse().unwrap());
        assert_eq!(idempotency_key(&headers), Uuid::parse_str(key).ok());
    }

    #[test]
    fn card_numbers_are_12_to_19_digits() {
        assert!(valid_card_number("4242424242424242"));
        assert!(!valid_card_number("424242"));
        assert!(!valid_card_number("4242 4242 4242 4242"));
        assert!(!valid_card_number("42424242424242424242"));
        assert!(!valid_card_number(""));
    }

    #[test]
    fn limit_is_one_to_one_hundred_and_defaults_to_fifty() {
        assert_eq!(parse_limit(None), Ok(50));
        assert_eq!(parse_limit(Some("")), Ok(50));
        assert_eq!(parse_limit(Some("other=1")), Ok(50));
        assert_eq!(parse_limit(Some("limit=7")), Ok(7));
        assert_eq!(parse_limit(Some("a=b&limit=100")), Ok(100));
        for bad in ["limit=0", "limit=101", "limit=abc", "limit=", "limit=-1"] {
            assert_eq!(parse_limit(Some(bad)), Err(()), "{bad}");
        }
    }
}
