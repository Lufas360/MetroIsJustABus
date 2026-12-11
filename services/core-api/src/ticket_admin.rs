//! Ticket types, prices, ticket lookup and voiding for staff (FR-38, FR-41, FR-43; feature 010f,
//! `specs/010f-admin-tickets/contracts/http-api.md`). Every change writes its audit entry in the
//! same transaction; an entry that cannot be stored fails the change (AUD-004).

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use contracts::{
    api::{
        CreateTicketType, EditTicketType, StaffTicket, StaffTicketList, StaffTicketType,
        TicketKind, TicketSearch,
    },
    auth::{Role, SecurityEvent},
};
use platform::auth::{Caller, PrincipalExt};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::{
    AppState,
    accounts::normalize_email,
    http::{
        ApiJson, client_address, conflict, database_unavailable, invalid_request,
        is_unique_violation, not_found, unauthenticated,
    },
    passes,
    purchase::ticket_kind,
    security_events::emit_event,
};

pub const TICKET_TYPE_EXISTS: &str = "ticket_type_exists";
const MAX_NAME_CHARS: usize = 100;
/// Ten years: far above any pass, and far below what overflows a date.
const MAX_PERIOD_DAYS: i32 = 3_650;
/// Tickets listed for one account; older ones are found by their id.
const MAX_TICKETS: usize = 100;

type TypeRow = (String, String, i32, String, String, Option<i32>, bool);

fn ticket_type(
    (id, name, price_cents, currency, kind, period_days, active): TypeRow,
) -> StaffTicketType {
    StaffTicketType {
        id,
        name,
        price_cents,
        currency,
        kind: ticket_kind(&kind),
        period_days,
        active,
    }
}

const TYPE_COLUMNS: &str = "id, name, price_cents, currency, kind, period_days, active";

fn kind_name(kind: TicketKind) -> &'static str {
    match kind {
        TicketKind::SingleRide => "single_ride",
        TicketKind::PassDays => "pass_days",
        TicketKind::PassMonthly => "pass_monthly",
    }
}

/// The `ticket_types.id` CHECK of migration 0005.
fn valid_id(id: &str) -> bool {
    let word = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    (2..=63).contains(&id.len())
        && word(id.as_bytes()[0])
        && id.bytes().all(|b| word(b) || b == b'-')
}

/// The trimmed name, or what is wrong with the values.
fn check_values(name: &str, price_cents: i32) -> Result<&str, &'static str> {
    let name = name.trim();
    if name.is_empty()
        || name.chars().count() > MAX_NAME_CHARS
        || name.chars().any(char::is_control)
    {
        return Err("name must be 1 to 100 characters");
    }
    if price_cents < 1 {
        return Err("price_cents must be at least 1");
    }
    Ok(name)
}

/// `GET /api/v1/admin/ticket-types`: every type, also those no longer on sale.
pub async fn list_types(State(state): State<AppState>) -> Response {
    let rows = sqlx::query_as::<_, TypeRow>(&format!(
        "SELECT {TYPE_COLUMNS} FROM ticket_types ORDER BY id"
    ))
    .fetch_all(&state.db)
    .await;
    match rows {
        Ok(rows) => Json(rows.into_iter().map(ticket_type).collect::<Vec<_>>()).into_response(),
        Err(cause) => database_unavailable(&cause),
    }
}

fn staff(caller: &Caller) -> Option<(Uuid, Role)> {
    Some((caller.0.account_id()?, caller.0.role()?))
}

