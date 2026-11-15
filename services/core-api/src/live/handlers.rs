//! Live-data routes. Their access rules are declared in [`crate::access`].

use std::{convert::Infallible, time::Duration};

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
};
use chrono::Utc;
use futures::stream;

use super::{
    hub::{LiveEvent, Subscription},
    store,
};
use crate::{
    AppState, http,
    network::answers::{Answer, begin_read},
};

fn reply<T: serde::Serialize>(answer: Answer<T>) -> Response {
    match answer {
        Ok(body) => Json(body).into_response(),
        Err(fail) => fail.into_response(),
    }
}

/// `GET /api/v1/vehicles` (FR-13, LIV-002): read from stored state, so it answers without NATS
/// and with the database unreachable answers `503 database_unavailable` like the network routes.
pub async fn list_vehicles(State(state): State<AppState>) -> Response {
    reply(
        async {
            let mut tx = begin_read(&state.db).await?;
            Ok(store::list_vehicles(&mut tx, Utc::now()).await?)
        }
        .await,
    )
}

/// `GET /api/v1/live/trips` (LIV-013): active trips with their current delay. Its access row
/// awaits review, so [`crate::access`] still answers 501 for this path.
pub async fn list_live_trips(State(state): State<AppState>) -> Response {
    reply(
        async {
            let mut tx = begin_read(&state.db).await?;
            Ok(store::list_live_trips(&mut tx).await?)
        }
        .await,
    )
}

/// `GET /api/v1/live/trips/{dated_trip_id}` (LIV-013): one trip, active or ended, with its
/// matched stop events; `404` if it never became active. Not routed yet, as above.
pub async fn live_trip_detail(
    State(state): State<AppState>,
    Path(dated_trip_id): Path<String>,
) -> Response {
    reply(
        async {
            let mut tx = begin_read(&state.db).await?;
            match store::live_trip_detail(&mut tx, &dated_trip_id).await? {
                Some(detail) => Ok(detail),
                None => Err(http::not_found("no such live trip").into()),
            }
        }
        .await,
    )
}

fn live_unavailable(message: &str) -> Response {
    let mut response =
        platform::error(StatusCode::SERVICE_UNAVAILABLE, "live_unavailable", message);
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from_static("3"));
    response
}

fn sse_event(event: &LiveEvent) -> Event {
    Event::default()
        .event(event.name())
        .data(event.data().to_string())
}

/// `GET /api/v1/live` (FR-15, LIV-011): Server-Sent Events, a `snapshot` first and then
/// changes. Its access row awaits review, so [`crate::access`] still answers 501 for this path.
pub async fn live_stream(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let address = http::client_address(&headers);
    let subscription = match state.live.subscribe(&address) {
        Ok(subscription) => subscription,
        Err(super::hub::Refused::NotLoaded) => {
            return live_unavailable("the live state is not loaded yet");
        }
        Err(super::hub::Refused::Full) => {
            return live_unavailable("too many live streams on this instance");
        }
        Err(super::hub::Refused::TooManyFromAddress) => {
            let mut response = platform::error(
                StatusCode::TOO_MANY_REQUESTS,
                contracts::auth::error::RATE_LIMITED,
                "too many live streams from this address",
            );
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static("3"));
            return response;
        }
    };
    let events = stream::unfold(
        (subscription, true),
        |(mut subscription, first): (Subscription, bool)| async move {
            let event = subscription.next().await?;
            let mut sse = sse_event(&event);
            if first {
                // Clients reconnect after 3 s; no `id:` is sent, so every reconnect starts with a
                // snapshot (contracts/http-api.md).
                sse = sse.retry(Duration::from_millis(3000));
            }
            Some((Ok::<_, Infallible>(sse), (subscription, false)))
        },
    );
    let mut response = Sse::new(events)
        .keep_alive(
            KeepAlive::new()
                .interval(Duration::from_secs(15))
                .text("keep-alive"),
        )
        .into_response();
    // nginx must not buffer the stream (research R7).
    response
        .headers_mut()
        .insert("x-accel-buffering", HeaderValue::from_static("no"));
    response
}
