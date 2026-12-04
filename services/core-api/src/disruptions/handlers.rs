//! HTTP routes of feature 005 (`specs/005-disruptions/contracts/http-api.md`).

use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use contracts::disruptions::{
    DisruptionList, LIST_DEFAULT_LIMIT, LIST_MAX_LIMIT, MAX_SCOPE_ID_CHARS, error,
};

use super::store::{self, Cursor, Filter};
use crate::{AppState, http::database_unavailable};

fn invalid_query(message: &str) -> Response {
    platform::error(StatusCode::BAD_REQUEST, error::INVALID_QUERY, message)
}

/// The query of `GET /api/v1/disruptions`, validated: at most one filter, a limit of 1 to 100 and
/// an opaque cursor. An unknown or repeated parameter is refused, so a typo never widens the list.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct PassengerQuery {
    pub filter: Option<Filter>,
    pub limit: u32,
    pub cursor: Option<Cursor>,
}

pub fn parse_passenger_query(pairs: &[(String, String)]) -> Result<PassengerQuery, String> {
    let mut query = PassengerQuery {
        limit: LIST_DEFAULT_LIMIT,
        ..PassengerQuery::default()
    };
    let mut seen: Vec<&str> = Vec::new();
    for (name, value) in pairs {
        if seen.contains(&name.as_str()) {
            return Err(format!("{name} was given more than once"));
        }
        seen.push(name);
        let id = || -> Result<String, String> {
            let id = value.trim();
            if id.is_empty() || id.chars().count() > MAX_SCOPE_ID_CHARS {
                Err(format!(
                    "{name} must be an identifier of 1 to {MAX_SCOPE_ID_CHARS} characters"
                ))
            } else {
                Ok(id.to_owned())
            }
        };
        let filter = match name.as_str() {
            "line" => Some(Filter::Line(id()?)),
            "stop" => Some(Filter::Stop(id()?)),
            "trip" => Some(Filter::Trip(id()?)),
            "limit" => {
                query.limit = value
                    .parse::<u32>()
                    .ok()
                    .filter(|limit| (1..=LIST_MAX_LIMIT).contains(limit))
                    .ok_or_else(|| {
                        format!("limit must be a whole number from 1 to {LIST_MAX_LIMIT}")
                    })?;
                None
            }
            "cursor" => {
                query.cursor = Some(
                    store::decode_cursor(value).ok_or("cursor is not one this list returned")?,
                );
                None
            }
            other => return Err(format!("{other} is not a parameter of the disruption list")),
        };
        if let Some(filter) = filter {
            if query.filter.is_some() {
                return Err("give at most one of line, stop and trip".to_owned());
            }
            query.filter = Some(filter);
        }
    }
    Ok(query)
}

