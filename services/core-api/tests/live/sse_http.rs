//! 004 T031: `GET /api/v1/live` through a router built here, so each test can set its own hub
//! and limits (LIV-011, LIV-012, contracts/http-api.md). `live/vehicles_http.rs` checks that
//! the access router serves it.

use crate::common;

use std::time::Duration;

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
    response::Response,
    routing::get,
};
use chrono::Utc;
use common::{live::run::send_position, state};
use contracts::api::LiveSnapshot;
use core_api::live::{handlers::live_stream, hub::Hub};
use http_body_util::BodyExt;
use sqlx::PgPool;
use tower::ServiceExt;

fn app(state: core_api::AppState) -> Router {
    Router::new()
        .route("/api/v1/live", get(live_stream))
        .with_state(state)
}

async fn open(app: &Router) -> Response {
    open_from(app, "203.0.113.1").await
}

async fn open_from(app: &Router, address: &str) -> Response {
    let request = Request::builder()
        .uri("/api/v1/live")
        .header("x-forwarded-for", address)
        .body(Body::empty())
        .unwrap();
    app.clone().oneshot(request).await.unwrap()
}

async fn first_frame(response: Response) -> String {
    let mut body = response.into_body();
    let frame = tokio::time::timeout(Duration::from_secs(5), body.frame())
        .await
        .expect("a frame within 5 s")
        .expect("the stream is open")
        .unwrap();
    String::from_utf8(frame.into_data().unwrap().to_vec()).unwrap()
}

async fn assert_unavailable(response: Response) {
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.headers()["retry-after"], "3");
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["error"], "live_unavailable");
}

#[sqlx::test]
async fn the_stream_starts_with_a_snapshot_and_a_retry_hint(pool: PgPool) {
    let now = Utc::now();
    send_position(&pool, "bus-01", 1, None, now, now).await;
    let state = state(pool.clone());
    state.live.reload(&pool, now).await.unwrap();

    let response = open(&app(state)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        response.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/event-stream")
    );
    assert_eq!(response.headers()["x-accel-buffering"], "no");
    let frame = first_frame(response).await;
    assert!(frame.contains("event: snapshot\n"), "{frame}");
    assert!(frame.contains("retry: 3000\n"), "{frame}");
    assert!(
        !frame.contains("\nid:") && !frame.starts_with("id:"),
        "no event ids: {frame}"
    );
    let data = frame
        .lines()
        .find_map(|line| line.strip_prefix("data: "))
        .expect("a data line");
    let snapshot: LiveSnapshot = serde_json::from_str(data).unwrap();
    assert_eq!(snapshot.vehicles[0].vehicle_id, "bus-01");
}

#[sqlx::test]
async fn the_stream_is_unavailable_before_the_hub_has_loaded(pool: PgPool) {
    assert_unavailable(open(&app(state(pool))).await).await;
}

#[sqlx::test]
async fn the_stream_is_unavailable_beyond_the_instance_limit(pool: PgPool) {
    let mut state = state(pool.clone());
    state.live = Hub::new(1, 1024);
    state.live.reload(&pool, Utc::now()).await.unwrap();
    let app = app(state);
    let first = open(&app).await;
    assert_eq!(first.status(), StatusCode::OK);
    assert_unavailable(open(&app).await).await;
    drop(first);
    // The slot is released when the first client goes away.
    assert_eq!(open(&app).await.status(), StatusCode::OK);
}

#[sqlx::test]
async fn one_address_beyond_its_limit_gets_429(pool: PgPool) {
    let mut state = state(pool.clone());
    state.live = Hub::new(10, 1024).with_per_address_limit(1);
    state.live.reload(&pool, Utc::now()).await.unwrap();
    let app = app(state);
    let held = open_from(&app, "203.0.113.1").await;
    assert_eq!(held.status(), StatusCode::OK);

    let refused = open_from(&app, "203.0.113.1").await;
    assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(refused.headers()["retry-after"], "3");
    let bytes = refused.into_body().collect().await.unwrap().to_bytes();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["error"], "rate_limited");

    assert_eq!(
        open_from(&app, "198.51.100.7").await.status(),
        StatusCode::OK
    );
    drop(held);
    assert_eq!(
        open_from(&app, "203.0.113.1").await.status(),
        StatusCode::OK
    );
}
