//! Auth configuration, the production guard, development seeds and the first administrator
//! (AUTH-016).

use std::{sync::Mutex, time::Duration};

use contracts::auth::{DeviceType, Role, SecurityEvent};
use platform::auth::session::MIN_SECRET_BYTES;
use sqlx::PgPool;

use crate::{
    accounts::{ADMIN_LOCK_KEY, normalize_email, role_name},
    audit::PgAuditSink,
    devices::key_hash,
    passwords::{Passwords, check_rules},
    security_events::emit_event,
};

/// Committed development defaults (Compose, local runs). Never acceptable in production.
pub const DEV_SESSION_SECRET: &str = "dev-only-session-secret-do-not-use-in-production";
pub const DEV_SERVICE_TOKEN: &str = "dev-only-service-token";
/// Development default of `PURCHASE_FINGERPRINT_SECRET`. Never acceptable in production.
pub const DEV_FINGERPRINT_SECRET: &str = "dev-only-purchase-fingerprint-secret-32b";
/// Shortest accepted `PURCHASE_FINGERPRINT_SECRET`.
pub const MIN_FINGERPRINT_SECRET_BYTES: usize = 32;
/// Development default of `AUDIT_FINGERPRINT_SECRET` (AUD-013). Never acceptable in production.
pub const DEV_AUDIT_FINGERPRINT_SECRET: &str = "dev-only-audit-fingerprint-secret-32b-min";
/// Development default of `QR_SIGNING_SECRET` (QRV-016). Never acceptable in production.
pub const DEV_QR_SIGNING_SECRET: &str = "dev-only-qr-signing-secret-32-bytes-min";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppEnv {
    Production,
    Other,
}

#[derive(Clone, PartialEq, Eq)]
pub struct InitialAdmin {
    pub email: String,
    pub password: String,
}

/// Auth settings read from the environment. Not `Debug`: it holds secrets.
#[derive(Clone)]
pub struct AuthConfig {
    pub session_secret: String,
    pub service_token: String,
    /// Key of the fingerprint recorded for a failed sign-in's attempted email (AUD-013).
    pub audit_secret: String,
    /// Key that signs the QR token of a ticket (QRV-002, QRV-016).
    pub qr_secret: String,
    pub app_env: AppEnv,
    pub seed_dev_identities: bool,
    pub initial_admin: Option<InitialAdmin>,
}

/// Why the service must not start.
#[derive(Debug, PartialEq, Eq)]
pub struct ConfigError(pub Vec<&'static str>);

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "unsafe auth configuration: {}", self.0.join("; "))
    }
}

impl std::error::Error for ConfigError {}

impl AuthConfig {
    pub fn from_env() -> Self {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    /// Reads settings through `get`, so tests do not touch the process environment.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Self {
        let text = |key: &str| get(key).filter(|value| !value.is_empty());
        let initial_admin = match (text("INITIAL_ADMIN_EMAIL"), text("INITIAL_ADMIN_PASSWORD")) {
            (Some(email), Some(password)) => Some(InitialAdmin { email, password }),
            _ => None,
        };
        Self {
            session_secret: text("AUTH_SESSION_SECRET")
                .unwrap_or_else(|| DEV_SESSION_SECRET.into()),
            service_token: text("AUTH_SERVICE_TOKEN").unwrap_or_else(|| DEV_SERVICE_TOKEN.into()),
            audit_secret: text("AUDIT_FINGERPRINT_SECRET")
                .unwrap_or_else(|| DEV_AUDIT_FINGERPRINT_SECRET.into()),
            qr_secret: text("QR_SIGNING_SECRET").unwrap_or_else(|| DEV_QR_SIGNING_SECRET.into()),
            app_env: if text("APP_ENV").is_some_and(|v| v.eq_ignore_ascii_case("production")) {
                AppEnv::Production
            } else {
                AppEnv::Other
            },
            seed_dev_identities: text("SEED_DEV_IDENTITIES")
                .is_some_and(|v| v.eq_ignore_ascii_case("true")),
            initial_admin,
        }
    }

    pub fn uses_dev_session_secret(&self) -> bool {
        self.session_secret == DEV_SESSION_SECRET
    }

    pub fn uses_dev_service_token(&self) -> bool {
        self.service_token == DEV_SERVICE_TOKEN
    }

    pub fn uses_dev_audit_secret(&self) -> bool {
        self.audit_secret == DEV_AUDIT_FINGERPRINT_SECRET
    }

    pub fn uses_dev_qr_secret(&self) -> bool {
        self.qr_secret == DEV_QR_SIGNING_SECRET
    }

