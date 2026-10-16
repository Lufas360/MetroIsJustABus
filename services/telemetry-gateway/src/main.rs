//! Telemetry gateway: authenticates buses, validates messages and publishes them to
//! JetStream with deterministic ids so retries are deduplicated (FR-09, FR-12, FR-17).

use std::{collections::HashMap, sync::Arc, time::Duration};

use async_nats::jetstream;
use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
};
use chrono::Utc;
use contracts::{
    Envelope, TELEMETRY_STREAM,
    telemetry::{PositionReport, TelemetryMessage},
};
use platform::{BoxError, Readiness, env_or, error, messaging};

#[derive(Clone)]
struct AppState {
    js: jetstream::Context,
    /// vehicle id -> device key. Development only: FR-40 moves keys into core-api.
    device_keys: Arc<HashMap<String, String>>,
}

#[tokio::main]
async fn main() -> Result<(), BoxError> {
    platform::init_tracing();
    let nats = messaging::connect(&env_or("NATS_URL", "nats://127.0.0.1:4222")).await?;
    let js = jetstream::new(nats.clone());
    let device_keys = parse_device_keys(&env_or("DEVICE_KEYS", ""));
    if device_keys.is_empty() {
        tracing::warn!("DEVICE_KEYS is empty; every bus will be rejected");
    }

    let stream_js = js.clone();
    tokio::spawn(async move {
        messaging::ensure_stream_with_retry(
            &stream_js,
            TELEMETRY_STREAM,
            &["telemetry.v1.>"],
            Duration::from_secs(24 * 3600),
        )
        .await;
    });

    let state = AppState {
        js,
        device_keys: Arc::new(device_keys),
    };
    let app = Router::new()
        .route("/api/v1/telemetry", post(ingest))
        .with_state(state);
    platform::serve("telemetry-gateway", 8083, app, Readiness::new().nats(nats)).await
}

/// Parses `bus-01:key1,bus-02:key2`.
fn parse_device_keys(raw: &str) -> HashMap<String, String> {
    raw.split(',')
        .filter_map(|pair| pair.split_once(':'))
        .map(|(vehicle, key)| (vehicle.trim().to_owned(), key.trim().to_owned()))
        .filter(|(vehicle, key)| !vehicle.is_empty() && !key.is_empty())
        .collect()
}

fn validate(message: &TelemetryMessage) -> Result<(), String> {
    if message.sequence() == 0 {
        return Err("sequence must start at 1".into());
    }
    if message.recorded_at() > Utc::now() + chrono::Duration::seconds(60) {
        return Err("recorded_at is in the future".into());
    }
    if let TelemetryMessage::Position(PositionReport { lat, lon, .. }) = message
        && (!(-90.0..=90.0).contains(lat) || !(-180.0..=180.0).contains(lon))
    {
        return Err("coordinates out of range".into());
    }
    Ok(())
}

async fn ingest(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(message): Json<TelemetryMessage>,
) -> Response {
    let key = headers.get("x-device-key").and_then(|v| v.to_str().ok());
    if key.is_none()
        || state
            .device_keys
            .get(message.vehicle_id())
            .map(String::as_str)
            != key
    {
        return error(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "Unknown vehicle or device key",
        );
    }
    if let Err(reason) = validate(&message) {
        return error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_telemetry",
            reason,
        );
    }

    let id = message.event_id();
    let published = tokio::time::timeout(Duration::from_secs(2), async {
        match message {
            TelemetryMessage::Position(m) => {
                messaging::publish(&state.js, &Envelope::with_id(id, m)).await
            }
            TelemetryMessage::Stop(m) => {
                messaging::publish(&state.js, &Envelope::with_id(id, m)).await
            }
            TelemetryMessage::PassengerCount(m) => {
                messaging::publish(&state.js, &Envelope::with_id(id, m)).await
            }
            TelemetryMessage::Status(m) => {
                messaging::publish(&state.js, &Envelope::with_id(id, m)).await
            }
        }
    })
    .await;
    match published {
        Ok(Ok(())) => StatusCode::ACCEPTED.into_response(),
        Ok(Err(e)) => unavailable(e.to_string()),
        Err(_) => unavailable("publish timed out".into()),
    }
}

/// The bus retries with the same sequence; JetStream drops the duplicate if it did land.
fn unavailable(reason: String) -> Response {
    tracing::warn!(%reason, "telemetry not published");
    error(
        StatusCode::SERVICE_UNAVAILABLE,
        "broker_unavailable",
        "Telemetry not accepted; retry with the same sequence",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn position(sequence: u64, lat: f64) -> TelemetryMessage {
        TelemetryMessage::Position(PositionReport {
            vehicle_id: "bus-01".into(),
            trip_id: None,
            lat,
            lon: -8.4,
            recorded_at: Utc::now(),
            sequence,
        })
    }

    #[test]
    fn parses_device_keys_and_skips_malformed_pairs() {
        let keys = parse_device_keys("bus-01:a, bus-02:b,broken,:c");
        assert_eq!(keys.len(), 2);
        assert_eq!(keys["bus-02"], "b");
    }

    #[test]
    fn rejects_invalid_messages() {
        assert!(validate(&position(1, 40.2)).is_ok());
        assert!(validate(&position(0, 40.2)).is_err());
        assert!(validate(&position(1, 91.0)).is_err());
    }
}
