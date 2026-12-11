//! Staff read side (QRV-013; FR-39): `GET /api/v1/admin/validations` and its statistics. Specified
//! in `specs/007-qr-validation/contracts/validation-api.md`. No account id, email or token is
//! stored in `validations`, so none can appear here (QRV-015).
//!
//! Filters follow the audit log's rules: an unknown or repeated parameter and every invalid value
//! is refused with a message naming the parameter, because a query that silently ignores a typo
//! would show everything and look like an answer.

use axum::{
    Json,
    extract::{Path, Query, State},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Duration, Utc};
use contracts::validation::{
    Outcome, OwnValidationItem, OwnValidationPage, RejectedCounts, RejectionReason, STATS_MAX_DAYS,
    VALIDATION_FILTER_MAX_LENGTH, VALIDATION_PAGE_DEFAULT_LIMIT, VALIDATION_PAGE_MAX_LIMIT,
    ValidationItem, ValidationKind, ValidationPage, ValidationStats,
};
use platform::auth::{Caller, PrincipalExt};
use serde::de::DeserializeOwned;
use sqlx::{Postgres, QueryBuilder, Row};
use uuid::Uuid;

use crate::{
    AppState,
    accounts::internal_error,
    audit::{decode_cursor, encode_cursor, instant, local_time},
    http::{database_unavailable, invalid_request, not_found, unauthenticated},
};

/// The filters and paging of the history, validated.
#[derive(Debug, Default, PartialEq)]
pub struct ListQuery {
    pub outcome: Option<Outcome>,
    pub reason: Option<RejectionReason>,
    pub kind: Option<ValidationKind>,
    pub ticket_id: Option<Uuid>,
    pub bus_id: Option<String>,
    /// Inclusive.
    pub from: Option<DateTime<Utc>>,
    /// Exclusive.
    pub to: Option<DateTime<Utc>>,
    pub limit: u32,
    /// Only rows older than this id.
    pub before_id: Option<i64>,
}

fn name_of<T: serde::Serialize>(value: T) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(text)) => text,
        _ => String::new(),
    }
}

fn from_name<T: DeserializeOwned>(
    parameter: &str,
    value: &str,
    allowed: &str,
) -> Result<T, String> {
    serde_json::from_value(serde_json::Value::String(value.to_owned()))
        .map_err(|_| format!("{parameter} must be {allowed}"))
}

fn check_repeats(pairs: &[(String, String)]) -> Result<(), String> {
    let mut seen: Vec<&str> = Vec::new();
    for (name, _) in pairs {
        if seen.contains(&name.as_str()) {
            return Err(format!("{name} was given more than once"));
        }
        seen.push(name);
    }
    Ok(())
}

pub fn parse_list_query(pairs: &[(String, String)]) -> Result<ListQuery, String> {
    check_repeats(pairs)?;
    let mut parsed = ListQuery {
        limit: VALIDATION_PAGE_DEFAULT_LIMIT,
        ..ListQuery::default()
    };
    for (name, value) in pairs {
        match name.as_str() {
            "outcome" => {
                parsed.outcome = Some(from_name("outcome", value, "accepted or rejected")?)
            }
            "reason" => {
                parsed.reason = Some(from_name(
                    "reason",
                    value,
                    "expired, used, invalid or unknown",
                )?)
            }
            "kind" => {
                parsed.kind = Some(from_name(
                    "kind",
                    value,
                    "first, transfer, rescan or rejected",
                )?)
            }
            "ticket_id" => {
                parsed.ticket_id = Some(
                    Uuid::parse_str(value).map_err(|_| "ticket_id must be a uuid".to_owned())?,
                )
            }
            "bus_id" => {
                if value.is_empty() || value.len() > VALIDATION_FILTER_MAX_LENGTH {
                    return Err(format!(
                        "bus_id must be 1 to {VALIDATION_FILTER_MAX_LENGTH} characters"
                    ));
                }
                parsed.bus_id = Some(value.clone());
            }
            "from" => parsed.from = Some(instant("from", value)?),
            "to" => parsed.to = Some(instant("to", value)?),
            "limit" => {
                parsed.limit = match value.parse::<u32>() {
                    Ok(n) if (1..=VALIDATION_PAGE_MAX_LIMIT).contains(&n) => n,
                    _ => {
                        return Err(format!(
                            "limit must be a whole number from 1 to {VALIDATION_PAGE_MAX_LIMIT}"
                        ));
                    }
                }
            }
            "cursor" => parsed.before_id = Some(decode_cursor(value)?),
            other => return Err(format!("{other} is not a filter of the validation history")),
        }
    }
    if let (Some(from), Some(to)) = (parsed.from, parsed.to)
        && to <= from
    {
        return Err("to must be later than from".to_owned());
    }
    Ok(parsed)
}