    /// Refuses unsafe settings; the service exits instead of starting. Returns the warnings
    /// to log loudly when a development default is in use outside production.
    pub fn validate(&self) -> Result<Vec<&'static str>, ConfigError> {
        let mut problems = Vec::new();
        if self.session_secret.len() < MIN_SECRET_BYTES {
            problems.push("AUTH_SESSION_SECRET must be at least 32 bytes");
        }
        if self.audit_secret.len() < MIN_FINGERPRINT_SECRET_BYTES {
            problems.push("AUDIT_FINGERPRINT_SECRET must be at least 32 bytes");
        }
        if self.qr_secret.len() < MIN_FINGERPRINT_SECRET_BYTES {
            problems.push("QR_SIGNING_SECRET must be at least 32 bytes");
        }
        let mut warnings = Vec::new();
        if self.app_env == AppEnv::Production {
            if self.seed_dev_identities {
                problems.push("SEED_DEV_IDENTITIES=true is not allowed when APP_ENV=production");
            }
            if self.uses_dev_session_secret() {
                problems.push("AUTH_SESSION_SECRET is the development default");
            }
            if self.uses_dev_service_token() {
                problems.push("AUTH_SERVICE_TOKEN is the development default");
            }
            if self.uses_dev_audit_secret() {
                problems.push("AUDIT_FINGERPRINT_SECRET is the development default");
            }
            if self.uses_dev_qr_secret() {
                problems.push("QR_SIGNING_SECRET is the development default");
            }
        } else {
            if self.uses_dev_qr_secret() {
                warnings.push(
                    "QR_SIGNING_SECRET is the development default; QR tokens of tickets can be forged",
                );
            }
            if self.uses_dev_audit_secret() {
                warnings.push(
                    "AUDIT_FINGERPRINT_SECRET is the development default; audit fingerprints of attempted emails can be guessed",
                );
            }
            if self.uses_dev_session_secret() {
                warnings
                    .push("AUTH_SESSION_SECRET is the development default; sessions are forgeable");
            }
            if self.uses_dev_service_token() {
                warnings.push("AUTH_SERVICE_TOKEN is the development default");
            }
            if self.seed_dev_identities {
                warnings.push(
                    "SEED_DEV_IDENTITIES=true: known development accounts and keys are created",
                );
            }
        }
        if problems.is_empty() {
            Ok(warnings)
        } else {
            Err(ConfigError(problems))
        }
    }
}

/// Development accounts created when `SEED_DEV_IDENTITIES=true`: email, password, role.
/// Exactly the "Development identities" table of the identity contract.
pub const DEV_ACCOUNTS: [(&str, &str, Role); 3] = [
    (
        "passenger@metro.test",
        "dev-passenger-pass",
        Role::Passenger,
    ),
    ("operator@metro.test", "dev-operator-pass", Role::Operator),
    ("admin@metro.test", "dev-admin-pass", Role::Admin),
];

/// Development devices: id, type, key. The bus keys equal the `DEVICE_KEYS` default of the
/// telemetry gateway in `compose.yaml`.
pub const DEV_DEVICES: [(&str, DeviceType, &str); 4] = [
    ("bus-01", DeviceType::Bus, "dev-key-01"),
    ("bus-02", DeviceType::Bus, "dev-key-02"),
    ("bus-03", DeviceType::Bus, "dev-key-03"),
    (
        "validator-01",
        DeviceType::Validator,
        "dev-validator-key-01",
    ),
];

/// The bus each development validator is linked to (QRV-008): validator id, bus id.
pub const DEV_VALIDATOR_BUS: [(&str, &str); 1] = [("validator-01", "bus-01")];

const NO_ADMIN: &str = "no active administrator exists: set INITIAL_ADMIN_EMAIL and \
INITIAL_ADMIN_PASSWORD (or SEED_DEV_IDENTITIES=true in development)";

/// What the readiness check reports about bootstrap. `None` until the first run finishes.
#[derive(Default)]
pub struct BootstrapStatus {
    outcome: Mutex<Option<Result<(), String>>>,
}

impl BootstrapStatus {
    fn set(&self, outcome: Result<(), String>) {
        *self.outcome.lock().unwrap_or_else(|e| e.into_inner()) = Some(outcome);
    }

    /// `Err(reason)` while bootstrap has not finished or left the system without an
    /// administrator.
    pub fn check(&self) -> Result<(), String> {
        self.outcome
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_else(|| Err("bootstrap has not finished".to_owned()))
    }
}

