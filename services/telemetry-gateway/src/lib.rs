//! Authenticated bus ingestion (FR-09, FR-12, FR-17, FR-43).
pub mod retention;

use std::{future::Future, pin::Pin, sync::Arc, time::Duration};

use async_nats::jetstream;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State, rejection::JsonRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};
use chrono::{DateTime, Utc};
use contracts::{
    Envelope, Event,
    auth::{Access, DeviceType, Principal},
    telemetry::{PositionReport, TelemetryMessage},
};
use platform::{
    BoxError,
    auth::{AuthState, Caller, authorize},
    error,
};
use uuid::Uuid;

/// A serialized event, stable across retries of the same report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Publication {
    pub subject: String,
    pub event_id: String,
    pub payload: Vec<u8>,
}

pub type PublishFuture<'a> = Pin<Box<dyn Future<Output = Result<(), BoxError>> + Send + 'a>>;

/// Success means the broker has acknowledged the publication.
pub trait Publisher: Send + Sync + 'static {
    fn publish(&self, event: Publication) -> PublishFuture<'_>;
}

pub struct JetStreamPublisher(pub jetstream::Context);

impl Publisher for JetStreamPublisher {
    fn publish(&self, event: Publication) -> PublishFuture<'_> {
        Box::pin(async move {
            let headers = retention::headers(&event.event_id, &event.subject);
            self.0
                .publish_with_headers(event.subject, headers, event.payload.into())
                .await?
                .await?;
            Ok(())
        })
    }
}

#[derive(Clone)]
struct AppState {
    publisher: Arc<dyn Publisher>,
}

/// The existing 002 device contract is the only source of bus authorization.
pub fn router(auth: AuthState, publisher: Arc<dyn Publisher>) -> Router {
    Router::new()
        .route(
            "/api/v1/telemetry",
            authorize(post(ingest), auth, Access::Device(&[DeviceType::Bus])),
        )
        .layer(DefaultBodyLimit::max(64 * 1024))
        .with_state(AppState { publisher })
}

fn identifier(id: &str) -> bool {
    (2..=63).contains(&id.len())
        && (id.as_bytes()[0].is_ascii_lowercase() || id.as_bytes()[0].is_ascii_digit())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn validate(message: &TelemetryMessage, now: DateTime<Utc>) -> Result<(), &'static str> {
    if !identifier(message.vehicle_id()) {
        return Err("invalid vehicle identifier");
    }
    if message.sequence() == 0 || message.sequence() > i64::MAX as u64 {
        return Err("sequence must be between 1 and 9223372036854775807");
    }
    if message.recorded_at() > now + chrono::Duration::seconds(60) {
        return Err("recorded_at is in the future");
    }
    if let TelemetryMessage::Position(PositionReport { lat, lon, .. }) = message
        && (!lat.is_finite()
            || !lon.is_finite()
            || !(-90.0..=90.0).contains(lat)
            || !(-180.0..=180.0).contains(lon))
    {
        return Err("coordinates out of range");
    }
    let (trip, stop) = match message {
        TelemetryMessage::Position(v) => (v.trip_id.as_deref(), None),
        TelemetryMessage::Stop(v) => (Some(v.trip_id.as_str()), Some(v.stop_id.as_str())),
        TelemetryMessage::PassengerCount(v) => (Some(v.trip_id.as_str()), Some(v.stop_id.as_str())),
        TelemetryMessage::Status(_) => (None, None),
    };
    let network_id = |id: &str| {
        !id.is_empty()
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
    };
    if let Some(trip) = trip {
        let valid = trip.rsplit_once('@').is_some_and(|(planned, date)| {
            network_id(planned)
                && date.len() == 10
                && date
                    .parse::<chrono::NaiveDate>()
                    .is_ok_and(|d| d.to_string() == date)
        });
        if !valid {
            return Err("invalid dated trip identifier");
        }
    }
    if stop.is_some_and(|id| !network_id(id)) {
        return Err("invalid stop identifier");
    }
    Ok(())
}

fn publication(message: TelemetryMessage) -> Result<Publication, serde_json::Error> {
    fn wrap<T: Event>(
        id: Uuid,
        data: T,
        at: DateTime<Utc>,
    ) -> Result<Publication, serde_json::Error> {
        let subject = data.subject();
        let envelope = Envelope {
            event_id: id,
            event_type: T::TYPE.to_owned(),
            schema_version: T::VERSION,
            occurred_at: at,
            data,
        };
        Ok(Publication {
            subject,
            event_id: id.to_string(),
            payload: serde_json::to_vec(&envelope)?,
        })
    }
    let id = message.event_id();
    let at = message.recorded_at();
    match message {
        TelemetryMessage::Position(data) => wrap(id, data, at),
        TelemetryMessage::Stop(data) => wrap(id, data, at),
        TelemetryMessage::PassengerCount(data) => wrap(id, data, at),
        TelemetryMessage::Status(data) => wrap(id, data, at),
    }
}

async fn ingest(
    State(state): State<AppState>,
    Caller(principal): Caller,
    body: Result<Json<TelemetryMessage>, JsonRejection>,
) -> Response {
    let message = match body {
        Ok(Json(message)) => message,
        Err(rejection) => {
            let status = if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
                StatusCode::PAYLOAD_TOO_LARGE
            } else {
                StatusCode::UNPROCESSABLE_ENTITY
            };
            // Extractor error text may contain request data; never echo/log it.
            return error(status, "invalid_telemetry", "invalid telemetry JSON body");
        }
    };
    if !matches!(principal, Principal::Device { ref id, device_type: DeviceType::Bus } if id == message.vehicle_id())
    {
        return error(StatusCode::FORBIDDEN, "forbidden", "not allowed");
    }
    if let Err(reason) = validate(&message, Utc::now()) {
        return error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_telemetry",
            reason,
        );
    }
    let event = match publication(message) {
        Ok(event) => event,
        Err(_) => {
            return error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "cannot encode telemetry",
            );
        }
    };
    match tokio::time::timeout(Duration::from_secs(2), state.publisher.publish(event)).await {
        Ok(Ok(())) => StatusCode::ACCEPTED.into_response(),
        _ => error(
            StatusCode::SERVICE_UNAVAILABLE,
            "broker_unavailable",
            "Telemetry not accepted; retry with the same sequence",
        ),
    }
}
