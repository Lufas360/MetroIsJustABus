use async_nats::jetstream;
use platform::{BoxError, Readiness, env_or};

#[tokio::main]
async fn main() -> Result<(), BoxError> {
    platform::init_tracing();
    let db = platform::connect_db(&env_or(
        "DATABASE_URL",
        "postgres://metro:metro@127.0.0.1:5432/notifications",
    ))?;
    let nats = platform::messaging::connect(&env_or("NATS_URL", "nats://127.0.0.1:4222")).await?;

    let state = notifications::AppState::new(
        db.clone(),
        env_or(
            "AUTH_SESSION_SECRET",
            "dev-only-session-secret-do-not-use-in-production",
        ),
    )?;
    tokio::spawn(notifications::migrate_until_ready(
        db.clone(),
        state.migrations_ready.clone(),
    ));
    tokio::spawn(notifications::events::consume_core_events(
        state.clone(),
        jetstream::new(nats.clone()),
    ));

    let migration_check = state.migrations_ready.clone();
    let app = notifications::api::router(state);

    platform::serve(
        "notifications",
        8081,
        app,
        Readiness::new().db(db).nats(nats).extra(
            "migrations",
            std::sync::Arc::new(move || {
                if migration_check.load(std::sync::atomic::Ordering::Acquire) {
                    Ok(())
                } else {
                    Err("database migrations have not completed".into())
                }
            }),
        ),
    )
    .await
}