struct Prepared {
    accounts: Vec<(&'static str, String, Role)>,
    keys: Vec<(&'static str, DeviceType, &'static str)>,
    /// Email as entered and its password hash.
    initial_admin: Option<(String, String)>,
}

/// Seeds development identities and the first administrator after migrations (AUTH-016):
///
/// 1. `SEED_DEV_IDENTITIES=true`: insert the dev identities, leaving existing rows alone.
/// 2. Otherwise, with no active administrator and the initial-admin secrets set: create it.
/// 3. Otherwise log an error and report not ready.
///
/// Everything happens under the administrator advisory lock, so two instances starting
/// together create one administrator. Seeding is runtime code, never a migration.
/// Returns `Err` only for database errors, which the caller retries.
pub async fn run(
    db: &PgPool,
    config: &AuthConfig,
    passwords: &Passwords,
    status: &BootstrapStatus,
) -> Result<(), sqlx::Error> {
    let prepared = prepare(config, passwords, status).await;
    let Some(prepared) = prepared else {
        return Ok(());
    };
    let mut tx = db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(ADMIN_LOCK_KEY)
        .execute(&mut *tx)
        .await?;

    // Seeded development identities are fixtures and are not audited (013 plan, decision 1).
    for (email, hash, role) in &prepared.accounts {
        insert_account(&mut tx, email, hash, *role).await?;
    }
    for (id, device_type, key) in &prepared.keys {
        sqlx::query(
            "INSERT INTO devices (id, device_type, name) VALUES ($1, $2, $3)
             ON CONFLICT DO NOTHING",
        )
        .bind(id)
        .bind(match device_type {
            DeviceType::Bus => "bus",
            DeviceType::Validator => "validator",
        })
        .bind(format!("Development {id}"))
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO device_keys (id, device_id, key_hash, key_hint) VALUES ($1, $2, $3, $4)
             ON CONFLICT DO NOTHING",
        )
        .bind(uuid::Uuid::new_v4())
        .bind(id)
        .bind(key_hash(key))
        .bind(key.chars().take(8).collect::<String>())
        .execute(&mut *tx)
        .await?;
    }
    // Link the development validator to its bus. A link that is already set stays, so an
    // administrator's choice is not undone; a missing one (a database seeded before feature
    // 007) is repaired.
    if !prepared.keys.is_empty() {
        for (validator, bus) in DEV_VALIDATOR_BUS {
            sqlx::query(
                "UPDATE devices SET bus_device_id = $2
                 WHERE id = $1 AND device_type = 'validator' AND bus_device_id IS NULL
                   AND EXISTS (SELECT 1 FROM devices WHERE id = $2 AND device_type = 'bus')",
            )
            .bind(validator)
            .bind(bus)
            .execute(&mut *tx)
            .await?;
        }
    }

    let has_admin = active_admins(&mut tx).await? > 0;
    if !has_admin && let Some((email, hash)) = &prepared.initial_admin {
        // The first administrator is audited, with the system as the actor (AUD-002), in the
        // same transaction as the insert. Nothing is recorded when another instance's insert
        // won (`ON CONFLICT DO NOTHING`).
        if let Some(id) = insert_account(&mut tx, email, hash, Role::Admin).await? {
            let event = SecurityEvent::account_created(None, id, Role::Admin);
            emit_event(&PgAuditSink, &mut tx, event).await?;
        }
    }
    let has_admin = active_admins(&mut tx).await? > 0;
    tx.commit().await?;

    if has_admin {
        status.set(Ok(()));
    } else {
        tracing::error!("{NO_ADMIN}");
        status.set(Err(NO_ADMIN.to_owned()));
    }
    Ok(())
}

/// Hashes the passwords outside the transaction. `None` when the configuration itself is
/// unusable (the status then carries the reason).
async fn prepare(
    config: &AuthConfig,
    passwords: &Passwords,
    status: &BootstrapStatus,
) -> Option<Prepared> {
    let mut accounts = Vec::new();
    let mut keys = Vec::new();
    if config.seed_dev_identities {
        for (email, password, role) in DEV_ACCOUNTS {
            let hash = passwords.hash(password.to_owned()).await.ok()?;
            accounts.push((email, hash, role));
        }
        keys.extend(DEV_DEVICES);
    }
    let mut initial_admin = None;
    if let Some(admin) = &config.initial_admin {
        let Some((email, _)) = normalize_email(&admin.email) else {
            tracing::error!("INITIAL_ADMIN_EMAIL is not a valid email address");
            status.set(Err(
                "INITIAL_ADMIN_EMAIL is not a valid email address".to_owned()
            ));
            return None;
        };
        if let Err(rule) = check_rules(&admin.password, &email) {
            tracing::error!(
                rule = rule.message(),
                "INITIAL_ADMIN_PASSWORD is not acceptable"
            );
            status.set(Err(format!("INITIAL_ADMIN_PASSWORD: {}", rule.message())));
            return None;
        }
        let hash = passwords.hash(admin.password.clone()).await.ok()?;
        initial_admin = Some((email, hash));
    }
    Some(Prepared {
        accounts,
        keys,
        initial_admin,
    })
}