/// `POST /api/v1/admin/ticket-types`: the new type is on sale at once.
pub async fn create_type(
    State(state): State<AppState>,
    headers: HeaderMap,
    caller: Caller,
    ApiJson(input): ApiJson<CreateTicketType>,
) -> Response {
    let Some((account, role)) = staff(&caller) else {
        return unauthenticated();
    };
    if !valid_id(&input.id) {
        return invalid_request("id must be 2 to 63 lowercase letters, digits or hyphens");
    }
    let name = match check_values(&input.name, input.price_cents) {
        Ok(name) => name,
        Err(message) => return invalid_request(message),
    };
    let days_fit = match input.kind {
        TicketKind::PassDays => input
            .period_days
            .is_some_and(|days| (1..=MAX_PERIOD_DAYS).contains(&days)),
        _ => input.period_days.is_none(),
    };
    if !days_fit {
        return invalid_request("period_days is 1 to 3650 for pass_days and absent otherwise");
    }
    let result = async {
        let mut tx = state.db.begin().await?;
        let created = ticket_type(
            sqlx::query_as::<_, TypeRow>(&format!(
                "INSERT INTO ticket_types (id, name, price_cents, currency, kind, period_days)
                 VALUES ($1, $2, $3, 'EUR', $4, $5) RETURNING {TYPE_COLUMNS}"
            ))
            .bind(&input.id)
            .bind(name)
            .bind(input.price_cents)
            .bind(kind_name(input.kind))
            .bind(input.period_days)
            .fetch_one(&mut *tx)
            .await?,
        );
        let event = SecurityEvent::ticket_type_created(account, role, &created)
            .with_address(&client_address(&headers));
        emit_event(state.events.as_ref(), &mut tx, event).await?;
        tx.commit().await?;
        Ok::<_, sqlx::Error>(created)
    }
    .await;
    match result {
        Ok(created) => (StatusCode::CREATED, Json(created)).into_response(),
        Err(cause) if is_unique_violation(&cause) => conflict(
            TICKET_TYPE_EXISTS,
            "a ticket type with this id already exists",
        ),
        Err(cause) => database_unavailable(&cause),
    }
}

/// `PUT /api/v1/admin/ticket-types/{id}`: name, price and whether it is on sale. Orders already
/// made keep the amount they stored; later purchases and renewals use the new price.
pub async fn edit_type(
    State(state): State<AppState>,
    headers: HeaderMap,
    caller: Caller,
    Path(id): Path<String>,
    ApiJson(input): ApiJson<EditTicketType>,
) -> Response {
    let Some((account, role)) = staff(&caller) else {
        return unauthenticated();
    };
    let name = match check_values(&input.name, input.price_cents) {
        Ok(name) => name,
        Err(message) => return invalid_request(message),
    };
    let result = async {
        let mut tx = state.db.begin().await?;
        // The lock makes `before` the values this change really replaced.
        let Some(before) = sqlx::query_as::<_, TypeRow>(&format!(
            "SELECT {TYPE_COLUMNS} FROM ticket_types WHERE id = $1 FOR UPDATE"
        ))
        .bind(&id)
        .fetch_optional(&mut *tx)
        .await?
        .map(ticket_type) else {
            return Ok(None);
        };
        let after = StaffTicketType {
            name: name.to_owned(),
            price_cents: input.price_cents,
            active: input.active,
            ..before.clone()
        };
        if after != before {
            sqlx::query(
                "UPDATE ticket_types SET name = $2, price_cents = $3, active = $4 WHERE id = $1",
            )
            .bind(&id)
            .bind(&after.name)
            .bind(after.price_cents)
            .bind(after.active)
            .execute(&mut *tx)
            .await?;
            let event = SecurityEvent::ticket_type_edited(account, role, &before, &after)
                .with_address(&client_address(&headers));
            emit_event(state.events.as_ref(), &mut tx, event).await?;
        }
        tx.commit().await?;
        Ok::<_, sqlx::Error>(Some(after))
    }
    .await;
    match result {
        Ok(Some(after)) => Json(after).into_response(),
        Ok(None) => not_found("no such ticket type"),
        Err(cause) => database_unavailable(&cause),
    }
}

#[derive(sqlx::FromRow)]
struct TicketRow {
    id: Uuid,
    order_id: Uuid,
    account_id: Uuid,
    ticket_type_id: String,
    issued_at: DateTime<Utc>,
    valid_until: Option<DateTime<Utc>>,
    first_validated_at: Option<DateTime<Utc>>,
    voided_at: Option<DateTime<Utc>>,
    renewing: bool,
}

impl From<TicketRow> for StaffTicket {
    fn from(row: TicketRow) -> Self {
        Self {
            ticket_id: row.id,
            order_id: row.order_id,
            account_id: row.account_id,
            ticket_type_id: row.ticket_type_id,
            issued_at: row.issued_at,
            valid_until: row.valid_until,
            first_validated_at: row.first_validated_at,
            voided_at: row.voided_at,
            renewing: row.renewing,
        }
    }
}

