//! Device-key verification for services other than `core-api` (AUTH-013, AUTH-015).
//!
//! Rule (identity contract, stale-if-error): while the core is reachable every request asks
//! it, so a revocation applies at once. The last `valid` outcome per key is remembered and
//! is used only when the core cannot be reached, for at most
//! [`DEVICE_KEY_CACHE_SECONDS`]. `invalid` and `revoked` are never remembered.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use contracts::auth::{
    DEVICE_KEY_CACHE_SECONDS, DeviceType, SERVICE_TOKEN_HEADER, VerifyKeyRequest, VerifyKeyResponse,
};

/// Seconds since the unix epoch; injected so tests control time.
pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

pub fn system_clock() -> Clock {
    Arc::new(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs())
    })
}

/// A device identified by a remembered `valid` outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedDevice {
    pub device_id: String,
    pub device_type: DeviceType,
}

struct Entry {
    device: CachedDevice,
    last_valid_at: u64,
}

/// Last `valid` outcome per key. Holds keys in memory only; it is not `Debug` on purpose.
#[derive(Default)]
pub struct DeviceKeyCache {
    entries: Mutex<HashMap<String, Entry>>,
}

impl DeviceKeyCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Remembers a `valid` outcome and forgets the key on `invalid` or `revoked`.
    pub fn record(&self, key: &str, outcome: &VerifyKeyResponse, now: u64) {
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        match outcome {
            VerifyKeyResponse::Valid {
                device_id,
                device_type,
            } => {
                entries.retain(|_, entry| is_fresh(entry, now));
                entries.insert(
                    key.to_owned(),
                    Entry {
                        device: CachedDevice {
                            device_id: device_id.clone(),
                            device_type: *device_type,
                        },
                        last_valid_at: now,
                    },
                );
            }
            VerifyKeyResponse::Invalid | VerifyKeyResponse::Revoked { .. } => {
                entries.remove(key);
            }
        }
    }

    /// Only for use when the core cannot be reached: the device whose last `valid` outcome
    /// for this key is at most [`DEVICE_KEY_CACHE_SECONDS`] old.
    pub fn lookup_when_core_unreachable(&self, key: &str, now: u64) -> Option<CachedDevice> {
        let entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        entries
            .get(key)
            .filter(|entry| is_fresh(entry, now))
            .map(|entry| entry.device.clone())
    }
}

