//! Auth configuration and the production guard (AUTH-016). Seeding and the first
//! administrator are added to this module with feature 002's bootstrap tasks.

use platform::auth::session::MIN_SECRET_BYTES;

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