/// The period of the statistics: both ends, ordered, at most [`STATS_MAX_DAYS`] days.
pub fn parse_stats_query(
    pairs: &[(String, String)],
) -> Result<(DateTime<Utc>, DateTime<Utc>), String> {
    check_repeats(pairs)?;
    let (mut from, mut to) = (None, None);
    for (name, value) in pairs {
        match name.as_str() {
            "from" => from = Some(instant("from", value)?),
            "to" => to = Some(instant("to", value)?),
            other => return Err(format!("{other} is not a parameter of the statistics")),
        }
    }
    let (Some(from), Some(to)) = (from, to) else {
        return Err("from and to are both required".to_owned());
    };
    if to <= from {
        return Err("to must be later than from".to_owned());
    }
    if to - from > Duration::days(STATS_MAX_DAYS) {
        return Err(format!(
            "the period from from to to must be at most {STATS_MAX_DAYS} days"
        ));
    }
    Ok((from, to))
}

/// The kind, outcome and reason of a stored row; an unknown spelling is a corrupt row.
fn decoded(
    row: &sqlx::postgres::PgRow,
) -> Result<(ValidationKind, Outcome, Option<RejectionReason>), sqlx::Error> {
    let kind: String = row.try_get("kind")?;
    let outcome: String = row.try_get("outcome")?;
    let reason: Option<String> = row.try_get("reason")?;
    let decode = |what: &str, text: &str| -> sqlx::Error {
        sqlx::Error::Protocol(format!("unknown {what} {text:?} in a stored validation"))
    };
    Ok((
        serde_json::from_value(serde_json::Value::String(kind.clone()))
            .map_err(|_| decode("kind", &kind))?,
        serde_json::from_value(serde_json::Value::String(outcome.clone()))
            .map_err(|_| decode("outcome", &outcome))?,
        match reason {
            None => None,
            Some(text) => Some(
                serde_json::from_value(serde_json::Value::String(text.clone()))
                    .map_err(|_| decode("reason", &text))?,
            ),
        },
    ))
}

fn item_from(row: &sqlx::postgres::PgRow) -> Result<ValidationItem, sqlx::Error> {
    let occurred_at: DateTime<Utc> = row.try_get("occurred_at")?;
    let (kind, outcome, reason) = decoded(row)?;
    Ok(ValidationItem {
        id: row.try_get("id")?,
        occurred_at,
        occurred_at_local: local_time(occurred_at),
        kind,
        outcome,
        reason,
        ticket_id: row.try_get("ticket_id")?,
        validator_id: row.try_get("validator_id")?,
        bus_id: row.try_get("bus_id")?,
        of_validation_id: row.try_get("of_validation_id")?,
    })
}

const LIST_SELECT: &str = "SELECT id, occurred_at, kind, outcome, reason, ticket_id, validator_id,
       bus_id, of_validation_id FROM validations WHERE TRUE";

/// `GET /api/v1/admin/validations`
pub async fn list_validations(
    State(state): State<AppState>,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let query = match parse_list_query(&pairs) {
        Ok(query) => query,
        Err(message) => return invalid_request(&message),
    };
    let mut sql = QueryBuilder::<Postgres>::new(LIST_SELECT);
    if let Some(outcome) = query.outcome {
        sql.push(" AND outcome = ").push_bind(name_of(outcome));
    }
    if let Some(reason) = query.reason {
        sql.push(" AND reason = ").push_bind(name_of(reason));
    }
    if let Some(kind) = query.kind {
        sql.push(" AND kind = ").push_bind(name_of(kind));
    }
    if let Some(ticket_id) = query.ticket_id {
        sql.push(" AND ticket_id = ").push_bind(ticket_id);
    }
    if let Some(bus_id) = &query.bus_id {
        sql.push(" AND bus_id = ").push_bind(bus_id.clone());
    }
    if let Some(from) = query.from {
        sql.push(" AND occurred_at >= ").push_bind(from);
    }
    if let Some(to) = query.to {
        sql.push(" AND occurred_at < ").push_bind(to);
    }
    if let Some(id) = query.before_id {
        sql.push(" AND id < ").push_bind(id);
    }
    // One more than asked for tells whether another page follows.
    sql.push(" ORDER BY id DESC LIMIT ")
        .push_bind(i64::from(query.limit) + 1);

    let rows = match sql.build().fetch_all(&state.db).await {
        Ok(rows) => rows,
        Err(cause) => return database_unavailable(&cause),
    };
    let mut items = Vec::with_capacity(rows.len());
    for row in &rows {
        match item_from(row) {
            Ok(item) => items.push(item),
            Err(cause) => {
                tracing::error!(error = %cause, "cannot read a validation");
                return internal_error();
            }
        }
    }
    let next_cursor = if items.len() > query.limit as usize {
        items.truncate(query.limit as usize);
        items.last().map(|item| encode_cursor(item.id))
    } else {
        None
    };
    Json(ValidationPage { items, next_cursor }).into_response()
}

