//! Core backend binary: reads the environment and serves [`core_api::access::router`].

use async_nats::jetstream;
use core_api::{
    AppState, MIGRATOR, access, bootstrap,
    bootstrap::{AuthConfig, PassConfig, PurchaseConfig},
    disruptions, live, network, occupancy, outbox, passes, purchase,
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

    // Refuse invalid disruption settings before touching any dependency (005 research R16).
    let disruptions_config = disruptions::Config::from_lookup(|name| std::env::var(name).ok())
        .inspect_err(|error| tracing::error!("{error}"))?;

    // The lease must outlast the provider call; refuse a combination that breaks that.
    let purchase_config = match PurchaseConfig::from_env() {
        Ok(config) => config,
        Err(error) => {
            tracing::error!("{error}");
            return Err(error.into());
        }
    };

    // The renewal lease must outlast the provider call too (011 research R13).
    let pass_config = PassConfig::from_env().inspect_err(|error| tracing::error!("{error}"))?;

    let db = platform::connect_db(&env_or(
        "DATABASE_URL",
        "postgres://metro:metro@127.0.0.1:5432/core",
    ))?;
    let nats = messaging::connect(&env_or("NATS_URL", "nats://127.0.0.1:4222")).await?;
    let js = jetstream::new(nats.clone());

    let state = AppState::new(db.clone(), config)?
        .with_active_timetable(active)
        .with_purchase_config(purchase_config)
        .with_pass_config(pass_config)
        .with_disruptions_config(disruptions_config);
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
    tokio::spawn(disruptions::worker::run(db.clone(), disruptions_config));
    tokio::spawn(purchase::reconcile::run(state.clone()));
    tokio::spawn(passes::job::run(state.clone()));
    tokio::spawn(live::consume_positions(js.clone(), db.clone(), active));
    tokio::spawn(live::consume_operational(js.clone(), db.clone(), active));
    // 012: door counts on their own durable (OCC-017).
    tokio::spawn(occupancy::consume_counts(js, db.clone(), active));
    tokio::spawn(live::lifecycle::run_sweeper(db.clone()));
    tokio::spawn(state.live.clone().run(db.clone()));
    tokio::spawn(state.live.clone().run_ticks());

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
