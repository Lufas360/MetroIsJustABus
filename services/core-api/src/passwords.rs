//! Password rules and Argon2id hashing (AUTH-002, AUTH-004).
//!
//! Hashing runs on the blocking pool behind a semaphore so a burst of sign-ins cannot
//! exhaust memory or starve the async runtime. A sign-in for an unknown account verifies
//! against a fixed dummy hash, so both paths cost about the same.

use std::sync::Arc;

use argon2::{
    Algorithm, Argon2, Params, PasswordHasher, PasswordVerifier, Version,
    password_hash::phc::PasswordHash,
};
use tokio::sync::Semaphore;

/// Argon2id parameters: 19 MiB, 2 iterations, 1 lane.
const MEMORY_KIB: u32 = 19 * 1024;
const ITERATIONS: u32 = 2;
const LANES: u32 = 1;
/// Hashes computed at the same time.
const CONCURRENT_HASHES: usize = 4;

pub const MIN_LENGTH: usize = 10;
pub const MAX_LENGTH: usize = 128;

/// A broken password rule; the message names the rule (AUTH-002).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    Length,
    SameAsEmail,
    TooCommon,
}

impl Rule {
    pub fn message(self) -> &'static str {
        match self {
            Self::Length => "password must be 10 to 128 characters",
            Self::SameAsEmail => "password must not be your email address or its local part",
            Self::TooCommon => "password is too common",
        }
    }
}

/// Very common passwords of at least 10 characters (lower case).
const COMMON: &[&str] = &[
    "1234567890",
    "0123456789",
    "12345678910",
    "123456789012",
    "1q2w3e4r5t",
    "1qaz2wsx3edc",
    "abcdefghij",
    "abcd123456",
    "abc1234567",
    "asdfghjkl1",
    "asdfghjklq",
    "baseball123",
    "changeme123",
    "iloveyou12",
    "iloveyou123",
    "letmein123",
    "letmein1234",
    "monkey1234",
    "passw0rd12",
    "password01",
    "password10",
    "password11",
    "password12",
    "password123",
    "password1234",
    "password12345",
    "password2020",
    "password2021",
    "password2022",
    "password2023",
    "password2024",
    "password2025",
    "password2026",
    "passwordpassword",
    "qazwsxedc1",
    "qwerty1234",
    "qwerty12345",
    "qwerty123456",
    "qwertyuiop",
    "qwertyuiop1",
    "qwertyuiop123",
    "sunshine123",
    "superman123",
    "trustno1234",
    "welcome123",
    "welcome1234",
    "welcome12345",
    "zaq12wsxcde",
    "0987654321",
    "1111111111",
    "2222222222",
    "9876543210",
    "aaaaaaaaaa",
    "football123",
    "dragon12345",
    "master12345",
    "admin12345",
    "administrator",
    "adminadmin",
    "adminadmin1",
    "pass123456",
    "test123456",
    "testtesttest",
    "mypassword1",
    "mypassword12",
    "mypassword123",
    "p@ssw0rd123",
    "p@ssword123",
    "p@ssw0rd1234",
];

/// Checks `password` against the rules; the email is the one the account uses.
pub fn check_rules(password: &str, email: &str) -> Result<(), Rule> {
    let length = password.chars().count();
    if !(MIN_LENGTH..=MAX_LENGTH).contains(&length) {
        return Err(Rule::Length);
    }
    let lower = password.to_lowercase();
    let email = email.trim().to_lowercase();
    let local = email.split('@').next().unwrap_or_default();
    if lower == email || (!local.is_empty() && lower == local) {
        return Err(Rule::SameAsEmail);
    }
    if COMMON.contains(&lower.as_str()) {
        return Err(Rule::TooCommon);
    }
    Ok(())
}

#[derive(Debug)]
pub struct HashError;

/// Hashes and verifies passwords off the async runtime.
#[derive(Clone)]
pub struct Passwords {
    argon: Arc<Argon2<'static>>,
    permits: Arc<Semaphore>,
    dummy_hash: Arc<str>,
}

impl Passwords {
    pub fn new() -> Self {
        let params =
            Params::new(MEMORY_KIB, ITERATIONS, LANES, None).expect("Argon2 parameters are valid");
        let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
        let dummy_hash = argon
            .hash_password(b"dummy password for unknown accounts")
            .expect("hashing a fixed password cannot fail")
            .to_string();
        Self {
            argon: Arc::new(argon),
            permits: Arc::new(Semaphore::new(CONCURRENT_HASHES)),
            dummy_hash: dummy_hash.into(),
        }
    }

    /// PHC string for `password` with a fresh random salt.
    pub async fn hash(&self, password: String) -> Result<String, HashError> {
        let argon = self.argon.clone();
        self.run(move || {
            argon
                .hash_password(password.as_bytes())
                .map(|hash| hash.to_string())
                .map_err(|_| HashError)
        })
        .await?
    }

    /// Checks `password` against `hash`. With `None` (no such account) it verifies against
    /// the dummy hash and always answers `false`.
    pub async fn verify(&self, password: String, hash: Option<String>) -> bool {
        let known = hash.is_some();
        let stored = hash.unwrap_or_else(|| self.dummy_hash.to_string());
        let argon = self.argon.clone();
        let matched = self
            .run(move || {
                PasswordHash::new(&stored)
                    .map(|parsed| argon.verify_password(password.as_bytes(), &parsed).is_ok())
                    .unwrap_or(false)
            })
            .await
            .unwrap_or(false);
        known && matched
    }