/// The page size and position of a passenger's own history: `limit` and `cursor` only (QRV-018).
pub fn parse_own_query(pairs: &[(String, String)]) -> Result<(u32, Option<i64>), String> {
    check_repeats(pairs)?;
    let (mut limit, mut before_id) = (VALIDATION_PAGE_DEFAULT_LIMIT, None);
    for (name, value) in pairs {
        match name.as_str() {
            "limit" => {
                limit = match value.parse::<u32>() {
                    Ok(n) if (1..=VALIDATION_PAGE_MAX_LIMIT).contains(&n) => n,
                    _ => {
                        return Err(format!(
                            "limit must be a whole number from 1 to {VALIDATION_PAGE_MAX_LIMIT}"
                        ));
                    }
                }
            }
            "cursor" => before_id = Some(decode_cursor(value)?),
            other => {
                return Err(format!(
                    "{other} is not a parameter of a ticket's validations"
                ));
            }
        }
    }
    Ok((limit, before_id))
}

/// `GET /api/v1/tickets/{id}/validations` (QRV-018; FR-46, AUTH-009): the validations recorded
/// for a ticket the caller owns. Another account's ticket, a missing one and a malformed id are
/// all `404`, so the answer does not tell a stranger's ticket from none. Rows without a ticket
/// (invalid and unknown tokens) belong to nobody and are never listed. The row has no account;
/// ownership comes from the ticket (QRV-015).
pub async fn own_ticket_validations(
    State(state): State<AppState>,
    Caller(principal): Caller,
    Path(id): Path<String>,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let Some(account_id) = principal.account_id() else {
        return unauthenticated();
    };
    let (limit, before_id) = match parse_own_query(&pairs) {
        Ok(parsed) => parsed,
        Err(message) => return invalid_request(&message),
    };
    // Ownership is settled before the page is read; a ticket never changes owner.
    let Ok(ticket_id) = Uuid::parse_str(&id) else {
        return not_found("no such ticket");
    };
    match sqlx::query_scalar::<_, Uuid>("SELECT id FROM tickets WHERE id = $1 AND account_id = $2")
        .bind(ticket_id)
        .bind(account_id)
        .fetch_optional(&state.db)
        .await
    {
        Err(cause) => return database_unavailable(&cause),
        Ok(None) => return not_found("no such ticket"),
        Ok(Some(_)) => {}
    }

    let mut sql = QueryBuilder::<Postgres>::new(
        "SELECT id, occurred_at, kind, outcome, reason, bus_id FROM validations WHERE ticket_id = ",
    );
    sql.push_bind(ticket_id);
    if let Some(id) = before_id {
        sql.push(" AND id < ").push_bind(id);
    }
    // One more than asked for tells whether another page follows.
    sql.push(" ORDER BY id DESC LIMIT ")
        .push_bind(i64::from(limit) + 1);
    let rows = match sql.build().fetch_all(&state.db).await {
        Ok(rows) => rows,
        Err(cause) => return database_unavailable(&cause),
    };
    let mut items = Vec::with_capacity(rows.len());
    for row in &rows {
        let item = (|| -> Result<OwnValidationItem, sqlx::Error> {
            let occurred_at: DateTime<Utc> = row.try_get("occurred_at")?;
            let (kind, outcome, reason) = decoded(row)?;
            Ok(OwnValidationItem {
                id: row.try_get("id")?,
                occurred_at,
                occurred_at_local: local_time(occurred_at),
                kind,
                outcome,
                reason,
                bus_id: row.try_get("bus_id")?,
            })
        })();
        match item {
            Ok(item) => items.push(item),
            Err(cause) => {
                tracing::error!(error = %cause, "cannot read a validation");
                return internal_error();
            }
        }
    }
    let next_cursor = if items.len() > limit as usize {
        items.truncate(limit as usize);
        items.last().map(|item| encode_cursor(item.id))
    } else {
        None
    };
    Json(OwnValidationPage { items, next_cursor }).into_response()
}