/// Inserts an account unless its email is taken. `Some(id)` when a row was created.
async fn insert_account(
    tx: &mut sqlx::PgConnection,
    email: &str,
    hash: &str,
    role: Role,
) -> Result<Option<uuid::Uuid>, sqlx::Error> {
    let id = uuid::Uuid::new_v4();
    let inserted = sqlx::query(
        "INSERT INTO accounts (id, email, email_key, password_hash, role)
         VALUES ($1, $2, $3, $4, $5) ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(email)
    .bind(email.trim().to_lowercase())
    .bind(hash)
    .bind(role_name(role))
    .execute(tx)
    .await?
    .rows_affected();
    Ok((inserted == 1).then_some(id))
}

async fn active_admins(tx: &mut sqlx::PgConnection) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT count(*) FROM accounts WHERE role = 'admin' AND disabled_at IS NULL")
        .fetch_one(tx)
        .await
}

/// Runs [`run`] until it gets through, for use as a background task after migrations.
pub async fn run_with_retry(
    db: PgPool,
    config: std::sync::Arc<AuthConfig>,
    passwords: Passwords,
    status: std::sync::Arc<BootstrapStatus>,
) {
    loop {
        match run(&db, &config, &passwords, &status).await {
            Ok(()) => return,
            Err(error) => {
                tracing::warn!(%error, "bootstrap failed; retrying");
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD_SECRET: &str = "a-production-secret-that-is-long-enough-123";
    const GOOD_AUDIT_SECRET: &str = "a-production-audit-secret-that-is-long-enough";
    const GOOD_QR_SECRET: &str = "a-production-qr-signing-secret-that-is-long-enough";

    /// The audit secret is a real one here, so the cases below count only the settings they
    /// are about; `audit_secret_*` tests cover that secret on its own.
    fn config(
        env: Option<&str>,
        seed: Option<&str>,
        secret: Option<&str>,
        token: Option<&str>,
    ) -> AuthConfig {
        AuthConfig::from_lookup(|key| match key {
            "APP_ENV" => env.map(str::to_owned),
            "SEED_DEV_IDENTITIES" => seed.map(str::to_owned),
            "AUTH_SESSION_SECRET" => secret.map(str::to_owned),
            "AUTH_SERVICE_TOKEN" => token.map(str::to_owned),
            "AUDIT_FINGERPRINT_SECRET" => Some(GOOD_AUDIT_SECRET.to_owned()),
            "QR_SIGNING_SECRET" => Some(GOOD_QR_SECRET.to_owned()),
            _ => None,
        })
    }

    fn with_audit_secret(env: Option<&str>, audit: Option<&str>) -> AuthConfig {
        AuthConfig::from_lookup(|key| match key {
            "APP_ENV" => env.map(str::to_owned),
            "AUTH_SESSION_SECRET" => Some(GOOD_SECRET.to_owned()),
            "AUTH_SERVICE_TOKEN" => Some("real-token".to_owned()),
            "AUDIT_FINGERPRINT_SECRET" => audit.map(str::to_owned),
            "QR_SIGNING_SECRET" => Some(GOOD_QR_SECRET.to_owned()),
            _ => None,
        })
    }

    /// Everything else is real, so only the QR signing secret is under test.
    fn with_qr_secret(env: Option<&str>, qr: Option<&str>) -> AuthConfig {
        AuthConfig::from_lookup(|key| match key {
            "APP_ENV" => env.map(str::to_owned),
            "AUTH_SESSION_SECRET" => Some(GOOD_SECRET.to_owned()),
            "AUTH_SERVICE_TOKEN" => Some("real-token".to_owned()),
            "AUDIT_FINGERPRINT_SECRET" => Some(GOOD_AUDIT_SECRET.to_owned()),
            "QR_SIGNING_SECRET" => qr.map(str::to_owned),
            _ => None,
        })
    }

    #[test]
    fn qr_secret_defaults_outside_production_with_a_warning() {
        assert!(DEV_QR_SIGNING_SECRET.len() >= MIN_FINGERPRINT_SECRET_BYTES);
        for env in [None, Some("development"), Some("test")] {
            let config = with_qr_secret(env, None);
            assert!(config.uses_dev_qr_secret(), "{env:?}");
            let warnings = config.validate().unwrap();
            assert_eq!(warnings.len(), 1, "{env:?}");
            assert!(warnings[0].contains("QR_SIGNING_SECRET"));
        }
    }

    #[test]
    fn qr_secret_default_is_refused_in_production() {
        for qr in [None, Some(DEV_QR_SIGNING_SECRET)] {
            let error = with_qr_secret(Some("production"), qr)
                .validate()
                .unwrap_err();
            assert_eq!(
                error.0,
                vec!["QR_SIGNING_SECRET is the development default"]
            );
        }
        assert_eq!(
            with_qr_secret(Some("production"), Some(GOOD_QR_SECRET)).validate(),
            Ok(vec![])
        );
    }

    #[test]
    fn qr_secret_that_is_too_short_names_the_variable_in_every_environment() {
        for env in [None, Some("production")] {
            let error = with_qr_secret(env, Some("too-short"))
                .validate()
                .unwrap_err();
            assert!(
                error
                    .0
                    .iter()
                    .any(|p| p.contains("QR_SIGNING_SECRET") && p.contains("32 bytes")),
                "{env:?}: {error}"
            );
        }
    }

    #[test]
    fn the_qr_secret_is_not_the_audit_or_purchase_secret() {
        // One leaked secret must not forge tickets (research R3).
        assert_ne!(DEV_QR_SIGNING_SECRET, DEV_AUDIT_FINGERPRINT_SECRET);
        assert_ne!(DEV_QR_SIGNING_SECRET, DEV_FINGERPRINT_SECRET);
    }

    #[test]
    fn audit_secret_defaults_outside_production_with_a_warning() {
        assert!(DEV_AUDIT_FINGERPRINT_SECRET.len() >= MIN_FINGERPRINT_SECRET_BYTES);
        for env in [None, Some("development"), Some("test")] {
            let config = with_audit_secret(env, None);
            assert!(config.uses_dev_audit_secret(), "{env:?}");
            let warnings = config.validate().unwrap();
            assert_eq!(warnings.len(), 1, "{env:?}");
            assert!(warnings[0].contains("AUDIT_FINGERPRINT_SECRET"));
        }
    }

    #[test]
    fn audit_secret_default_is_refused_in_production() {
        for audit in [None, Some(DEV_AUDIT_FINGERPRINT_SECRET)] {
            let error = with_audit_secret(Some("production"), audit)
                .validate()
                .unwrap_err();
            assert_eq!(
                error.0,
                vec!["AUDIT_FINGERPRINT_SECRET is the development default"]
            );
        }
        assert_eq!(
            with_audit_secret(Some("production"), Some(GOOD_AUDIT_SECRET)).validate(),
            Ok(vec![])
        );
    }

    #[test]
    fn audit_secret_that_is_too_short_names_the_variable_in_every_environment() {
        for env in [None, Some("production")] {
            let error = with_audit_secret(env, Some("too-short"))
                .validate()
                .unwrap_err();
            assert!(
                error
                    .0
                    .iter()
                    .any(|p| p.contains("AUDIT_FINGERPRINT_SECRET") && p.contains("32 bytes")),
                "{env:?}: {error}"
            );
        }
    }

    #[test]
    fn production_with_real_secrets_and_no_seed_starts() {
        let config = config(
            Some("production"),
            None,
            Some(GOOD_SECRET),
            Some("real-token"),
        );
        assert_eq!(config.validate(), Ok(vec![]));
    }

    #[test]
    fn production_refuses_every_unsafe_setting() {
        let cases = [
            (
                config(
                    Some("production"),
                    Some("true"),
                    Some(GOOD_SECRET),
                    Some("t"),
                ),
                1,
            ),
            (config(Some("production"), None, None, Some("t")), 1),
            (
                config(
                    Some("production"),
                    None,
                    Some(DEV_SESSION_SECRET),
                    Some("t"),
                ),
                1,
            ),
            (config(Some("production"), None, Some(GOOD_SECRET), None), 1),
            (
                config(
                    Some("production"),
                    None,
                    Some(GOOD_SECRET),
                    Some(DEV_SERVICE_TOKEN),
                ),
                1,
            ),
            (config(Some("PRODUCTION"), Some("TRUE"), None, None), 3),
        ];
        for (config, problems) in cases {
            let error = config.validate().expect_err("must refuse");
            assert_eq!(error.0.len(), problems, "{error}");
        }
    }

    #[test]
    fn development_starts_with_defaults_and_warns_loudly() {
        for env in [None, Some("development"), Some("test"), Some("")] {
            let warnings = config(env, Some("true"), None, None).validate().unwrap();
            assert_eq!(warnings.len(), 3, "{env:?}");
        }
        assert!(
            config(None, None, Some(GOOD_SECRET), Some("t"))
                .validate()
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn a_short_secret_is_refused_in_every_environment() {
        for env in [None, Some("production")] {
            let error = config(env, None, Some("too-short"), Some("t"))
                .validate()
                .unwrap_err();
            assert!(error.0.iter().any(|p| p.contains("at least 32 bytes")));
        }
    }

    #[test]
    fn seeding_is_only_enabled_by_the_word_true() {
        for (value, expected) in [
            (Some("true"), true),
            (Some("TRUE"), true),
            (Some("1"), false),
            (Some("yes"), false),
            (None, false),
        ] {
            assert_eq!(
                config(None, value, None, None).seed_dev_identities,
                expected,
                "{value:?}"
            );
        }
    }

    #[test]
    fn the_initial_admin_needs_both_values() {
        let only_email =
            AuthConfig::from_lookup(|k| (k == "INITIAL_ADMIN_EMAIL").then(|| "a@b.c".into()));
        assert!(only_email.initial_admin.is_none());
        let both = AuthConfig::from_lookup(|k| match k {
            "INITIAL_ADMIN_EMAIL" => Some("a@b.c".into()),
            "INITIAL_ADMIN_PASSWORD" => Some("long enough password".into()),
            _ => None,
        });
        assert_eq!(both.initial_admin.unwrap().email, "a@b.c");
    }

    #[test]
    fn the_development_secret_is_long_enough_for_the_verifier() {
        assert!(DEV_SESSION_SECRET.len() >= MIN_SECRET_BYTES);
    }
}

/// Purchase settings read from the environment (feature 006,
/// `specs/006-ticket-purchase/contracts/purchase-flow.md` "Configuration").
#[derive(Clone, PartialEq, Eq)]
pub struct PurchaseConfig {
    /// Base URL of the payment provider.
    pub payment_url: String,
    /// Bound for one provider call.
    pub payment_timeout: Duration,
    /// Single-flight lease on an order; must exceed `payment_timeout`.
    pub order_lease: Duration,
    /// Age after which "no charge recorded" fails a pending order (clarified: 2 minutes).
    pub pending_stuck: Duration,
    /// Period of the reconciler.
    pub reconcile_interval: Duration,
    /// Key of the HMAC that fingerprints an order request (research R2). Never logged.
    pub fingerprint_secret: String,
}

impl std::fmt::Debug for PurchaseConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PurchaseConfig")
            .field("payment_url", &self.payment_url)
            .field("payment_timeout", &self.payment_timeout)
            .field("order_lease", &self.order_lease)
            .field("pending_stuck", &self.pending_stuck)
            .field("reconcile_interval", &self.reconcile_interval)
            .field("fingerprint_secret", &"<redacted>")
            .finish()
    }
}

impl Default for PurchaseConfig {
    fn default() -> Self {
        Self {
            payment_url: "http://127.0.0.1:8085".into(),
            payment_timeout: Duration::from_millis(4000),
            order_lease: Duration::from_secs(15),
            pending_stuck: Duration::from_secs(120),
            reconcile_interval: Duration::from_secs(15),
            fingerprint_secret: DEV_FINGERPRINT_SECRET.into(),
        }
    }
}

/// Why the purchase settings are refused; the service exits instead of starting.
#[derive(Debug, PartialEq, Eq)]
pub struct PurchaseConfigError(pub Vec<String>);

impl std::fmt::Display for PurchaseConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid purchase configuration: {}", self.0.join("; "))
    }
}

impl std::error::Error for PurchaseConfigError {}

impl PurchaseConfig {
    pub fn from_env() -> Result<Self, PurchaseConfigError> {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    /// Reads and validates the settings through `get`, so tests do not touch the process
    /// environment. A value that is not a positive whole number is refused, not defaulted.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, PurchaseConfigError> {
        let defaults = Self::default();
        let mut problems = Vec::new();
        let mut number = |key: &str, default: u64| -> u64 {
            match get(key).filter(|value| !value.is_empty()) {
                None => default,
                Some(text) => match text.trim().parse::<u64>() {
                    Ok(value) if value > 0 => value,
                    _ => {
                        problems.push(format!("{key} must be a positive whole number"));
                        default
                    }
                },
            }
        };
        let timeout_ms = number(
            "PAYMENT_TIMEOUT_MS",
            defaults.payment_timeout.as_millis() as u64,
        );
        let lease_secs = number("ORDER_LEASE_SECS", defaults.order_lease.as_secs());
        let stuck_secs = number("PENDING_STUCK_SECS", defaults.pending_stuck.as_secs());
        let interval_secs = number(
            "RECONCILE_INTERVAL_SECS",
            defaults.reconcile_interval.as_secs(),
        );
        if lease_secs.saturating_mul(1000) <= timeout_ms {
            problems.push("ORDER_LEASE_SECS must be longer than PAYMENT_TIMEOUT_MS".to_owned());
        }
        let fingerprint_secret = get("PURCHASE_FINGERPRINT_SECRET")
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| defaults.fingerprint_secret.clone());
        if fingerprint_secret.len() < MIN_FINGERPRINT_SECRET_BYTES {
            problems.push(format!(
                "PURCHASE_FINGERPRINT_SECRET must be at least {MIN_FINGERPRINT_SECRET_BYTES} bytes"
            ));
        }
        let production = get("APP_ENV").is_some_and(|v| v.eq_ignore_ascii_case("production"));
        if production && fingerprint_secret == DEV_FINGERPRINT_SECRET {
            problems.push(
                "PURCHASE_FINGERPRINT_SECRET is the development default and APP_ENV=production"
                    .to_owned(),
            );
        }
        if problems.is_empty() {
            Ok(Self {
                payment_url: get("PAYMENT_MOCK_URL")
                    .filter(|value| !value.is_empty())
                    .unwrap_or(defaults.payment_url),
                payment_timeout: Duration::from_millis(timeout_ms),
                order_lease: Duration::from_secs(lease_secs),
                pending_stuck: Duration::from_secs(stuck_secs),
                reconcile_interval: Duration::from_secs(interval_secs),
                fingerprint_secret,
            })
        } else {
            Err(PurchaseConfigError(problems))
        }
    }
}

