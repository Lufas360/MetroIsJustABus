//! Public, read-only network routes (NET-015 to NET-020).

use axum::{
    Json,
    extract::{Path, State},
    response::{IntoResponse, Response},
};

use super::{
    answers::{Answer, begin_read, require_loaded},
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
