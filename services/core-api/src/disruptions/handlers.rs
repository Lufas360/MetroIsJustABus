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
