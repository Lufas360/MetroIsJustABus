//! 012 T031 and T032: ticketing and occupancy stay independent, and an occupancy failure stops
//! nothing else (quickstart 13 and 16; OCC-016, OCC-017; SC-004, SC-005; research R14).

use crate::common;

use std::time::Duration;

use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use common::{
    Api, bearer, ensure_bus, insert_account, insert_ticket, linked_validator,
    live::{
        occupancy::*,
        run::{ACTIVE, send_position, stop},
        *,
    },
    passenger, state, token_for, validate,
};
use contracts::{auth::Role, telemetry::StopEventKind};
use core_api::occupancy::consumer::handle_count;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

/// The tables 012 may write (research R14).
const OCCUPANCY_TABLES: [&str; 6] = [
    "passenger_counts",
    "trip_occupancy",
    "bus_capacity_changes",
    "telemetry_inbox",
    "telemetry_anomalies",
    "audit_log",
];

const LIMIT: Duration = Duration::from_secs(2);

fn t(text: &str) -> DateTime<Utc> {
    at(&format!("2026-11-16T{text}Z"))
}

/// A digest of every row of every table, by table name.
async fn digests(pool: &PgPool) -> Vec<(String, String)> {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_name::text FROM information_schema.tables
         WHERE table_schema = 'public' AND table_type = 'BASE TABLE' ORDER BY 1",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    let mut all = Vec::new();
    for table in tables {
        let digest: String = sqlx::query_scalar(&format!(
            "SELECT md5(coalesce(string_agg(t::text, '|' ORDER BY t::text), '')) FROM \"{table}\" t"
        ))
        .fetch_one(pool)
        .await
        .unwrap();
        all.push((table, digest));
    }
    all
}

/// Holds `LOCK TABLE passenger_counts IN ACCESS EXCLUSIVE MODE` until the returned transaction
/// ends, so the count handler cannot finish.
async fn lock_counts(pool: &PgPool) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let mut locker = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE passenger_counts IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *locker)
        .await
        .unwrap();
    locker
}

#[sqlx::test]
async fn a_blocked_count_table_stops_neither_live_tracking_nor_browsing(pool: PgPool) {
    load_network(&pool).await;
    let api = Api::new(state(pool.clone()));
    let locker = lock_counts(&pool).await;

    let count = count_bytes(passenger_count(
        "bus-01",
        S1_TRIP,
        "hub",
        5,
        0,
        t("08:05:00"),
        3,
    ));
    let blocked = tokio::time::timeout(LIMIT, handle_count(&pool, ACTIVE, &count)).await;
    assert!(blocked.is_err(), "the count handler finished: {blocked:?}");

    let now = t("08:06:00");
    tokio::time::timeout(
        LIMIT,
        send_position(&pool, "bus-01", 1, Some(S1_TRIP), t("08:00:30"), now),
    )
    .await
    .expect("004's position handler completes");
    tokio::time::timeout(
        LIMIT,
        stop(
            &pool,
            "bus-01",
            2,
            S1_TRIP,
            "s1-a",
            StopEventKind::Departure,
            t("08:01:00"),
            now,
        ),
    )
    .await
    .expect("004's stop handler completes");
    for path in ["/api/v1/lines", "/api/v1/vehicles", "/api/v1/live/trips"] {
        let reply = tokio::time::timeout(LIMIT, api.get(path, &[]))
            .await
            .unwrap_or_else(|_| panic!("{path} answered within 2 s"));
        assert_eq!(reply.status, StatusCode::OK, "{path}");
    }
    let trips = api.get("/api/v1/live/trips", &[]).await.json;
    assert_eq!(trips[0]["dated_trip_id"], json!(S1_TRIP));

    // Once the table is free again, the unacknowledged count is redelivered and applies.
    locker.rollback().await.unwrap();
    assert_eq!(
        handle_count(&pool, ACTIVE, &count).await.unwrap(),
        core_api::live::consumer::Outcome::Applied
    );
    assert_eq!(
        summary(&pool, S1_TRIP, "bus-01").await.unwrap().raw_count,
        5
    );
}