/// Pass renewal settings read from the environment (feature 011, research R13).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassConfig {
    /// Period of the renewal job.
    pub renewal_interval: Duration,
    /// Single-flight lease on one pass; must exceed the payment timeout.
    pub renewal_lease: Duration,
}

impl Default for PassConfig {
    fn default() -> Self {
        Self {
            renewal_interval: Duration::from_secs(30),
            renewal_lease: Duration::from_secs(15),
        }
    }
}

/// Why the pass settings are refused; the service exits instead of starting.
#[derive(Debug, PartialEq, Eq)]
pub struct PassConfigError(pub Vec<String>);

impl std::fmt::Display for PassConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid pass configuration: {}", self.0.join("; "))
    }
}

impl std::error::Error for PassConfigError {}

impl PassConfig {
    pub fn from_env() -> Result<Self, PassConfigError> {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    /// Reads and validates the settings through `get`. A value that is not a positive whole
    /// number is refused, not defaulted, and the lease must outlast one provider call
    /// (`PAYMENT_TIMEOUT_MS`, read as the purchase settings read it).
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, PassConfigError> {
        let defaults = Self::default();
        let mut problems = Vec::new();
        let mut number = |key: &str, default: u64| -> u64 {
            match get(key).filter(|value| !value.is_empty()) {
                None => default,
                Some(text) => match text.trim().parse::<u64>() {
                    Ok(value) if value > 0 => value,
                    _ => {
                        problems.push(format!("{key} must be a positive whole number"));
                        default
                    }
                },
            }
        };
        let interval_secs = number("RENEWAL_INTERVAL_SECS", defaults.renewal_interval.as_secs());
        let lease_secs = number("RENEWAL_LEASE_SECS", defaults.renewal_lease.as_secs());
        let timeout_ms = number(
            "PAYMENT_TIMEOUT_MS",
            PurchaseConfig::default().payment_timeout.as_millis() as u64,
        );
        if lease_secs.saturating_mul(1000) <= timeout_ms {
            problems.push("RENEWAL_LEASE_SECS must be longer than PAYMENT_TIMEOUT_MS".to_owned());
        }
        if problems.is_empty() {
            Ok(Self {
                renewal_interval: Duration::from_secs(interval_secs),
                renewal_lease: Duration::from_secs(lease_secs),
            })
        } else {
            Err(PassConfigError(problems))
        }
    }
}

#[cfg(test)]
mod pass_config_tests {
    use super::*;