/// `GET /api/v1/disruptions` (P, DIS-019, DIS-020, DIS-024, DIS-027).
pub async fn list_public(
    State(state): State<AppState>,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let query = match parse_passenger_query(&pairs) {
        Ok(query) => query,
        Err(message) => return invalid_query(&message),
    };
    let page = store::passenger_page(
        &state.db,
        query.filter.as_ref(),
        query.cursor.as_ref(),
        query.limit,
        state.active_timetable.as_str(),
    )
    .await;
    let (items, next) = match page {
        Ok(Some(page)) => page,
        Ok(None) => {
            return crate::http::not_found("no such line, stop or trip in service");
        }
        Err(cause) => return database_unavailable(&cause),
    };
    let processing = match state.db.acquire().await {
        Ok(mut conn) => store::processing(&mut conn, &state.disruptions).await,
        Err(cause) => Err(cause),
    };
    let processing = match processing {
        Ok(processing) => processing,
        Err(cause) => return database_unavailable(&cause),
    };
    Json(DisruptionList {
        items: items.iter().map(store::Stored::passenger).collect(),
        next_cursor: next.as_ref().map(store::encode_cursor),
        automatic_may_be_out_of_date: processing.may_be_out_of_date,
    })
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn one_filter_a_limit_and_a_cursor_are_read() {
        let query =
            parse_passenger_query(&pairs(&[("stop", "portagem"), ("limit", "10")])).unwrap();
        assert_eq!(query.filter, Some(Filter::Stop("portagem".into())));
        assert_eq!(query.limit, 10);
        assert_eq!(
            parse_passenger_query(&[]).unwrap().limit,
            LIST_DEFAULT_LIMIT
        );
    }

    #[test]
    fn two_filters_unknown_or_repeated_parameters_and_bad_values_are_refused() {
        for bad in [
            vec![("line", "U1"), ("stop", "portagem")],
            vec![("line", "U1"), ("line", "U2")],
            vec![("lines", "U1")],
            vec![("limit", "0")],
            vec![("limit", "101")],
            vec![("limit", "ten")],
            vec![("cursor", "nope")],
            vec![("trip", "")],
        ] {
            assert!(parse_passenger_query(&pairs(&bad)).is_err(), "{bad:?}");
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Staff routes (US3, T025 to T027)

mod staff_routes {
    use axum::{
        Json,
        extract::{Path, Query, State},
        http::{HeaderMap, StatusCode},
        response::{IntoResponse, Response},
    };
    use contracts::{
        api::{IDEMPOTENCY_CONFLICT, IDEMPOTENCY_KEY_HEADER},
        auth::error as auth_error,
        disruptions::{
            DisruptionInput, DisruptionOrigin, DisruptionScope, DisruptionSource, DisruptionStatus,
            EditInput, LIST_DEFAULT_LIMIT, LIST_MAX_LIMIT, StaffDetail, StaffList, VersionInput,
            error,
        },
    };
    use platform::auth::{Caller, PrincipalExt};
    use serde_json::json;
    use uuid::Uuid;

    use crate::{
        AppState,
        disruptions::{
            staff::{self, Actor, Outcome, StaffError, StaffFilter, staff_view},
            store,
        },
        http::{
            ApiJson, client_address, conflict, database_unavailable, invalid_request, not_found,
        },
    };

    fn invalid_query(message: &str) -> Response {
        platform::error(StatusCode::BAD_REQUEST, error::INVALID_QUERY, message)
    }

    fn unauthenticated() -> Response {
        platform::error(
            StatusCode::UNAUTHORIZED,
            auth_error::UNAUTHENTICATED,
            "a staff session is required",
        )
    }

    fn respond(result: Result<Outcome, StaffError>, created: bool) -> Response {
        match result {
            Ok(Outcome::Applied(stored)) => {
                let status = if created {
                    StatusCode::CREATED
                } else {
                    StatusCode::OK
                };
                (status, Json(staff_view(&stored))).into_response()
            }
            Ok(Outcome::Unchanged(stored)) => Json(staff_view(&stored)).into_response(),
            Err(StaffError::Invalid(message)) => invalid_request(&message),
            Err(StaffError::NotFound) => not_found("no such disruption"),
            Err(StaffError::DismissedIsFinal) => conflict(
                error::DISMISSED_IS_FINAL,
                "a dismissed disruption cannot be changed; create a new one",
            ),
            Err(StaffError::VersionConflict(current)) => (
                StatusCode::CONFLICT,
                Json(json!({
                    "error": error::VERSION_CONFLICT,
                    "message": "the disruption changed since it was read",
                    "current": staff_view(&current),
                })),
            )
                .into_response(),
            Err(StaffError::AutomaticAlreadyOpen(newer)) => (
                StatusCode::CONFLICT,
                Json(json!({
                    "error": error::AUTOMATIC_ALREADY_OPEN,
                    "message": "a newer automatic disruption is open for this dated trip",
                    "newer_id": newer,
                })),
            )
                .into_response(),
            Err(StaffError::IdempotencyConflict) => conflict(
                IDEMPOTENCY_CONFLICT,
                "this Idempotency-Key was used with a different body",
            ),
            Err(StaffError::Database(cause)) => {
                tracing::warn!(error = %cause, "disruption staff change failed");
                platform::error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    auth_error::DATABASE_UNAVAILABLE,
                    "service temporarily unavailable",
                )
            }
        }
    }

    fn actor<'a>(state: &'a AppState, caller: &Caller, address: &'a str) -> Option<Actor<'a>> {
        Some(Actor {
            account: caller.0.account_id()?,
            role: caller.0.role()?,
            address,
            sink: state.events.as_ref(),
        })
    }

    fn parse_id(text: &str) -> Option<Uuid> {
        Uuid::parse_str(text).ok()
    }

    /// `POST /api/v1/admin/disruptions` (Op, DIS-008, DIS-013, DIS-028).
    pub async fn create(
        State(state): State<AppState>,
        headers: HeaderMap,
        caller: Caller,
        ApiJson(input): ApiJson<DisruptionInput>,
    ) -> Response {
        let address = client_address(&headers);
        let Some(actor) = actor(&state, &caller, &address) else {
            return unauthenticated();
        };
        let Some(key) = headers
            .get(IDEMPOTENCY_KEY_HEADER)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| Uuid::parse_str(value.trim()).ok())
        else {
            return platform::error(
                StatusCode::BAD_REQUEST,
                auth_error::INVALID_REQUEST,
                "Idempotency-Key header must be a UUID",
            );
        };
        respond(staff::create(&state.db, &actor, key, &input).await, true)
    }

    /// `PUT /api/v1/admin/disruptions/{id}` (Op, DIS-009 to DIS-011).
    pub async fn edit(
        State(state): State<AppState>,
        headers: HeaderMap,
        caller: Caller,
        Path(id): Path<String>,
        ApiJson(input): ApiJson<EditInput>,
    ) -> Response {
        let address = client_address(&headers);
        let Some(actor) = actor(&state, &caller, &address) else {
            return unauthenticated();
        };
        let Some(id) = parse_id(&id) else {
            return not_found("no such disruption");
        };
        respond(staff::edit(&state.db, &actor, id, &input).await, false)
    }

    async fn end(
        state: AppState,
        headers: HeaderMap,
        caller: Caller,
        id: String,
        input: VersionInput,
        dismiss: bool,
    ) -> Response {
        let address = client_address(&headers);
        let Some(actor) = actor(&state, &caller, &address) else {
            return unauthenticated();
        };
        let Some(id) = parse_id(&id) else {
            return not_found("no such disruption");
        };
        respond(
            staff::end(&state.db, &actor, id, input.expected_version, dismiss).await,
            false,
        )
    }

    /// `POST /api/v1/admin/disruptions/{id}/close` (Op).
    pub async fn close(
        State(state): State<AppState>,
        headers: HeaderMap,
        caller: Caller,
        Path(id): Path<String>,
        ApiJson(input): ApiJson<VersionInput>,
    ) -> Response {
        end(state, headers, caller, id, input, false).await
    }

    /// `POST /api/v1/admin/disruptions/{id}/dismiss` (Op).
    pub async fn dismiss(
        State(state): State<AppState>,
        headers: HeaderMap,
        caller: Caller,
        Path(id): Path<String>,
        ApiJson(input): ApiJson<VersionInput>,
    ) -> Response {
        end(state, headers, caller, id, input, true).await
    }

    fn parse_staff_query(
        pairs: &[(String, String)],
    ) -> Result<(StaffFilter, Option<store::Cursor>, u32), String> {
        let mut filter = StaffFilter::default();
        let mut cursor = None;
        let mut limit = LIST_DEFAULT_LIMIT;
        let mut scope_kind = None;
        let mut scope_id = None;
        let mut seen: Vec<&str> = Vec::new();
        let instant = |name: &str, value: &str| {
            value
                .parse::<chrono::DateTime<chrono::Utc>>()
                .map_err(|_| format!("{name} must be an RFC 3339 instant"))
        };
        for (name, value) in pairs {
            if seen.contains(&name.as_str()) {
                return Err(format!("{name} was given more than once"));
            }
            seen.push(name);
            match name.as_str() {
                "status" => {
                    filter.status = Some(match value.as_str() {
                        "active" => DisruptionStatus::Active,
                        "closed" => DisruptionStatus::Closed,
                        "dismissed" => DisruptionStatus::Dismissed,
                        _ => return Err("status must be active, closed or dismissed".into()),
                    })
                }
                "origin" => {
                    filter.origin = Some(match value.as_str() {
                        "automatic" => DisruptionOrigin::Automatic,
                        "operator" => DisruptionOrigin::Operator,
                        _ => return Err("origin must be automatic or operator".into()),
                    })
                }
                "source" => {
                    filter.source = Some(match value.as_str() {
                        "telemetry" => DisruptionSource::Telemetry,
                        "operator" => DisruptionSource::Operator,
                        _ => return Err("source must be telemetry or operator".into()),
                    })
                }
                "scope_kind" => scope_kind = Some(value.clone()),
                "scope_id" => scope_id = Some(value.clone()),
                "from" => filter.from = Some(instant("from", value)?),
                "to" => filter.to = Some(instant("to", value)?),
                "limit" => {
                    limit = value
                        .parse::<u32>()
                        .ok()
                        .filter(|limit| (1..=LIST_MAX_LIMIT).contains(limit))
                        .ok_or_else(|| {
                            format!("limit must be a whole number from 1 to {LIST_MAX_LIMIT}")
                        })?
                }
                "cursor" => {
                    cursor = Some(
                        store::decode_cursor(value)
                            .ok_or("cursor is not one this list returned")?,
                    )
                }
                other => return Err(format!("{other} is not a parameter of the staff list")),
            }
        }
        filter.scope = match (scope_kind.as_deref(), scope_id) {
            (None, None) => None,
            (Some("line"), Some(id)) => Some(DisruptionScope::Line(id)),
            (Some("stop"), Some(id)) => Some(DisruptionScope::Stop(id)),
            (Some("trip"), Some(id)) => Some(DisruptionScope::Trip(id)),
            _ => return Err("give scope_kind (line, stop or trip) and scope_id together".into()),
        };
        Ok((filter, cursor, limit))
    }

    /// `GET /api/v1/admin/disruptions` (Op, DIS-021, DIS-027).
    pub async fn list(
        State(state): State<AppState>,
        Query(pairs): Query<Vec<(String, String)>>,
    ) -> Response {
        let (filter, cursor, limit) = match parse_staff_query(&pairs) {
            Ok(query) => query,
            Err(message) => return invalid_query(&message),
        };
        let page = staff::staff_page(&state.db, &filter, cursor.as_ref(), limit).await;
        let (items, next) = match page {
            Ok(page) => page,
            Err(cause) => return database_unavailable(&cause),
        };
        let processing = match state.db.acquire().await {
            Ok(mut conn) => store::processing(&mut conn, &state.disruptions).await,
            Err(cause) => Err(cause),
        };
        match processing {
            Ok(processing) => Json(StaffList {
                items: items.iter().map(staff_view).collect(),
                next_cursor: next.as_ref().map(store::encode_cursor),
                processing,
            })
            .into_response(),
            Err(cause) => database_unavailable(&cause),
        }
    }

    /// `GET /api/v1/admin/disruptions/{id}` (Op, DIS-021).
    pub async fn get(State(state): State<AppState>, Path(id): Path<String>) -> Response {
        let Some(id) = parse_id(&id) else {
            return not_found("no such disruption");
        };
        let mut conn = match state.db.acquire().await {
            Ok(conn) => conn,
            Err(cause) => return database_unavailable(&cause),
        };
        let stored = match store::read(&mut conn, id, false).await {
            Ok(Some(stored)) => stored,
            Ok(None) => return not_found("no such disruption"),
            Err(cause) => return database_unavailable(&cause),
        };
        match staff::history(&mut conn, id).await {
            Ok(history) => Json(StaffDetail {
                disruption: staff_view(&stored),
                history,
            })
            .into_response(),
            Err(cause) => database_unavailable(&cause),
        }
    }
}

pub use staff_routes::{close, create, dismiss, edit, get as get_staff, list as list_staff};