const TICKET_SELECT: &str = "SELECT t.id, t.order_id, t.account_id, t.ticket_type_id, t.issued_at,
        t.valid_until, t.first_validated_at, t.voided_at,
        coalesce(p.renewal_enabled, false) AS renewing
    FROM tickets t LEFT JOIN pass_renewals p ON p.ticket_id = t.id";

async fn ticket(conn: &mut PgConnection, id: Uuid) -> Result<Option<StaffTicket>, sqlx::Error> {
    Ok(
        sqlx::query_as::<_, TicketRow>(&format!("{TICKET_SELECT} WHERE t.id = $1"))
            .bind(id)
            .fetch_optional(conn)
            .await?
            .map(StaffTicket::from),
    )
}

/// `POST /api/v1/admin/tickets/search`: by ticket id or by the passenger's email. No match is an
/// empty list, for an unknown account as for one without tickets.
pub async fn search(
    State(state): State<AppState>,
    ApiJson(input): ApiJson<TicketSearch>,
) -> Response {
    let found = match (input.ticket_id, input.email) {
        (Some(id), None) => {
            async {
                let mut conn = state.db.acquire().await?;
                Ok::<_, sqlx::Error>(ticket(&mut conn, id).await?.into_iter().collect())
            }
            .await
        }
        (None, Some(email)) => {
            let Some((_, email_key)) = normalize_email(&email) else {
                return invalid_request("email is not an email address");
            };
            sqlx::query_as::<_, TicketRow>(&format!(
                "{TICKET_SELECT} JOIN accounts a ON a.id = t.account_id
                 WHERE a.email_key = $1 ORDER BY t.issued_at DESC, t.id LIMIT $2"
            ))
            .bind(email_key)
            .bind(MAX_TICKETS as i64 + 1)
            .fetch_all(&state.db)
            .await
            .map(|rows| rows.into_iter().map(StaffTicket::from).collect::<Vec<_>>())
        }
        _ => return invalid_request("give either ticket_id or email"),
    };
    match found {
        Ok(mut items) => {
            let more = items.len() > MAX_TICKETS;
            items.truncate(MAX_TICKETS);
            Json(StaffTicketList { items, more }).into_response()
        }
        Err(cause) => database_unavailable(&cause),
    }
}

/// `POST /api/v1/admin/tickets/{id}/void`: from now on every validation answers `used` (007).
/// A monthly pass also stops renewing and its stored card is erased. It cannot be undone and
/// refunds nothing. Repeating it answers the same ticket and writes nothing.
pub async fn void(
    State(state): State<AppState>,
    headers: HeaderMap,
    caller: Caller,
    Path(id): Path<String>,
) -> Response {
    let Some((account, role)) = staff(&caller) else {
        return unauthenticated();
    };
    let Ok(id) = Uuid::parse_str(&id) else {
        return not_found("no such ticket");
    };
    let result = async {
        let mut tx = state.db.begin().await?;
        // The renewal row first, then the ticket: the order the renewal job locks them in.
        passes::store::disable_renewal(&mut *tx, id).await?;
        let voided = sqlx::query(
            "UPDATE tickets SET voided_at = clock_timestamp() WHERE id = $1 AND voided_at IS NULL",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if voided == 1 {
            let event = SecurityEvent::ticket_voided(account, role, id)
                .with_address(&client_address(&headers));
            emit_event(state.events.as_ref(), &mut tx, event).await?;
        }
        let body = ticket(&mut tx, id).await?;
        tx.commit().await?;
        Ok::<_, sqlx::Error>(body)
    }
    .await;
    match result {
        Ok(Some(body)) => Json(body).into_response(),
        Ok(None) => not_found("no such ticket"),
        Err(cause) => database_unavailable(&cause),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_follow_the_database_rule() {
        for good in ["ab", "3-day-pass", &"a".repeat(63)] {
            assert!(valid_id(good), "{good}");
        }
        for bad in ["", "a", "-a", "Ab", "a b", "a_b", "é1", &"a".repeat(64)] {
            assert!(!valid_id(bad), "{bad}");
        }
    }

    #[test]
    fn names_are_trimmed_and_prices_positive() {
        assert_eq!(check_values("  Day pass ", 1), Ok("Day pass"));
        assert!(check_values(" ", 100).is_err());
        assert!(check_values(&"x".repeat(101), 100).is_err());
        assert!(check_values("a\nb", 100).is_err());
        assert!(check_values("Day", 0).is_err());
    }
}