    fn read(pairs: &'static [(&'static str, &'static str)]) -> Result<PassConfig, PassConfigError> {
        PassConfig::from_lookup(|key| {
            pairs
                .iter()
                .find(|(name, _)| *name == key)
                .map(|(_, value)| (*value).to_owned())
        })
    }

    #[test]
    fn defaults_apply_when_nothing_is_set() {
        let config = read(&[]).unwrap();
        assert_eq!(config, PassConfig::default());
        assert_eq!(config.renewal_interval, Duration::from_secs(30));
        assert_eq!(config.renewal_lease, Duration::from_secs(15));
    }

    #[test]
    fn overrides_are_read() {
        let config = read(&[("RENEWAL_INTERVAL_SECS", "5"), ("RENEWAL_LEASE_SECS", "9")]).unwrap();
        assert_eq!(config.renewal_interval, Duration::from_secs(5));
        assert_eq!(config.renewal_lease, Duration::from_secs(9));
    }

    #[test]
    fn invalid_values_are_refused_not_defaulted() {
        for bad in ["0", "-1", "abc", "1.5"] {
            let error = PassConfig::from_lookup(|key| {
                (key == "RENEWAL_INTERVAL_SECS").then(|| bad.to_owned())
            })
            .unwrap_err();
            assert!(
                error.0[0].contains("RENEWAL_INTERVAL_SECS"),
                "{bad}: {error}"
            );
            let error = PassConfig::from_lookup(|key| {
                (key == "RENEWAL_LEASE_SECS").then(|| bad.to_owned())
            })
            .unwrap_err();
            assert!(error.0[0].contains("RENEWAL_LEASE_SECS"), "{bad}: {error}");
        }
    }