#[sqlx::test]
async fn occupancy_writes_only_its_own_tables(pool: PgPool) {
    load_network(&pool).await;
    ensure_bus(&pool, "bus-01").await;
    let admin = insert_account(&pool, "admin@example.com", Role::Admin, "a long password").await;
    let api = Api::new(state(pool.clone()));
    let before = digests(&pool).await;

    // US1: matched, unmatched, duplicate and conflicting counts.
    send_count(&pool, "bus-01", 1, S1_TRIP, "s1-a", 10, 0, t("08:00:40")).await;
    send_count(&pool, "bus-01", 2, S1_TRIP, "nowhere", 1, 0, t("08:02:00")).await;
    send_count(&pool, "bus-01", 2, S1_TRIP, "nowhere", 1, 0, t("08:02:00")).await;
    send_count(&pool, "bus-01", 1, S1_TRIP, "s1-a", 99, 0, t("08:00:40")).await;
    // US5: a capacity change that recomputes the trip.
    let reply = api
        .call(
            "PUT",
            "/api/v1/admin/devices/bus-01/capacity",
            &[("authorization", &bearer(admin, Role::Admin))],
            Some(json!({"capacity": 100, "seated": 40})),
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
    send_count(&pool, "bus-01", 3, S1_TRIP, "hub", 5, 2, t("08:05:00")).await;

    let after = digests(&pool).await;
    assert_eq!(before.len(), after.len());
    let changed: Vec<&str> = before
        .iter()
        .zip(&after)
        .filter(|(b, a)| b.1 != a.1)
        .map(|(b, _)| b.0.as_str())
        .collect();
    for table in &changed {
        assert!(
            OCCUPANCY_TABLES.contains(table),
            "012 changed {table}, which is not one of its tables"
        );
    }
    // The scenario did write: the comparison is not vacuous.
    for table in [
        "passenger_counts",
        "trip_occupancy",
        "bus_capacity_changes",
        "audit_log",
    ] {
        assert!(changed.contains(&table), "{table} unchanged: {changed:?}");
    }
}

// T032: with 007's validations on `develop` (SC-005, ASM-10).

/// A trip activated by `bus` and counted to `boarded` people, with a validator on that bus.
async fn counted_bus(
    pool: &PgPool,
    bus: &str,
    trip: &str,
    boarded: u32,
    validator: &str,
    key: &str,
) {
    linked_validator(pool, validator, bus, key).await;
    send_position(pool, bus, 1, Some(trip), t("08:00:30"), t("08:01:00")).await;
    send_count(pool, bus, 2, trip, "hub", boarded, 0, t("08:05:00")).await;
}

#[sqlx::test]
async fn a_full_or_overfull_bus_accepts_valid_tickets_and_validations_never_touch_occupancy(
    pool: PgPool,
) {
    load_network(&pool).await;
    counted_bus(
        &pool,
        "bus-01",
        S1_TRIP,
        120,
        "validator-01",
        "validator-key-1",
    )
    .await;
    counted_bus(
        &pool,
        "bus-02",
        S1_TRIP_2,
        140,
        "validator-02",
        "validator-key-2",
    )
    .await;
    let api = Api::new(state(pool.clone()));
    let levels = api.get("/api/v1/live/trips", &[]).await.json;
    assert_eq!(levels[0]["occupancy_level"], json!("full"));
    assert_eq!(levels[1]["occupancy_level"], json!("full"));
    let (account, _) = passenger(&pool, "rider@example.com").await;

    // The full bus and the one above capacity both accept a valid ticket.
    for key in ["validator-key-1", "validator-key-2"] {
        let ticket = insert_ticket(&pool, account).await;
        let reply = validate(&api, key, Uuid::new_v4(), &token_for(&ticket)).await;
        assert_eq!(reply.status, StatusCode::OK, "{key}: {}", reply.json);
        assert_eq!(reply.json["result"], json!("accepted"), "{key}");
    }

    // Twenty more validations on the full bus change no occupancy value or count.
    let before = (occupancy_dump(&pool).await, stored_counts(&pool).await);
    for _ in 0..20 {
        let ticket = insert_ticket(&pool, account).await;
        let reply = validate(&api, "validator-key-1", Uuid::new_v4(), &token_for(&ticket)).await;
        assert_eq!(reply.json["result"], json!("accepted"));
    }
    assert_eq!(
        common::count(&pool, "SELECT count(*) FROM validations").await,
        22
    );
    assert_eq!(
        (occupancy_dump(&pool).await, stored_counts(&pool).await),
        before
    );
}

#[sqlx::test]
async fn a_blocked_count_table_does_not_hold_back_validation(pool: PgPool) {
    load_network(&pool).await;
    counted_bus(
        &pool,
        "bus-01",
        S1_TRIP,
        120,
        "validator-01",
        "validator-key-1",
    )
    .await;
    let api = Api::new(state(pool.clone()));
    let (account, _) = passenger(&pool, "rider@example.com").await;
    let ticket = insert_ticket(&pool, account).await;
    let locker = lock_counts(&pool).await;
    let reply = tokio::time::timeout(
        LIMIT,
        validate(&api, "validator-key-1", Uuid::new_v4(), &token_for(&ticket)),
    )
    .await
    .expect("the validation is decided within 2 s");
    assert_eq!(reply.json["result"], json!("accepted"), "{}", reply.json);
    locker.rollback().await.unwrap();
}
