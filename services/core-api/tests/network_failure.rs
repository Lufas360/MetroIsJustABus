//! Constitution IV, R19, NET-025, NET-026: time limits, retries and recovery.

mod common;

use std::{
    sync::atomic::{AtomicU32, Ordering},
    time::{Duration, Instant},
};

use axum::http::StatusCode;
use common::{
    Api, count,
    network::{bytes, mini_snapshot},
    state,
};
use core_api::network::{
    NetworkStatus,
    load::{LOCK_KEY, LoadError, LoadOutcome, load, load_with_limit, retry_load},
    validate::Problem,
};
use sqlx::PgPool;

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_stuck_read_answers_unavailable_and_recovers_without_a_restart(pool: PgPool) {
    load(&pool, &bytes(&mini_snapshot())).await.unwrap();
    let api = Api::new(state(pool.clone()));
    let mut blocker = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE route_variants IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *blocker)
        .await
        .unwrap();

    let start = Instant::now();
    let reply = api.get("/api/v1/lines/S1", &[]).await;
    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(reply.json["error"], "database_unavailable");
    assert!(start.elapsed() < Duration::from_secs(5));

    blocker.rollback().await.unwrap();
    assert_eq!(
        api.get("/api/v1/lines/S1", &[]).await.status,
        StatusCode::OK
    );
}

fn database_error() -> LoadError {
    LoadError::Database(sqlx::Error::PoolTimedOut)
}

#[tokio::test]
async fn database_errors_are_retried_until_the_load_succeeds() {
    let status = NetworkStatus::default();
    let attempts = AtomicU32::new(0);
    retry_load(&status, Duration::ZERO, || async {
        match attempts.fetch_add(1, Ordering::SeqCst) {
            0 | 1 => Err(database_error()),
            _ => Ok(LoadOutcome::Loaded),
        }
    })
    .await;
    assert_eq!(attempts.load(Ordering::SeqCst), 3);
    assert!(status.check().is_ok());
}

#[tokio::test]
async fn a_refused_snapshot_is_tried_once_and_reported() {
    let status = NetworkStatus::default();
    assert!(status.check().is_err());
    let attempts = AtomicU32::new(0);
    retry_load(&status, Duration::ZERO, || async {
        attempts.fetch_add(1, Ordering::SeqCst);
        Err(LoadError::Refused(vec![Problem {
            failed: "Stop hub has no position".into(),
            why: "A stop needs a position".into(),
            how_to_fix: "Add it to the relation".into(),
        }]))
    })
    .await;
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    assert!(status.check().unwrap_err().contains("Stop hub"));
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_load_past_its_time_limit_changes_nothing_and_can_be_retried(pool: PgPool) {
    let file = bytes(&mini_snapshot());
    let mut holder = pool.acquire().await.unwrap();
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(LOCK_KEY)
        .execute(&mut *holder)
        .await
        .unwrap();

    let result = load_with_limit(&pool, &file, Duration::from_secs(1)).await;
    assert!(matches!(result, Err(LoadError::Database(_))), "{result:?}");
    assert_eq!(
        count(&pool, "SELECT count(*) FROM network_snapshot").await,
        0
    );

    sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(LOCK_KEY)
        .execute(&mut *holder)
        .await
        .unwrap();
    assert_eq!(load(&pool, &file).await.unwrap(), LoadOutcome::Loaded);
}

/// 001b: with the data store stuck, trips answer 503 and never a trip list; after recovery they
/// carry the arrival fields again (001 NET-026).
#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_stuck_trip_read_answers_unavailable_and_recovers_with_arrivals(pool: PgPool) {
    load(&pool, &bytes(&mini_snapshot())).await.unwrap();
    let api = Api::new(state(pool.clone()));
    let mut blocker = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE stop_times IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *blocker)
        .await
        .unwrap();
    let reply = api.get("/api/v1/trips?line=S1&date=2026-11-10", &[]).await;
    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(reply.json["error"], "database_unavailable");
    assert!(reply.json.get("trips").is_none());

    blocker.rollback().await.unwrap();
    let reply = api.get("/api/v1/trips?line=S1&date=2026-11-10", &[]).await;
    assert_eq!(reply.status, StatusCode::OK);
    // Same format as expected_*: chrono writes a zero offset as `Z` (NET-034).
    let first = &reply.json["trips"][0]["stop_times"][0];
    assert_eq!(first["arrival_local"], first["expected_local"]);
    assert_eq!(first["arrival_at"], first["expected_at"]);
    assert_eq!(first["arrival_at"], "2026-11-10T08:00:00Z");
}
