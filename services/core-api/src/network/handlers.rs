//! Public, read-only network routes (NET-015 to NET-020).

use axum::{
    Json,
    extract::{Path, Query, State},
    response::{IntoResponse, Response},
};
use chrono::NaiveDate;
use serde::Deserialize;

use super::{
    answers::{Answer, begin_read, invalid_date, invalid_query, require_loaded},
    query,
};
use crate::{AppState, http};

fn reply<T: serde::Serialize>(answer: Answer<T>) -> Response {
    match answer {
        Ok(body) => Json(body).into_response(),
        Err(fail) => fail.into_response(),
    }
}

pub async fn list_lines(State(state): State<AppState>) -> Response {
    reply(
        async {
            let mut tx = begin_read(&state.db).await?;
            require_loaded(&mut tx).await?;
            query::lines(&mut tx).await
        }
        .await,
    )
}

pub async fn get_line(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    reply(
        async {
            let mut tx = begin_read(&state.db).await?;
            require_loaded(&mut tx).await?;
            match query::line(&mut tx, &id).await? {
                Some(line) => Ok(line),
                None => Err(http::not_found("no such line").into()),
            }
        }
        .await,
    )
}

pub async fn list_stops(State(state): State<AppState>) -> Response {
    reply(
        async {
            let mut tx = begin_read(&state.db).await?;
            require_loaded(&mut tx).await?;
            query::stops(&mut tx).await
        }
        .await,
    )
}

pub async fn get_stop(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    reply(
        async {
            let mut tx = begin_read(&state.db).await?;
            require_loaded(&mut tx).await?;
            match query::stop(&mut tx, &id).await? {
                Some(stop) => Ok(stop),
                None => Err(http::not_found("no such stop").into()),
            }
        }
        .await,
    )
}

#[derive(Deserialize)]
pub struct TripsQuery {
    date: Option<String>,
    line: Option<String>,
    stop: Option<String>,
}

#[derive(Deserialize)]
pub struct TripQuery {
    date: Option<String>,
}

/// A real date written as `YYYY-MM-DD` (NET-017).
fn service_date(text: Option<&str>) -> Answer<NaiveDate> {
    text.filter(|t| t.len() == 10)
        .and_then(|t| NaiveDate::parse_from_str(t, "%Y-%m-%d").ok())
        .ok_or_else(|| invalid_date().into())
}

pub async fn list_trips(
    State(state): State<AppState>,
    Query(query): Query<TripsQuery>,
) -> Response {
    reply(
        async {
            let date = service_date(query.date.as_deref())?;
            if query.line.is_some() == query.stop.is_some() {
                return Err(invalid_query().into());
            }
            let mut tx = begin_read(&state.db).await?;
            require_loaded(&mut tx).await?;
            let active = state.active_timetable;
            match (&query.line, &query.stop) {
                (Some(line), _) => query::trips_of_line(&mut tx, line, date, active).await,
                (_, Some(stop)) => query::trips_at_stop(&mut tx, stop, date, active).await,
                _ => Err(invalid_query().into()),
            }
        }
        .await,
    )
}

pub async fn get_trip(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<TripQuery>,
) -> Response {
    reply(
        async {
            let date = service_date(query.date.as_deref())?;
            let mut tx = begin_read(&state.db).await?;
            require_loaded(&mut tx).await?;
            query::trip(&mut tx, &id, date, state.active_timetable).await
        }
        .await,
    )
}

pub async fn get_sources(State(state): State<AppState>) -> Response {
    reply(
        async {
            let mut tx = begin_read(&state.db).await?;
            require_loaded(&mut tx).await?;
            query::sources(&mut tx, state.active_timetable).await
        }
        .await,
    )
}
