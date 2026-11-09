//! Core backend binary: reads the environment and serves [`core_api::access::router`].

use async_nats::jetstream;
use core_api::{
    AppState, MIGRATOR, access, bootstrap, bootstrap::AuthConfig, network, outbox, telemetry,
};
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

    // Refuse an unknown timetable before touching any dependency (NET-013).
    let active = network::ActiveTimetable::from_lookup(|name| std::env::var(name).ok())
        .inspect_err(|error| tracing::error!("{error}"))?;

    let db = platform::connect_db(&env_or(
        "DATABASE_URL",
        "postgres://metro:metro@127.0.0.1:5432/core",
    ))?;
    let nats = messaging::connect(&env_or("NATS_URL", "nats://127.0.0.1:4222")).await?;
    let js = jetstream::new(nats.clone());

    let state = AppState::new(db.clone(), config)?.with_active_timetable(active);
    tokio::spawn({
        let (db, config) = (db.clone(), state.config.clone());
        let (passwords, status) = (state.passwords.clone(), state.bootstrap.clone());
        let network_status = state.network.clone();
        async move {
            platform::migrate_with_retry(db.clone(), &MIGRATOR).await;
            tokio::join!(
                bootstrap::run_with_retry(db.clone(), config, passwords, status),
                network::load::run_with_retry(db, network_status),
            );
        }
    });
    tokio::spawn(outbox::relay(db.clone(), js.clone()));
    tokio::spawn(telemetry::consume_positions(js, state.vehicles.clone()));

    let bootstrap_status = state.bootstrap.clone();
    let network_status = state.network.clone();
    platform::serve(
        "core-api",
        8080,
        access::router(state),
        Readiness::new()
            .db(db)
            .nats(nats)
            .extra(
                "bootstrap",
                std::sync::Arc::new(move || bootstrap_status.check()),
            )
            .extra(
                "network",
                std::sync::Arc::new(move || network_status.check()),
            ),
    )
    .await
}
