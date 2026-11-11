//! FR-17/43 and NFR-03: real verification HTTP client and shared authorization guard.
use axum::{
    Json, Router,
    body::{Body, to_bytes},
    extract::State,
    http::{HeaderMap, Request, StatusCode},
    response::IntoResponse,
    routing::post,
};
use contracts::auth::{Role, VerifyKeyRequest};
use platform::auth::{
    AuthState, DeviceKeyVerifier, SessionVerifier, SignatureResolver, issue_session,
};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, AtomicUsize, Ordering},
};
use std::time::Duration;
use telemetry_gateway::{Publication, PublishFuture, Publisher, router};
use tower::ServiceExt;
use uuid::Uuid;

const SECRET: &[u8] = b"test-session-secret-at-least-32-bytes";

#[derive(Default)]
struct Sink {
    events: Mutex<Vec<Publication>>,
    mode: AtomicUsize,
}
impl Publisher for Sink {
    fn publish(&self, event: Publication) -> PublishFuture<'_> {
        Box::pin(async move {
            self.events.lock().unwrap().push(event);
            match self.mode.load(Ordering::SeqCst) {
                1 => Err("broker failure".into()),
                2 => std::future::pending().await,
                _ => Ok(()),
            }
        })
    }
}
#[derive(Clone)]
struct Core {
    mode: Arc<AtomicUsize>,
    calls: Arc<AtomicUsize>,
}
async fn verify(
    State(core): State<Core>,
    headers: HeaderMap,
    Json(body): Json<VerifyKeyRequest>,
) -> axum::response::Response {
    assert_eq!(headers["x-service-token"], "internal-test-token");
    core.calls.fetch_add(1, Ordering::SeqCst);
    let mode = core.mode.load(Ordering::SeqCst);
    if mode == 2 {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    if mode == 3 {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let answer = match (body.key.as_str(), mode) {
        ("bus-key", 1) => json!({"outcome":"revoked","device_id":"bus-01","device_type":"bus"}),
        ("bus-key", _) => json!({"outcome":"valid","device_id":"bus-01","device_type":"bus"}),
        ("validator-key", _) => {
            json!({"outcome":"valid","device_id":"validator-01","device_type":"validator"})
        }
        _ => json!({"outcome":"invalid"}),
    };
    Json(answer).into_response()
}
struct Harness {
    app: Router,
    core: Core,
    sink: Arc<Sink>,
    now: Arc<AtomicU64>,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Harness {
    fn drop(&mut self) {
        self.task.abort();
    }
}
impl Harness {
    async fn new() -> Self {
        let core = Core {
            mode: Arc::new(AtomicUsize::new(0)),
            calls: Arc::new(AtomicUsize::new(0)),
        };
        let stub = Router::new()
            .route("/internal/v1/device-keys/verify", post(verify))
            .with_state(core.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move { axum::serve(listener, stub).await.unwrap() });
        let now = Arc::new(AtomicU64::new(1_000));
        let clock = {
            let now = now.clone();
            Arc::new(move || now.load(Ordering::SeqCst)) as platform::auth::device_cache::Clock
        };
        let verifier = DeviceKeyVerifier::with_options(
            &format!("http://{address}"),
            "internal-test-token",
            Duration::from_millis(100),
            clock.clone(),
        );
        let auth = AuthState::new(
            SessionVerifier::new(SECRET).unwrap(),
            SignatureResolver::with_device_verifier(verifier),
        )
        .with_clock(clock);
        let sink = Arc::new(Sink::default());
        Self {
            app: router(auth, sink.clone()),
            core,
            sink,
            now,
            task,
        }
    }
    async fn send(&self, headers: &[(&str, &str)], body: String) -> (StatusCode, Value) {
        let mut request =
            Request::post("/api/v1/telemetry").header("content-type", "application/json");
        for (key, value) in headers {
            request = request.header(*key, *value);
        }
        let response = self
            .app
            .clone()
            .oneshot(request.body(Body::from(body)).unwrap())
            .await
            .unwrap();
        let status = response.status();
        if status == StatusCode::UNAUTHORIZED {
            assert_eq!(response.headers()["www-authenticate"], "Bearer");
        }
        let bytes = to_bytes(response.into_body(), 100_000).await.unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }
    async fn bus(&self, body: Value) -> (StatusCode, Value) {
        self.send(&[("x-device-key", "bus-key")], body.to_string())
            .await
    }
}
fn position() -> Value {
    json!({"kind":"position","vehicle_id":"bus-01","trip_id":null,"sequence":7,"lat":40.2,"lon":-8.4,"recorded_at":"2026-01-01T00:00:00Z"})
}

#[tokio::test]
async fn only_matching_bus_credentials_reach_the_publisher() {
    let h = Harness::new().await;
    for (headers, status, code) in [
        (vec![], 401, "unauthenticated"),
        (vec![("x-device-key", "unknown")], 401, "unauthenticated"),
        (vec![("x-device-key", "validator-key")], 403, "forbidden"),
        (
            vec![
                ("x-device-key", "bus-key"),
                ("authorization", "Bearer anything"),
            ],
            422,
            "invalid_request",
        ),
    ] {
        let (got, body) = h.send(&headers, position().to_string()).await;
        assert_eq!(got.as_u16(), status);
        assert_eq!(body["error"], code);
    }
    for role in [Role::Passenger, Role::Operator, Role::Admin] {
        let bearer = format!(
            "Bearer {}",
            issue_session(SECRET, Uuid::new_v4(), role, 1_000).unwrap()
        );
        assert_eq!(
            h.send(&[("authorization", &bearer)], position().to_string())
                .await
                .0,
            StatusCode::FORBIDDEN
        );
    }
    let mut wrong = position();
    wrong["vehicle_id"] = json!("bus-02");
    assert_eq!(h.bus(wrong).await.0, StatusCode::FORBIDDEN);
    assert!(h.sink.events.lock().unwrap().is_empty());
    assert_eq!(h.bus(position()).await.0, StatusCode::ACCEPTED);
}

#[tokio::test]
async fn every_reachable_request_verifies_and_revocation_evicts_cached_permission() {
    let h = Harness::new().await;
    assert_eq!(h.bus(position()).await.0, StatusCode::ACCEPTED);
    assert_eq!(h.bus(position()).await.0, StatusCode::ACCEPTED);
    assert_eq!(h.core.calls.load(Ordering::SeqCst), 2);
    h.core.mode.store(1, Ordering::SeqCst);
    assert_eq!(h.bus(position()).await.0, StatusCode::UNAUTHORIZED);
    h.core.mode.store(2, Ordering::SeqCst);
    assert_eq!(h.bus(position()).await.0, StatusCode::UNAUTHORIZED);
    h.core.mode.store(0, Ordering::SeqCst);
    assert_eq!(h.bus(position()).await.0, StatusCode::ACCEPTED);
}

#[tokio::test]
async fn cached_keys_expire_after_120_seconds_and_cold_or_rejected_keys_fail_closed() {
    let h = Harness::new().await;
    h.core.mode.store(2, Ordering::SeqCst);
    assert_eq!(h.bus(position()).await.0, StatusCode::UNAUTHORIZED);
    h.core.mode.store(0, Ordering::SeqCst);
    assert_eq!(h.bus(position()).await.0, StatusCode::ACCEPTED);
    h.core.mode.store(2, Ordering::SeqCst);
    for (now, status) in [
        (1_119, StatusCode::ACCEPTED),
        (1_120, StatusCode::ACCEPTED),
        (1_121, StatusCode::UNAUTHORIZED),
    ] {
        h.now.store(now, Ordering::SeqCst);
        assert_eq!(h.bus(position()).await.0, status);
    }
    h.core.mode.store(0, Ordering::SeqCst);
    assert_eq!(h.bus(position()).await.0, StatusCode::ACCEPTED);
    h.core.mode.store(3, Ordering::SeqCst);
    assert_eq!(h.bus(position()).await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn malformed_or_invalid_telemetry_never_publishes() {
    let h = Harness::new().await;
    for (field, value) in [
        ("sequence", json!(0)),
        ("sequence", json!(u64::MAX)),
        ("trip_id", json!("missing-service-date")),
        ("trip_id", json!("trip@2026-02-30")),
        ("trip_id", json!("bad/trip@2026-01-01")),
        ("lat", json!(91)),
        ("lon", json!(-181)),
        ("recorded_at", json!("9999-01-01T00:00:00Z")),
    ] {
        let mut body = position();
        body[field] = value;
        let (status, response) = h.bus(body).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(response["error"], "invalid_telemetry");
    }
    for kind in ["stop", "passenger_count"] {
        let report = json!({"kind":kind,"vehicle_id":"bus-01","sequence":9,"recorded_at":"2026-01-01T00:00:00Z","trip_id":"trip@2026-01-01","stop_id":"bad/stop","event":"arrival","boarded":1,"alighted":0});
        assert_eq!(h.bus(report).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    }
    assert_eq!(
        h.send(&[("x-device-key", "bus-key")], "{private malformed".into())
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        h.send(&[("x-device-key", "bus-key")], " ".repeat(65_537))
            .await
            .0,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    assert!(h.sink.events.lock().unwrap().is_empty());
}

#[tokio::test]
async fn concurrent_retries_and_all_message_kinds_preserve_v1_envelopes() {
    let h = Harness::new().await;
    let (a, b) = tokio::join!(h.bus(position()), h.bus(position()));
    assert_eq!(a.0, StatusCode::ACCEPTED);
    assert_eq!(b.0, StatusCode::ACCEPTED);
    let events = h.sink.events.lock().unwrap().clone();
    assert_eq!(events[0], events[1]);
    assert_eq!(events[0].subject, "telemetry.v1.position.bus-01");
    let body: Value = serde_json::from_slice(&events[0].payload).unwrap();
    assert_eq!(body["occurred_at"], position()["recorded_at"]);
    assert_eq!(body["schema_version"], 1);
    assert_eq!(body["event_id"], events[0].event_id);
    for (index, (kind, extra)) in [
        (
            "stop",
            json!({"trip_id":"trip-1@2026-01-01","stop_id":"stop-1","event":"arrival"}),
        ),
        (
            "passenger_count",
            json!({"trip_id":"trip-1@2026-01-01","stop_id":"stop-1","boarded":3,"alighted":1}),
        ),
        ("status", json!({"status":"breakdown"})),
    ]
    .into_iter()
    .enumerate()
    {
        let mut report = json!({"kind":kind,"vehicle_id":"bus-01","sequence":8 + index,"recorded_at":"2026-01-01T00:00:00Z"});
        report
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        assert_eq!(h.bus(report).await.0, StatusCode::ACCEPTED);
        assert_eq!(
            h.sink.events.lock().unwrap().last().unwrap().subject,
            format!("telemetry.v1.{kind}.bus-01")
        );
    }
}

#[tokio::test]
async fn failed_or_lost_broker_ack_is_retryable_with_the_original_envelope() {
    let h = Harness::new().await;
    h.sink.mode.store(1, Ordering::SeqCst);
    assert_eq!(h.bus(position()).await.1["error"], "broker_unavailable");
    h.sink.mode.store(2, Ordering::SeqCst);
    let start = std::time::Instant::now();
    assert_eq!(h.bus(position()).await.0, StatusCode::SERVICE_UNAVAILABLE);
    assert!(start.elapsed() < Duration::from_secs(3));
    h.sink.mode.store(0, Ordering::SeqCst);
    assert_eq!(h.bus(position()).await.0, StatusCode::ACCEPTED);
    let events = h.sink.events.lock().unwrap();
    assert_eq!(events.len(), 3);
    assert!(events.windows(2).all(|pair| pair[0] == pair[1]));
}
