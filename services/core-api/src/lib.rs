//! Core backend: network, disruptions, accounts, tickets, validations and occupancy.
//! The binary in `main.rs` wires this library to the environment; integration tests build
//! [`AppState`] and [`access::router`] directly.

pub mod access;
pub mod accounts;
pub mod audit;
pub mod bootstrap;
pub mod devices;
pub mod disruptions;
pub mod http;
pub mod live;
pub mod network;
pub mod occupancy;
pub mod outbox;
pub mod passes;
pub mod passwords;
pub mod purchase;
pub mod qr;
pub mod ratelimit;
pub mod security_events;
pub mod ticket_admin;
pub mod validation;

use std::sync::Arc;

use platform::auth::{AuthError, AuthState, SessionVerifier};

pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

#[derive(Clone)]
pub struct AppState {
    pub db: sqlx::PgPool,
    pub config: Arc<bootstrap::AuthConfig>,
    pub auth: AuthState,
    pub limiter: Arc<ratelimit::RateLimiter>,
    pub passwords: passwords::Passwords,
    pub events: Arc<dyn security_events::SecurityEventSink>,
    pub throttle: Arc<audit::ThrottleGate>,
    pub bootstrap: Arc<bootstrap::BootstrapStatus>,
    pub active_timetable: network::ActiveTimetable,
    pub network: Arc<network::NetworkStatus>,
    pub payment: Arc<dyn purchase::payment::PaymentClient>,
    pub purchase: Arc<bootstrap::PurchaseConfig>,
    /// Renewal job settings of feature 011.
    pub passes: Arc<bootstrap::PassConfig>,
    /// Live push state of this instance (feature 004, research R7).
    pub live: live::hub::Hub,
    /// Settings of feature 005 (research R16).
    pub disruptions: disruptions::Config,
}

impl AppState {
    /// Builds the state for `db`; fails only when the session secret is unusable.
    pub fn new(db: sqlx::PgPool, config: bootstrap::AuthConfig) -> Result<Self, AuthError> {
        let verifier = SessionVerifier::new(config.session_secret.as_bytes())?;
        let auth = AuthState::new(verifier, access::CoreResolver::new(db.clone()))
            .with_service_token(&config.service_token);
        let purchase = bootstrap::PurchaseConfig::default();
        let payment = purchase::payment::HttpPaymentClient::new(
            &purchase.payment_url,
            purchase.payment_timeout,
        );
        Ok(Self {
            db,
            config: Arc::new(config),
            auth,
            limiter: Arc::new(ratelimit::RateLimiter::new()),
            passwords: passwords::Passwords::new(),
            events: Arc::new(audit::PgAuditSink),
            throttle: Arc::new(audit::ThrottleGate::new()),
            bootstrap: Arc::default(),
            active_timetable: network::ActiveTimetable::default(),
            network: Arc::default(),
            payment: Arc::new(payment),
            purchase: Arc::new(purchase),
            passes: Arc::new(bootstrap::PassConfig::default()),
            live: live::hub::Hub::default(),
            disruptions: disruptions::Config::default(),
        })
    }

    /// Selects the timetable this environment serves (NET-013).
    pub fn with_active_timetable(mut self, active: network::ActiveTimetable) -> Self {
        self.active_timetable = active;
        self
    }

    /// Replaces the purchase settings and rebuilds the payment client from them. Call
    /// [`AppState::with_payment`] afterwards to inject a different client.
    pub fn with_purchase_config(mut self, config: bootstrap::PurchaseConfig) -> Self {
        self.payment = Arc::new(purchase::payment::HttpPaymentClient::new(
            &config.payment_url,
            config.payment_timeout,
        ));
        self.purchase = Arc::new(config);
        self
    }

    /// Replaces the renewal job settings of feature 011.
    pub fn with_pass_config(mut self, config: bootstrap::PassConfig) -> Self {
        self.passes = Arc::new(config);
        self
    }

    /// Replaces the settings of feature 005.
    pub fn with_disruptions_config(mut self, config: disruptions::Config) -> Self {
        self.disruptions = config;
        self
    }

    /// Injects a payment client (tests).
    pub fn with_payment(mut self, client: Arc<dyn purchase::payment::PaymentClient>) -> Self {
        self.payment = client;
        self
    }
}