    async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, HashError> {
        let _permit = self.permits.acquire().await.map_err(|_| HashError)?;
        tokio::task::spawn_blocking(work)
            .await
            .map_err(|_| HashError)
    }
}

impl Default for Passwords {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    #[test]
    fn length_is_ten_to_one_hundred_twenty_eight_characters() {
        let email = "user@example.com";
        assert_eq!(check_rules(&"a1".repeat(4), email), Err(Rule::Length));
        assert_eq!(check_rules("short-9-ch", email), Ok(()));
        assert_eq!(check_rules("shorter-9", email), Err(Rule::Length));
        assert_eq!(check_rules(&"x".repeat(128), email), Ok(()));
        assert_eq!(check_rules(&"x".repeat(129), email), Err(Rule::Length));
        assert_eq!(check_rules("", email), Err(Rule::Length));
    }

    #[test]
    fn length_counts_characters_not_bytes() {
        // Nine characters, eighteen bytes: still too short.
        assert_eq!(check_rules("ééééééééé", "a@b.c"), Err(Rule::Length));
        assert_eq!(check_rules("éééééééééé", "a@b.c"), Ok(()));
    }

    #[test]
    fn the_email_and_its_local_part_are_refused() {
        let email = "longlocalpart@example.com";
        assert_eq!(
            check_rules("longlocalpart@example.com", email),
            Err(Rule::SameAsEmail)
        );
        assert_eq!(
            check_rules("LongLocalPart@Example.com", email),
            Err(Rule::SameAsEmail)
        );
        assert_eq!(check_rules("longlocalpart", email), Err(Rule::SameAsEmail));
        assert_eq!(check_rules("longlocalpart-and-more", email), Ok(()));
    }

    #[test]
    fn very_common_passwords_are_refused_in_any_case() {
        for password in ["password123", "Password123", "QWERTYUIOP", "1234567890"] {
            assert_eq!(
                check_rules(password, "x@y.z"),
                Err(Rule::TooCommon),
                "{password}"
            );
        }
    }

    #[test]
    fn there_are_no_composition_rules() {
        for password in [
            "alllowercaseletters",
            "ALLUPPERCASELETTERS",
            "9182736450918",
            "correct horse battery",
        ] {
            assert_eq!(check_rules(password, "x@y.z"), Ok(()), "{password}");
        }
    }

    #[test]
    fn the_common_list_only_holds_lower_case_passwords_that_pass_the_length_rule() {
        for entry in COMMON {
            assert_eq!(*entry, entry.to_lowercase());
            assert!(entry.chars().count() >= MIN_LENGTH, "{entry}");
        }
    }

    #[test]
    fn every_failure_names_its_rule() {
        assert!(Rule::Length.message().contains("10 to 128"));
        assert!(Rule::SameAsEmail.message().contains("email"));
        assert!(Rule::TooCommon.message().contains("common"));
    }

    #[test]
    fn seeded_development_passwords_pass_the_rules() {
        for (password, email) in [
            ("dev-passenger-pass", "passenger@metro.test"),
            ("dev-operator-pass", "operator@metro.test"),
            ("dev-admin-pass", "admin@metro.test"),
        ] {
            assert_eq!(check_rules(password, email), Ok(()));
        }
    }

    #[tokio::test]
    async fn a_hash_is_an_argon2id_phc_string_and_verifies_only_the_right_password() {
        let passwords = Passwords::new();
        let hash = passwords
            .hash("correct horse battery".into())
            .await
            .unwrap();
        assert!(
            hash.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"),
            "{hash}"
        );
        assert!(
            passwords
                .verify("correct horse battery".into(), Some(hash.clone()))
                .await
        );
        assert!(
            !passwords
                .verify("correct horse batterz".into(), Some(hash.clone()))
                .await
        );
        let again = passwords
            .hash("correct horse battery".into())
            .await
            .unwrap();
        assert_ne!(hash, again, "each hash has its own salt");
    }

    #[tokio::test]
    async fn an_unknown_account_never_verifies_and_a_garbage_hash_is_refused() {
        let passwords = Passwords::new();
        assert!(!passwords.verify("anything at all".into(), None).await);
        assert!(
            !passwords
                .verify("anything at all".into(), Some("not-a-hash".into()))
                .await
        );
    }

    #[tokio::test]
    async fn both_verification_paths_cost_the_same_order_of_magnitude() {
        let passwords = Passwords::new();
        let hash = passwords
            .hash("correct horse battery".into())
            .await
            .unwrap();
        let time = |known: bool| {
            let passwords = passwords.clone();
            let hash = hash.clone();
            async move {
                let mut samples = Vec::new();
                for _ in 0..5 {
                    let started = Instant::now();
                    passwords
                        .verify("wrong password here".into(), known.then(|| hash.clone()))
                        .await;
                    samples.push(started.elapsed().as_secs_f64());
                }
                samples.sort_by(f64::total_cmp);
                samples[2]
            }
        };
        let existing = time(true).await;
        let unknown = time(false).await;
        let ratio = existing.max(unknown) / existing.min(unknown);
        assert!(
            ratio < 10.0,
            "existing {existing:.4}s vs unknown {unknown:.4}s"
        );
    }
}
