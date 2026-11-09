//! In-memory sliding-window limiter for sign-in failures (AUTH-004, research R7).
//! It relies on a single `core-api` instance. Time is injected so windows are testable.

use std::{
    collections::{HashMap, VecDeque},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

/// Failures allowed per normalized email in one window.
pub const DEFAULT_EMAIL_LIMIT: usize = 5;
/// Failures allowed per client address in one window.
pub const DEFAULT_ADDRESS_LIMIT: usize = 30;
/// Window length.
pub const DEFAULT_WINDOW_SECONDS: u64 = 15 * 60;

/// Keys are dropped after their window; this caps memory when many distinct keys fail.
const MAX_KEYS: usize = 100_000;

pub type Clock = Box<dyn Fn() -> u64 + Send + Sync>;

pub struct RateLimiter {
    window: u64,
    email_limit: usize,
    address_limit: usize,
    clock: Clock,
    failures: Mutex<HashMap<String, VecDeque<u64>>>,
}

impl RateLimiter {
    pub fn new() -> Self {
        Self::with_options(
            DEFAULT_WINDOW_SECONDS,
            DEFAULT_EMAIL_LIMIT,
            DEFAULT_ADDRESS_LIMIT,
            Box::new(|| {
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |elapsed| elapsed.as_secs())
            }),
        )
    }

    pub fn with_options(
        window_seconds: u64,
        email_limit: usize,
        address_limit: usize,
        clock: Clock,
    ) -> Self {
        Self {
            window: window_seconds,
            email_limit,
            address_limit,
            clock,
            failures: Mutex::default(),
        }
    }

    /// `Err(retry_after_seconds)` when the email or the address already used up its failures
    /// in the current window; call before checking a password.
    pub fn check(&self, email_key: &str, address: &str) -> Result<(), u64> {
        let now = (self.clock)();
        let mut failures = self.lock();
        let email = blocked_for(
            &mut failures,
            &email_id(email_key),
            self.email_limit,
            self.window,
            now,
        );
        let addr = blocked_for(
            &mut failures,
            &address_id(address),
            self.address_limit,
            self.window,
            now,
        );
        match email.max(addr) {
            Some(seconds) => Err(seconds),
            None => Ok(()),
        }
    }

    /// Counts one failed attempt against the email and the address.
    pub fn record_failure(&self, email_key: &str, address: &str) {
        let now = (self.clock)();
        let mut failures = self.lock();
        if failures.len() >= MAX_KEYS {
            failures.retain(|_, times| {
                times
                    .back()
                    .is_some_and(|last| now.saturating_sub(*last) < self.window)
            });
        }
        for id in [email_id(email_key), address_id(address)] {
            failures.entry(id).or_default().push_back(now);
        }
    }

    /// A successful sign-in clears the email counter (not the address counter).
    pub fn clear_email(&self, email_key: &str) {
        self.lock().remove(&email_id(email_key));
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, VecDeque<u64>>> {
        self.failures.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self::new()
    }
}

fn email_id(email_key: &str) -> String {
    format!("email:{email_key}")
}

fn address_id(address: &str) -> String {
    format!("addr:{address}")
}

/// Drops expired failures of `id`; returns seconds until the oldest one expires when the
/// remaining count has reached `limit`.
fn blocked_for(
    failures: &mut HashMap<String, VecDeque<u64>>,
    id: &str,
    limit: usize,
    window: u64,
    now: u64,
) -> Option<u64> {
    let times = failures.get_mut(id)?;
    while times
        .front()
        .is_some_and(|t| now.saturating_sub(*t) >= window)
    {
        times.pop_front();
    }
    if times.is_empty() {
        failures.remove(id);
        return None;
    }
    if times.len() >= limit {
        let oldest = *times.front()?;
        return Some((oldest + window).saturating_sub(now).max(1));
    }
    None
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    };

    use super::*;

    fn limiter(email: usize, address: usize) -> (RateLimiter, Arc<AtomicU64>) {
        let now = Arc::new(AtomicU64::new(10_000));
        let clock_now = now.clone();
        let limiter = RateLimiter::with_options(
            900,
            email,
            address,
            Box::new(move || clock_now.load(Ordering::SeqCst)),
        );
        (limiter, now)
    }

    #[test]
    fn the_fifth_failure_is_allowed_and_the_sixth_attempt_is_blocked() {
        let (limiter, _) = limiter(5, 1000);
        for attempt in 1..=5 {
            assert_eq!(
                limiter.check("a@b.c", "1.1.1.1"),
                Ok(()),
                "attempt {attempt}"
            );
            limiter.record_failure("a@b.c", "1.1.1.1");
        }
        assert!(limiter.check("a@b.c", "1.1.1.1").is_err());
    }

    #[test]
    fn retry_after_counts_down_to_the_oldest_failure_leaving_the_window() {
        let (limiter, now) = limiter(2, 1000);
        limiter.record_failure("a@b.c", "x");
        now.fetch_add(100, Ordering::SeqCst);
        limiter.record_failure("a@b.c", "x");
        assert_eq!(limiter.check("a@b.c", "y"), Err(800));
        now.fetch_add(300, Ordering::SeqCst);
        assert_eq!(limiter.check("a@b.c", "y"), Err(500));
    }

    #[test]
    fn the_window_expires() {
        let (limiter, now) = limiter(2, 1000);
        limiter.record_failure("a@b.c", "x");
        limiter.record_failure("a@b.c", "x");
        assert!(limiter.check("a@b.c", "y").is_err());
        now.fetch_add(899, Ordering::SeqCst);
        assert!(limiter.check("a@b.c", "y").is_err());
        now.fetch_add(1, Ordering::SeqCst);
        assert_eq!(limiter.check("a@b.c", "y"), Ok(()));
    }

    #[test]
    fn success_clears_the_email_counter_only() {
        let (limiter, _) = limiter(2, 3);
        limiter.record_failure("a@b.c", "x");
        limiter.record_failure("a@b.c", "x");
        limiter.clear_email("a@b.c");
        assert_eq!(limiter.check("a@b.c", "other"), Ok(()));
        // The address still carries its two failures plus one more.
        limiter.record_failure("c@d.e", "x");
        assert!(limiter.check("new@x.y", "x").is_err());
    }

    #[test]
    fn emails_and_addresses_are_independent() {
        let (limiter, _) = limiter(2, 3);
        limiter.record_failure("a@b.c", "1");
        limiter.record_failure("a@b.c", "2");
        assert!(limiter.check("a@b.c", "3").is_err());
        assert_eq!(limiter.check("other@b.c", "3"), Ok(()));
    }

    #[test]
    fn an_address_is_limited_across_many_emails() {
        let (limiter, _) = limiter(5, 30);
        for n in 0..30 {
            limiter.record_failure(&format!("user{n}@b.c"), "9.9.9.9");
        }
        assert!(limiter.check("fresh@b.c", "9.9.9.9").is_err());
        assert_eq!(limiter.check("fresh@b.c", "8.8.8.8"), Ok(()));
    }

    #[test]
    fn defaults_are_five_per_email_and_thirty_per_address_in_fifteen_minutes() {
        assert_eq!(DEFAULT_EMAIL_LIMIT, 5);
        assert_eq!(DEFAULT_ADDRESS_LIMIT, 30);
        assert_eq!(DEFAULT_WINDOW_SECONDS, 900);
    }
}