    #[test]
    fn the_lease_must_outlast_the_payment_timeout() {
        let error = read(&[("RENEWAL_LEASE_SECS", "4")]).unwrap_err();
        assert!(
            error.0[0].contains("longer than PAYMENT_TIMEOUT_MS"),
            "{error}"
        );
        let error =
            read(&[("RENEWAL_LEASE_SECS", "5"), ("PAYMENT_TIMEOUT_MS", "5000")]).unwrap_err();
        assert!(error.to_string().contains("longer"), "{error}");
        assert!(read(&[("RENEWAL_LEASE_SECS", "6"), ("PAYMENT_TIMEOUT_MS", "5000")]).is_ok());
    }
}

#[cfg(test)]
mod purchase_config_tests {
    use super::*;

    fn read(
        pairs: &'static [(&'static str, &'static str)],
    ) -> Result<PurchaseConfig, PurchaseConfigError> {
        PurchaseConfig::from_lookup(|key| {
            pairs
                .iter()
                .find(|(name, _)| *name == key)
                .map(|(_, value)| (*value).to_owned())
        })
    }

    #[test]
    fn defaults_apply_when_nothing_is_set() {
        assert_eq!(read(&[]).unwrap(), PurchaseConfig::default());
        let defaults = PurchaseConfig::default();
        assert_eq!(defaults.payment_timeout, Duration::from_millis(4000));
        assert_eq!(defaults.order_lease, Duration::from_secs(15));
        assert_eq!(defaults.pending_stuck, Duration::from_secs(120));
        assert_eq!(defaults.reconcile_interval, Duration::from_secs(15));
    }

