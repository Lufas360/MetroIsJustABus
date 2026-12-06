use async_nats::jetstream;
use platform::{BoxError, Readiness, env_or};

const DEV_SESSION_SECRET: &str = "dev-only-session-secret-do-not-use-in-production";

fn validate_session_secret(
    app_env: Option<&str>,
    session_secret: &str,
) -> Result<(), &'static str> {
    if app_env.is_some_and(|value| value.eq_ignore_ascii_case("production"))
        && session_secret == DEV_SESSION_SECRET
    {
        return Err("AUTH_SESSION_SECRET is the development default when APP_ENV=production");
    }
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), BoxError> {
    platform::init_tracing();
    let session_secret = env_or("AUTH_SESSION_SECRET", DEV_SESSION_SECRET);
    validate_session_secret(std::env::var("APP_ENV").ok().as_deref(), &session_secret)
        .map_err(|message| std::io::Error::new(std::io::ErrorKind::InvalidInput, message))?;

    let db = platform::connect_db(&env_or(
        "DATABASE_URL",
        "postgres://metro:metro@127.0.0.1:5432/notifications",
    ))?;
    let nats = platform::messaging::connect(&env_or("NATS_URL", "nats://127.0.0.1:4222")).await?;

    let state = notifications::AppState::new(db.clone(), session_secret)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn production_rejects_the_development_session_secret() {
        assert!(validate_session_secret(Some("production"), DEV_SESSION_SECRET).is_err());
        assert!(validate_session_secret(Some("Production"), DEV_SESSION_SECRET).is_err());
        assert!(validate_session_secret(Some("production"), "an-explicit-secret").is_ok());
        assert!(validate_session_secret(Some("development"), DEV_SESSION_SECRET).is_ok());
    }
}
