//! Simulated buses that report telemetry to the gateway like real vehicles (FR-16).

mod route;

use std::{sync::Arc, time::Duration};

use axum::{
    Json, Router,
    extract::State,
    routing::{get, post},
};
use chrono::Utc;
use contracts::telemetry::{PositionReport, TelemetryMessage};
use platform::{BoxError, Readiness, env_or, not_implemented};
use serde::Serialize;
use tokio::sync::RwLock;

/// Bus speed along the route, about 30 km/h.
const SPEED_M_PER_S: f64 = 8.0;

#[derive(Debug, Clone, Serialize)]
struct Bus {
    vehicle_id: String,
    #[serde(skip)]
    key: String,
    distance_m: f64,
    sequence: u64,
    lat: f64,
    lon: f64,
    last_send_ok: bool,
}

type Fleet = Arc<RwLock<Vec<Bus>>>;

#[tokio::main]
async fn main() -> Result<(), BoxError> {
    platform::init_tracing();
    let gateway = env_or("GATEWAY_URL", "http://127.0.0.1:8083");
    let tick = Duration::from_secs(env_or("TICK_SECONDS", "5").parse()?);
    let route = route::Route::placeholder();

    let fleet: Fleet = Arc::new(RwLock::new(
        env_or("DEVICE_KEYS", "")
            .split(',')
            .filter_map(|pair| pair.split_once(':'))
            .enumerate()
            .map(|(index, (vehicle, key))| Bus {
                vehicle_id: vehicle.trim().to_owned(),
                key: key.trim().to_owned(),
                // Spread buses along the route.
                distance_m: index as f64 * 600.0,
                sequence: 0,
                lat: 0.0,
                lon: 0.0,
                last_send_ok: false,
            })
            .collect(),
    ));
    tracing::info!(buses = fleet.read().await.len(), %gateway, "simulator starting");
    tokio::spawn(drive(fleet.clone(), route, gateway, tick));

    let app = Router::new()
        .route("/api/v1/vehicles", get(list))
        // Inject delay, breakdown, offline or duplicate messages (FR-16).
        .route(
            "/api/v1/vehicles/{id}/faults",
            post(|| async { not_implemented("FR-16") }),
        )
        .with_state(fleet);
    platform::serve("bus-simulator", 8084, app, Readiness::new()).await
}

async fn list(State(fleet): State<Fleet>) -> Json<Vec<Bus>> {
    Json(fleet.read().await.clone())
}

async fn drive(fleet: Fleet, route: route::Route, gateway: String, tick: Duration) {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(2))
        .build()
        .expect("HTTP client");
    let url = format!("{gateway}/api/v1/telemetry");
    let mut interval = tokio::time::interval(tick);
    loop {
        interval.tick().await;
        let buses = {
            let mut fleet = fleet.write().await;
            for bus in fleet.iter_mut() {
                bus.distance_m += SPEED_M_PER_S * tick.as_secs_f64();
                (bus.lat, bus.lon) = route.position_at(bus.distance_m);
                bus.sequence += 1;
            }
            fleet.clone()
        };
        for bus in buses {
            let message = TelemetryMessage::Position(PositionReport {
                vehicle_id: bus.vehicle_id.clone(),
                trip_id: None,
                lat: bus.lat,
                lon: bus.lon,
                recorded_at: Utc::now(),
                sequence: bus.sequence,
            });
            let ok = client
                .post(&url)
                .header("x-device-key", &bus.key)
                .json(&message)
                .send()
                .await
                .is_ok_and(|response| response.status().is_success());
            if !ok {
                tracing::warn!(vehicle = %bus.vehicle_id, "telemetry not accepted");
            }
            if let Some(stored) = fleet
                .write()
                .await
                .iter_mut()
                .find(|b| b.vehicle_id == bus.vehicle_id)
            {
                stored.last_send_ok = ok;
            }
        }
    }
}