    #[test]
    fn overrides_are_read() {
        let config = read(&[
            ("PAYMENT_MOCK_URL", "http://payment-mock:8080"),
            ("PAYMENT_TIMEOUT_MS", "1000"),
            ("ORDER_LEASE_SECS", "5"),
            ("PENDING_STUCK_SECS", "30"),
            ("RECONCILE_INTERVAL_SECS", "2"),
        ])
        .unwrap();
        assert_eq!(config.payment_url, "http://payment-mock:8080");
        assert_eq!(config.payment_timeout, Duration::from_millis(1000));
        assert_eq!(config.order_lease, Duration::from_secs(5));
        assert_eq!(config.pending_stuck, Duration::from_secs(30));
        assert_eq!(config.reconcile_interval, Duration::from_secs(2));
    }

    #[test]
    fn a_lease_not_longer_than_the_timeout_is_refused() {
        for pairs in [
            &[("PAYMENT_TIMEOUT_MS", "15000")][..],
            &[("PAYMENT_TIMEOUT_MS", "5000"), ("ORDER_LEASE_SECS", "5")][..],
        ] {
            let error = read(pairs.to_vec().leak()).unwrap_err();
            assert!(error.to_string().contains("ORDER_LEASE_SECS"), "{error}");
        }
    }

    const SECRET: &str = "a-purchase-fingerprint-secret-of-32-bytes!";

    #[test]
    fn the_fingerprint_secret_is_read_and_defaults_to_the_development_one() {
        assert_eq!(
            read(&[]).unwrap().fingerprint_secret,
            DEV_FINGERPRINT_SECRET
        );
        let config = read(&[("PURCHASE_FINGERPRINT_SECRET", SECRET)]).unwrap();
        assert_eq!(config.fingerprint_secret, SECRET);
    }

    #[test]
    fn a_short_fingerprint_secret_is_refused() {
        let error = read(&[("PURCHASE_FINGERPRINT_SECRET", "too-short")]).unwrap_err();
        assert!(
            error.to_string().contains("PURCHASE_FINGERPRINT_SECRET"),
            "{error}"
        );
    }

    #[test]
    fn production_refuses_the_development_fingerprint_secret() {
        let error = read(&[("APP_ENV", "production")]).unwrap_err();
        assert!(
            error.to_string().contains("PURCHASE_FINGERPRINT_SECRET"),
            "{error}"
        );
        let config = read(&[
            ("APP_ENV", "production"),
            ("PURCHASE_FINGERPRINT_SECRET", SECRET),
        ])
        .unwrap();
        assert_eq!(config.fingerprint_secret, SECRET);
    }

    #[test]
    fn zero_and_unparseable_values_are_refused_not_defaulted() {
        for (key, value) in [
            ("PAYMENT_TIMEOUT_MS", "0"),
            ("ORDER_LEASE_SECS", "abc"),
            ("PENDING_STUCK_SECS", "-1"),
            ("RECONCILE_INTERVAL_SECS", "0"),
        ] {
            let error = read(vec![(key, value)].leak()).unwrap_err();
            assert!(error.to_string().contains(key), "{error}");
        }
    }
}
