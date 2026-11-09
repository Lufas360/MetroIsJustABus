//! Auth configuration, the production guard, development seeds and the first administrator
//! (AUTH-016).

use std::sync::Mutex;

use contracts::auth::{DeviceType, Role};
use platform::auth::session::MIN_SECRET_BYTES;
use sqlx::PgPool;

use crate::{
    accounts::{ADMIN_LOCK_KEY, normalize_email, role_name},
    devices::key_hash,
    passwords::{Passwords, check_rules},
};

/// Committed development defaults (Compose, local runs). Never acceptable in production.
pub const DEV_SESSION_SECRET: &str = "dev-only-session-secret-do-not-use-in-production";
pub const DEV_SERVICE_TOKEN: &str = "dev-only-service-token";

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

    /// Refuses unsafe settings; the service exits instead of starting. Returns the warnings
    /// to log loudly when a development default is in use outside production.
    pub fn validate(&self) -> Result<Vec<&'static str>, ConfigError> {
        let mut problems = Vec::new();
        if self.session_secret.len() < MIN_SECRET_BYTES {
            problems.push("AUTH_SESSION_SECRET must be at least 32 bytes");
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
        } else {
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

    let has_admin = active_admins(&mut tx).await? > 0;
    if !has_admin && let Some((email, hash)) = &prepared.initial_admin {
        insert_account(&mut tx, email, hash, Role::Admin).await?;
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

async fn insert_account(
    tx: &mut sqlx::PgConnection,
    email: &str,
    hash: &str,
    role: Role,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO accounts (id, email, email_key, password_hash, role)
         VALUES ($1, $2, $3, $4, $5) ON CONFLICT DO NOTHING",
    )
    .bind(uuid::Uuid::new_v4())
    .bind(email)
    .bind(email.trim().to_lowercase())
    .bind(hash)
    .bind(role_name(role))
    .execute(tx)
    .await?;
    Ok(())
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
            _ => None,
        })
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