fn is_fresh(entry: &Entry, now: u64) -> bool {
    now.saturating_sub(entry.last_valid_at) <= DEVICE_KEY_CACHE_SECONDS
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyError {
    /// The core could not be reached (or failed) and the key has no fresh `valid` outcome.
    /// Callers answer `401 unauthenticated`.
    Unavailable,
    /// The core refused this service (wrong `X-Service-Token`) or answered something
    /// unexpected. A configuration fault, not an outage: the cache is not used.
    Rejected,
}

/// Client of `POST /internal/v1/device-keys/verify`.
pub struct DeviceKeyVerifier {
    http: reqwest::Client,
    url: String,
    service_token: String,
    cache: DeviceKeyCache,
    clock: Clock,
    // Keeps the count of calls that fell back to the cache, for tests and diagnostics.
    fallbacks: AtomicU64,
}

/// Per-request limit when calling the core.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(2);

impl DeviceKeyVerifier {
    /// `core_url` is the base URL of `core-api`, without a trailing path.
    pub fn new(core_url: &str, service_token: &str) -> Self {
        Self::with_options(core_url, service_token, REQUEST_TIMEOUT, system_clock())
    }

    pub fn with_options(
        core_url: &str,
        service_token: &str,
        timeout: Duration,
        clock: Clock,
    ) -> Self {
        let http = reqwest::Client::builder()
            .timeout(timeout)
            .build()
            .expect("HTTP client configuration is valid");
        Self {
            http,
            url: format!(
                "{}/internal/v1/device-keys/verify",
                core_url.trim_end_matches('/')
            ),
            service_token: service_token.to_owned(),
            cache: DeviceKeyCache::new(),
            clock,
            fallbacks: AtomicU64::new(0),
        }
    }

    /// Number of verifications answered from the cache because the core was unreachable.
    pub fn fallback_count(&self) -> u64 {
        self.fallbacks.load(Ordering::Relaxed)
    }

    /// Returns `Valid`, `Invalid` or `Revoked` as decided by the core, or a remembered
    /// `Valid` while the core is unreachable.
    pub async fn verify(&self, key: &str) -> Result<VerifyKeyResponse, VerifyError> {
        let now = (self.clock)();
        match self.ask_core(key).await {
            Ok(outcome) => {
                self.cache.record(key, &outcome, now);
                Ok(outcome)
            }
            Err(VerifyError::Rejected) => Err(VerifyError::Rejected),
            Err(VerifyError::Unavailable) => {
                let device = self
                    .cache
                    .lookup_when_core_unreachable(key, now)
                    .ok_or(VerifyError::Unavailable)?;
                self.fallbacks.fetch_add(1, Ordering::Relaxed);
                Ok(VerifyKeyResponse::Valid {
                    device_id: device.device_id,
                    device_type: device.device_type,
                })
            }
        }
    }

    async fn ask_core(&self, key: &str) -> Result<VerifyKeyResponse, VerifyError> {
        let response = self
            .http
            .post(&self.url)
            .header(SERVICE_TOKEN_HEADER, &self.service_token)
            .json(&VerifyKeyRequest {
                key: key.to_owned(),
            })
            .send()
            .await
            .map_err(|_| VerifyError::Unavailable)?;
        let status = response.status();
        if status.is_server_error() {
            return Err(VerifyError::Unavailable);
        }
        if !status.is_success() {
            return Err(VerifyError::Rejected);
        }
        response
            .json::<VerifyKeyResponse>()
            .await
            .map_err(|_| VerifyError::Rejected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        Json, Router,
        extract::State,
        http::{HeaderMap, StatusCode},
        routing::post,
    };
    use serde_json::{Value, json};
    use tokio::net::TcpListener;

    fn valid(id: &str) -> VerifyKeyResponse {
        VerifyKeyResponse::Valid {
            device_id: id.into(),
            device_type: DeviceType::Bus,
        }
    }

    fn revoked(id: &str) -> VerifyKeyResponse {
        VerifyKeyResponse::Revoked {
            device_id: id.into(),
            device_type: DeviceType::Bus,
        }
    }

    #[test]
    fn entry_is_used_during_an_outage_for_120_seconds_only() {
        let cache = DeviceKeyCache::new();
        cache.record("k", &valid("bus-01"), 1_000);
        for age in [0, 119, 120] {
            assert!(
                cache
                    .lookup_when_core_unreachable("k", 1_000 + age)
                    .is_some(),
                "age {age}"
            );
        }
        for age in [121, 600] {
            assert!(
                cache
                    .lookup_when_core_unreachable("k", 1_000 + age)
                    .is_none(),
                "age {age}"
            );
        }
    }

    #[test]
    fn a_revoked_or_invalid_outcome_evicts_the_entry() {
        let cache = DeviceKeyCache::new();
        cache.record("k", &valid("bus-01"), 1_000);
        cache.record("k", &revoked("bus-01"), 1_010);
        assert!(cache.lookup_when_core_unreachable("k", 1_011).is_none());

        cache.record("k", &valid("bus-01"), 1_020);
        cache.record("k", &VerifyKeyResponse::Invalid, 1_021);
        assert!(cache.lookup_when_core_unreachable("k", 1_022).is_none());
    }

    #[test]
    fn invalid_and_revoked_are_never_remembered() {
        let cache = DeviceKeyCache::new();
        cache.record("a", &VerifyKeyResponse::Invalid, 1_000);
        cache.record("b", &revoked("bus-01"), 1_000);
        assert!(cache.lookup_when_core_unreachable("a", 1_000).is_none());
        assert!(cache.lookup_when_core_unreachable("b", 1_000).is_none());
    }

    #[test]
    fn an_unknown_key_is_refused_during_an_outage() {
        let cache = DeviceKeyCache::new();
        cache.record("known", &valid("bus-01"), 1_000);
        assert!(cache.lookup_when_core_unreachable("other", 1_001).is_none());
    }

    #[test]
    fn a_later_valid_outcome_refreshes_the_window() {
        let cache = DeviceKeyCache::new();
        cache.record("k", &valid("bus-01"), 1_000);
        cache.record("k", &valid("bus-01"), 1_100);
        assert!(cache.lookup_when_core_unreachable("k", 1_220).is_some());
        assert!(cache.lookup_when_core_unreachable("k", 1_221).is_none());
    }

    #[test]
    fn expired_entries_are_dropped_when_recording() {
        let cache = DeviceKeyCache::new();
        cache.record("old", &valid("bus-01"), 1_000);
        cache.record("new", &valid("bus-02"), 2_000);
        assert_eq!(cache.entries.lock().unwrap().len(), 1);
    }

    #[derive(Clone)]
    enum Reply {
        Json(Value),
        Status(u16),
        Hang,
    }

    /// Service token header and JSON body of one request.
    type Seen = (Option<String>, Value);

    #[derive(Clone)]
    struct Fake {
        reply: Arc<Mutex<Reply>>,
        seen: Arc<Mutex<Vec<Seen>>>,
    }

    async fn handler(
        State(fake): State<Fake>,
        headers: HeaderMap,
        Json(body): Json<Value>,
    ) -> (StatusCode, Json<Value>) {
        let token = headers
            .get(SERVICE_TOKEN_HEADER)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        fake.seen.lock().unwrap().push((token, body));
        let reply = fake.reply.lock().unwrap().clone();
        match reply {
            Reply::Json(value) => (StatusCode::OK, Json(value)),
            Reply::Status(code) => (StatusCode::from_u16(code).unwrap(), Json(json!({}))),
            Reply::Hang => {
                tokio::time::sleep(Duration::from_secs(30)).await;
                (StatusCode::OK, Json(json!({"outcome": "invalid"})))
            }
        }
    }

    struct Harness {
        fake: Fake,
        verifier: DeviceKeyVerifier,
        now: Arc<AtomicU64>,
    }

    impl Harness {
        async fn start(reply: Reply) -> Self {
            let fake = Fake {
                reply: Arc::new(Mutex::new(reply)),
                seen: Arc::default(),
            };
            let app = Router::new()
                .route("/internal/v1/device-keys/verify", post(handler))
                .with_state(fake.clone());
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
            let now = Arc::new(AtomicU64::new(1_000));
            let clock_now = now.clone();
            let clock: Clock = Arc::new(move || clock_now.load(Ordering::SeqCst));
            let verifier = DeviceKeyVerifier::with_options(
                &url,
                "svc-token",
                Duration::from_millis(300),
                clock,
            );
            Self {
                fake,
                verifier,
                now,
            }
        }

        fn reply(&self, reply: Reply) {
            *self.fake.reply.lock().unwrap() = reply;
        }

        fn advance(&self, seconds: u64) {
            self.now.fetch_add(seconds, Ordering::SeqCst);
        }
    }

    #[tokio::test]
    async fn parses_the_contract_examples_and_sends_the_exact_request() {
        let examples = [
            (
                json!({"outcome": "valid", "device_id": "bus-01", "device_type": "bus"}),
                valid("bus-01"),
            ),
            (json!({"outcome": "invalid"}), VerifyKeyResponse::Invalid),
            (
                json!({"outcome": "revoked", "device_id": "bus-01", "device_type": "bus"}),
                revoked("bus-01"),
            ),
        ];
        let harness = Harness::start(Reply::Status(500)).await;
        for (body, expected) in examples {
            harness.reply(Reply::Json(body));
            assert_eq!(harness.verifier.verify("mk_abc").await, Ok(expected));
        }
        let seen = harness.fake.seen.lock().unwrap();
        assert_eq!(seen.len(), 3);
        for (token, body) in seen.iter() {
            assert_eq!(token.as_deref(), Some("svc-token"));
            assert_eq!(body, &json!({"key": "mk_abc"}));
        }
    }

    #[tokio::test]
    async fn a_key_revoked_while_the_core_is_reachable_is_refused_inside_the_window() {
        let harness = Harness::start(Reply::Json(
            json!({"outcome": "valid", "device_id": "bus-01", "device_type": "bus"}),
        ))
        .await;
        assert_eq!(harness.verifier.verify("k").await, Ok(valid("bus-01")));
        harness.advance(5);
        harness.reply(Reply::Json(
            json!({"outcome": "revoked", "device_id": "bus-01", "device_type": "bus"}),
        ));
        assert_eq!(harness.verifier.verify("k").await, Ok(revoked("bus-01")));
        // Then the core goes away: the revoked key must not come back from the cache.
        harness.reply(Reply::Status(503));
        harness.advance(5);
        assert_eq!(
            harness.verifier.verify("k").await,
            Err(VerifyError::Unavailable)
        );
    }

    #[tokio::test]
    async fn during_an_outage_only_fresh_valid_keys_pass() {
        let harness = Harness::start(Reply::Json(
            json!({"outcome": "valid", "device_id": "bus-01", "device_type": "bus"}),
        ))
        .await;
        assert_eq!(harness.verifier.verify("k").await, Ok(valid("bus-01")));

        harness.reply(Reply::Status(503));
        harness.advance(119);
        assert_eq!(harness.verifier.verify("k").await, Ok(valid("bus-01")));
        assert_eq!(
            harness.verifier.verify("never-seen").await,
            Err(VerifyError::Unavailable)
        );
        harness.advance(2);
        assert_eq!(
            harness.verifier.verify("k").await,
            Err(VerifyError::Unavailable)
        );
        assert_eq!(harness.verifier.fallback_count(), 1);
    }

    #[tokio::test]
    async fn a_reachable_core_is_asked_on_every_request() {
        let harness = Harness::start(Reply::Json(
            json!({"outcome": "valid", "device_id": "bus-01", "device_type": "bus"}),
        ))
        .await;
        for _ in 0..3 {
            harness.verifier.verify("k").await.unwrap();
        }
        assert_eq!(harness.fake.seen.lock().unwrap().len(), 3);
        assert_eq!(harness.verifier.fallback_count(), 0);
    }

    #[tokio::test]
    async fn a_timeout_counts_as_an_outage() {
        let harness = Harness::start(Reply::Json(
            json!({"outcome": "valid", "device_id": "bus-01", "device_type": "bus"}),
        ))
        .await;
        harness.verifier.verify("k").await.unwrap();
        harness.reply(Reply::Hang);
        harness.advance(10);
        assert_eq!(harness.verifier.verify("k").await, Ok(valid("bus-01")));
        assert_eq!(
            harness.verifier.verify("other").await,
            Err(VerifyError::Unavailable)
        );
    }

    #[tokio::test]
    async fn a_refused_service_token_does_not_fall_back_to_the_cache() {
        let harness = Harness::start(Reply::Json(
            json!({"outcome": "valid", "device_id": "bus-01", "device_type": "bus"}),
        ))
        .await;
        harness.verifier.verify("k").await.unwrap();
        harness.reply(Reply::Status(401));
        assert_eq!(
            harness.verifier.verify("k").await,
            Err(VerifyError::Rejected)
        );
    }

    #[tokio::test]
    async fn an_unreachable_core_with_an_empty_cache_is_unavailable() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        drop(listener);
        let verifier = DeviceKeyVerifier::with_options(
            &url,
            "svc-token",
            Duration::from_millis(300),
            system_clock(),
        );
        assert_eq!(verifier.verify("k").await, Err(VerifyError::Unavailable));
    }
}
