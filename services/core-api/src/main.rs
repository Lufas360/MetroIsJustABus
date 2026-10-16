//! Core backend: network, disruptions, accounts, tickets, validations and occupancy.

mod outbox;
mod routes;
mod telemetry;

use async_nats::jetstream;
use platform::{BoxError, Readiness, env_or, messaging};

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

#[derive(Clone)]
pub struct AppState {
    pub db: sqlx::PgPool,
    pub vehicles: telemetry::LiveVehicles,
}

#[tokio::main]
async fn main() -> Result<(), BoxError> {
    platform::init_tracing();
    let db = platform::connect_db(&env_or(
        "DATABASE_URL",
        "postgres://metro:metro@127.0.0.1:5432/core",
    ))?;
    let nats = messaging::connect(&env_or("NATS_URL", "nats://127.0.0.1:4222")).await?;
    let js = jetstream::new(nats.clone());

    let state = AppState {
        db: db.clone(),
        vehicles: telemetry::LiveVehicles::default(),
    };
    tokio::spawn(platform::migrate_with_retry(db.clone(), &MIGRATOR));
    tokio::spawn(outbox::relay(db.clone(), js.clone()));
    tokio::spawn(telemetry::consume_positions(js, state.vehicles.clone()));

    platform::serve(
        "core-api",
        8080,
        routes::router(state),
        Readiness::new().db(db).nats(nats),
    )
    .await
}
