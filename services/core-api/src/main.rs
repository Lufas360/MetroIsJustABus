//! Core backend binary: reads the environment and serves [`core_api::access::router`].

use async_nats::jetstream;
use core_api::{AppState, MIGRATOR, access, bootstrap::AuthConfig, outbox, telemetry};
use platform::{BoxError, Readiness, env_or, messaging};

#[tokio::main]
async fn main() -> Result<(), BoxError> {
    platform::init_tracing();

    // Refuse unsafe auth settings before touching any dependency (AUTH-016).
    let config = AuthConfig::from_env();
    match config.validate() {
        Ok(warnings) => warnings
            .iter()
            .for_each(|warning| tracing::warn!("{warning}")),
        Err(error) => {
            tracing::error!("{error}");
            return Err(error.into());
        }
    }

    let db = platform::connect_db(&env_or(
        "DATABASE_URL",
        "postgres://metro:metro@127.0.0.1:5432/core",
    ))?;
    let nats = messaging::connect(&env_or("NATS_URL", "nats://127.0.0.1:4222")).await?;
    let js = jetstream::new(nats.clone());

    let state = AppState::new(db.clone(), config)?;
    tokio::spawn(platform::migrate_with_retry(db.clone(), &MIGRATOR));
    tokio::spawn(outbox::relay(db.clone(), js.clone()));
    tokio::spawn(telemetry::consume_positions(js, state.vehicles.clone()));

    platform::serve(
        "core-api",
        8080,
        access::router(state),
        Readiness::new().db(db).nats(nats),
    )
    .await
}