/// `GET /api/v1/admin/validations/stats`
pub async fn validation_stats(
    State(state): State<AppState>,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let (from, to) = match parse_stats_query(&pairs) {
        Ok(period) => period,
        Err(message) => return invalid_request(&message),
    };
    let rows = sqlx::query_as::<_, (String, Option<String>, i64)>(
        "SELECT kind, reason, count(*) FROM validations
         WHERE occurred_at >= $1 AND occurred_at < $2 GROUP BY kind, reason",
    )
    .bind(from)
    .bind(to)
    .fetch_all(&state.db)
    .await;
    let rows = match rows {
        Ok(rows) => rows,
        Err(cause) => return database_unavailable(&cause),
    };
    let mut stats = ValidationStats {
        from,
        to,
        journeys: 0,
        first: 0,
        transfer: 0,
        rescan: 0,
        rejected: RejectedCounts {
            expired: 0,
            used: 0,
            invalid: 0,
            unknown: 0,
        },
    };
    for (kind, reason, total) in rows {
        let total = u64::try_from(total).unwrap_or(0);
        match (kind.as_str(), reason.as_deref()) {
            ("first", _) => stats.first += total,
            ("transfer", _) => stats.transfer += total,
            ("rescan", _) => stats.rescan += total,
            ("rejected", Some("expired")) => stats.rejected.expired += total,
            ("rejected", Some("used")) => stats.rejected.used += total,
            ("rejected", Some("invalid")) => stats.rejected.invalid += total,
            ("rejected", Some("unknown")) => stats.rejected.unknown += total,
            _ => {
                tracing::error!(kind, "a stored validation has an unknown kind or reason");
                return internal_error();
            }
        }
    }
    // A journey is a first or a transfer; a rescan repeats one and is not counted (R7).
    stats.journeys = stats.first + stats.transfer;
    Json(stats).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
        items
            .iter()
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect()
    }

    #[test]
    fn no_filters_means_the_default_page() {
        let query = parse_list_query(&[]).unwrap();
        assert_eq!(query.limit, VALIDATION_PAGE_DEFAULT_LIMIT);
        assert_eq!(
            query,
            ListQuery {
                limit: 50,
                ..ListQuery::default()
            }
        );
    }

    #[test]
    fn every_filter_is_read() {
        let query = parse_list_query(&pairs(&[
            ("outcome", "rejected"),
            ("reason", "expired"),
            ("kind", "rejected"),
            ("ticket_id", "0b6f6a52-27c1-4d5b-9a8e-0b6a0e7b5f11"),
            ("bus_id", "bus-01"),
            ("from", "2026-11-16T09:00:00Z"),
            ("to", "2026-11-16T10:00:00Z"),
            ("limit", "7"),
            ("cursor", &encode_cursor(42)),
        ]))
        .unwrap();
        assert_eq!(query.outcome, Some(Outcome::Rejected));
        assert_eq!(query.reason, Some(RejectionReason::Expired));
        assert_eq!(query.kind, Some(ValidationKind::Rejected));
        assert_eq!(query.bus_id.as_deref(), Some("bus-01"));
        assert_eq!(query.limit, 7);
        assert_eq!(query.before_id, Some(42));
    }

    #[test]
    fn the_period_of_the_statistics_is_bounded_at_both_ends() {
        let ok = parse_stats_query(&pairs(&[
            ("from", "2026-11-01T00:00:00Z"),
            ("to", "2026-12-02T00:00:00Z"),
        ]));
        assert!(ok.is_ok(), "exactly {STATS_MAX_DAYS} days");
        let long = parse_stats_query(&pairs(&[
            ("from", "2026-11-01T00:00:00Z"),
            ("to", "2026-12-02T00:00:01Z"),
        ]));
        assert!(long.unwrap_err().contains("31 days"));
        assert!(parse_stats_query(&[]).unwrap_err().contains("required"));
    }
}
