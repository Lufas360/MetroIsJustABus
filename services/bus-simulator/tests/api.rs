//! FR-16/43: control API is service-only and transactional.
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use bus_simulator::{
    network::Schedule,
    runtime::{AppState, router},
    store::{MIGRATOR, Store},
};
use platform::auth::{AuthState, SessionVerifier, SignatureResolver};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    collections::BTreeMap,
    sync::{Arc, atomic::AtomicBool},
};
use tokio::sync::RwLock;
use tower::ServiceExt;
use uuid::Uuid;
async fn setup(pool: PgPool) -> axum::Router {
    MIGRATOR.run(&pool).await.unwrap();
    let store = Store(pool);
    store.register("bus-01").await.unwrap();
    let state = AppState {
        store,
        keys: Arc::new(BTreeMap::from([(
            "bus-01".into(),
            "never-return-this-key".into(),
        )])),
        schedule: Arc::new(RwLock::new(Schedule::default())),
        initialized: Arc::new(AtomicBool::new(true)),
        schedule_ready: Arc::new(AtomicBool::new(true)),
    };
    let auth = AuthState::new(
        SessionVerifier::new(b"test-secret-at-least-thirty-two-bytes").unwrap(),
        SignatureResolver::sessions_only(),
    )
    .with_service_token("test-internal");
    router(state, auth)
}
async fn call(
    app: axum::Router,
    method: &str,
    path: &str,
    token: bool,
    key: Option<Uuid>,
    body: Value,
) -> (StatusCode, Value) {
    let mut r = Request::builder()
        .method(method)
        .uri(path)
        .header("content-type", "application/json");
    if token {
        r = r.header("x-service-token", "test-internal");
    }
    if let Some(key) = key {
        r = r.header("idempotency-key", key.to_string());
    }
    let response = app
        .oneshot(r.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 100_000).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}
#[sqlx::test]
async fn controls_require_service_token_and_never_return_device_keys(pool: PgPool) {
    let app = setup(pool).await;
    assert_eq!(
        call(
            app.clone(),
            "GET",
            "/api/v1/vehicles",
            false,
            None,
            Value::Null
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    let (status, list) = call(
        app.clone(),
        "GET",
        "/api/v1/vehicles",
        true,
        None,
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list[0]["state"], "idle");
    assert_eq!(list[0]["unassigned_trip_count"], 0);
    assert!(list[0]["lat"].is_null());
    assert!(!list.to_string().contains("never-return"));
    let path = "/api/v1/vehicles/bus-01/faults";
    assert_eq!(
        call(
            app.clone(),
            "POST",
            path,
            true,
            None,
            json!({"kind":"reset"})
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    for body in [
        json!({"kind":"offline","duration_seconds":0}),
        json!({"kind":"offline","duration_seconds":3601}),
        json!({"kind":"reset","secret":"bad"}),
    ] {
        assert_eq!(
            call(app.clone(), "POST", path, true, Some(Uuid::new_v4()), body)
                .await
                .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    let key = Uuid::new_v4();
    let body = json!({"kind":"offline","duration_seconds":31});
    let (a, b) = tokio::join!(
        call(app.clone(), "POST", path, true, Some(key), body.clone()),
        call(app.clone(), "POST", path, true, Some(key), body.clone())
    );
    assert_eq!(a, b);
    assert_eq!(a.0, StatusCode::OK);
    assert_eq!(
        call(
            app.clone(),
            "POST",
            path,
            true,
            Some(key),
            json!({"kind":"reset"})
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        call(app.clone(), "POST", path, true, Some(Uuid::new_v4()), body)
            .await
            .1["error"],
        "fault_active"
    );
    assert_eq!(
        call(
            app.clone(),
            "POST",
            path,
            true,
            Some(Uuid::new_v4()),
            json!({"kind":"reset"})
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(
            app,
            "POST",
            "/api/v1/vehicles/unknown/faults",
            true,
            Some(Uuid::new_v4()),
            json!({"kind":"reset"})
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
}
