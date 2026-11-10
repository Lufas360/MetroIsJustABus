//! Core backend: network, disruptions, accounts, tickets, validations and occupancy.
//! The binary in `main.rs` wires this library to the environment; integration tests build
//! [`AppState`] and [`access::router`] directly.

pub mod access;
pub mod accounts;
pub mod bootstrap;
pub mod devices;
pub mod http;
pub mod network;
pub mod outbox;
pub mod passwords;
pub mod ratelimit;
pub mod routes;
pub mod security_events;
pub mod telemetry;

use std::sync::Arc;

use platform::auth::{AuthError, AuthState, SessionVerifier};

pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

#[derive(Clone)]
pub struct AppState {
    pub db: sqlx::PgPool,
    pub vehicles: telemetry::LiveVehicles,
    pub config: Arc<bootstrap::AuthConfig>,
    pub auth: AuthState,
    pub limiter: Arc<ratelimit::RateLimiter>,
    pub passwords: passwords::Passwords,
    pub events: Arc<dyn security_events::SecurityEventSink>,
    pub bootstrap: Arc<bootstrap::BootstrapStatus>,
    pub active_timetable: network::ActiveTimetable,
    pub network: Arc<network::NetworkStatus>,
}

impl AppState {
    /// Builds the state for `db`; fails only when the session secret is unusable.
    pub fn new(db: sqlx::PgPool, config: bootstrap::AuthConfig) -> Result<Self, AuthError> {
        let verifier = SessionVerifier::new(config.session_secret.as_bytes())?;
        let auth = AuthState::new(verifier, access::CoreResolver::new(db.clone()))
            .with_service_token(&config.service_token);
        Ok(Self {
            db,
            vehicles: telemetry::LiveVehicles::default(),
            config: Arc::new(config),
            auth,
            limiter: Arc::new(ratelimit::RateLimiter::new()),
            passwords: passwords::Passwords::new(),
            events: Arc::new(security_events::LogSink),
            bootstrap: Arc::default(),
            active_timetable: network::ActiveTimetable::default(),
            network: Arc::default(),
        })
    }

    /// Selects the timetable this environment serves (NET-013).
    pub fn with_active_timetable(mut self, active: network::ActiveTimetable) -> Self {
        self.active_timetable = active;
        self
    }
}
