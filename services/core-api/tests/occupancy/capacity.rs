//! 012 T029: per-bus capacity with history, used per trip from its first count, changed only by
//! administrators and audited (quickstart 8 and 9; OCC-012..OCC-014; SC-006; research R5, R10,
//! R11).

use crate::common;

use std::sync::Arc;

use axum::http::StatusCode;
use chrono::{DateTime, Duration, Utc};
use common::{
    Api, FailingSink, audit_rows_of, bearer, count, ensure_bus, insert_account, insert_device,
    live::{occupancy::*, *},
    network::assert_contract,
    state,
};
use contracts::{
    api::BusCapacity,
    auth::{DeviceType, Role},
};
use core_api::occupancy::store;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

fn path(device: &str) -> String {
    format!("/api/v1/admin/devices/{device}/capacity")
}

struct Admin {
    api: Api,
    token: String,
    id: Uuid,
}

async fn admin(pool: &PgPool) -> Admin {
    let id = insert_account(pool, "admin@example.com", Role::Admin, "a long password").await;
    Admin {
        api: Api::new(state(pool.clone())),
        token: bearer(id, Role::Admin),
        id,
    }
}

impl Admin {
    async fn get(&self, device: &str) -> (StatusCode, Value) {
        let reply = self
            .api
            .get(&path(device), &[("authorization", &self.token)])
            .await;
        (reply.status, reply.json)
    }

    async fn put(&self, device: &str, body: Value) -> (StatusCode, Value) {
        let reply = self
            .api
            .call(
                "PUT",
                &path(device),
                &[("authorization", &self.token)],
                Some(body),
            )
            .await;
        (reply.status, reply.json)
    }
}

fn values(capacity: i32, seated: i32) -> Value {
    json!({"capacity": capacity, "seated": seated})
}

async fn changes(pool: &PgPool) -> i64 {
    count(pool, "SELECT count(*) FROM bus_capacity_changes").await
}

/// `(capacity, seated)` stored for a trip and bus.
async fn used(pool: &PgPool, trip: &str, vehicle: &str) -> (i32, i32) {
    let stored = summary(pool, trip, vehicle).await.unwrap();
    (stored.capacity, stored.seated)
}

/// A count of `vehicle` on `trip` recorded at `recorded_at` (the trip's date does not matter to
/// matching, only its id).
async fn count_at(pool: &PgPool, vehicle: &str, sequence: u64, trip: &str, at: DateTime<Utc>) {
    send_count(pool, vehicle, sequence, trip, "hub", 1, 0, at).await;
}

#[sqlx::test]
async fn a_bus_without_a_change_reads_the_default(pool: PgPool) {
    ensure_bus(&pool, "bus-01").await;
    let admin = admin(&pool).await;
    let (status, body) = admin.get("bus-01").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_contract::<BusCapacity>(&body);
    assert_eq!(
        body,
        json!({"device_id": "bus-01", "capacity": 136, "seated": 54, "default": true, "changes": []})
    );
}

#[sqlx::test]
async fn a_change_applies_to_trips_whose_first_count_is_at_or_after_it(pool: PgPool) {
    load_network(&pool).await;
    ensure_bus(&pool, "bus-01").await;
    let admin = admin(&pool).await;
    // First counts: one well before the change, one with the bus clock 30 s ahead.
    count_at(&pool, "bus-01", 1, S1_TRIP, Utc::now() - Duration::hours(1)).await;
    count_at(
        &pool,
        "bus-01",
        2,
        S1_TRIP_2,
        Utc::now() + Duration::seconds(30),
    )
    .await;
    assert_eq!(used(&pool, S1_TRIP_2, "bus-01").await, (136, 54));
    let before = occupancy_dump(&pool).await;

    let (status, body) = admin.put("bus-01", values(100, 40)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_contract::<BusCapacity>(&body);
    assert_eq!(
        (&body["capacity"], &body["seated"], &body["default"]),
        (&json!(100), &json!(40), &json!(false))
    );
    assert_eq!(
        body["changes"][0]["changed_by"],
        json!(admin.id.to_string())
    );

    // The trip counted before keeps 136; the one "after" is recomputed by the change itself.
    assert_eq!(used(&pool, S1_TRIP, "bus-01").await, (136, 54));
    assert_eq!(used(&pool, S1_TRIP_2, "bus-01").await, (100, 40));
    assert_eq!(occupancy_dump(&pool).await[0], before[0]);
    // A trip whose first count comes later uses the new values.
    let later = format!("S1-in.wd.3@{MONDAY}");
    count_at(
        &pool,
        "bus-01",
        3,
        &later,
        Utc::now() + Duration::seconds(60),
    )
    .await;
    assert_eq!(used(&pool, &later, "bus-01").await, (100, 40));
}

#[sqlx::test]
async fn a_late_first_count_takes_the_capacity_of_its_own_time(pool: PgPool) {
    load_network(&pool).await;
    let change = at("2026-11-16T08:00:00Z");
    insert_capacity(&pool, "bus-01", 100, 40, change).await;
    count_at(&pool, "bus-01", 2, S1_TRIP, change + Duration::minutes(10)).await;
    assert_eq!(used(&pool, S1_TRIP, "bus-01").await, (100, 40));
    // Recorded before the change and before the trip's first count: it becomes the first.
    count_at(&pool, "bus-01", 1, S1_TRIP, change - Duration::minutes(10)).await;
    assert_eq!(used(&pool, S1_TRIP, "bus-01").await, (136, 54));
    assert_eq!(
        summary(&pool, S1_TRIP, "bus-01")
            .await
            .unwrap()
            .first_recorded_at,
        change - Duration::minutes(10)
    );
}

#[sqlx::test]
async fn invalid_values_unknown_devices_and_validators_change_nothing(pool: PgPool) {
    ensure_bus(&pool, "bus-01").await;
    insert_device(&pool, "validator-01", DeviceType::Validator).await;
    let admin = admin(&pool).await;
    for body in [
        values(0, 0),
        values(100, -1),
        values(100, 101),
        json!({"capacity": 100}),
        json!({"seated": 40}),
        json!({"capacity": 100.5, "seated": 40}),
        json!({"capacity": "100", "seated": 40}),
    ] {
        let (status, reply) = admin.put("bus-01", body.clone()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(reply["error"], json!("invalid_request"), "{body}");
    }
    for device in ["validator-01", "bus-99"] {
        let (status, reply) = admin.put(device, values(100, 40)).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{device}");
        assert_eq!(reply["error"], json!("not_found"));
        assert_eq!(admin.get(device).await.0, StatusCode::NOT_FOUND, "{device}");
    }
    assert_eq!(changes(&pool).await, 0);
    assert_eq!(audit_rows_of(&pool, "bus_capacity_changed").await.len(), 0);
}

#[sqlx::test]
async fn a_disabled_bus_is_read_and_changed_like_any_other(pool: PgPool) {
    load_network(&pool).await;
    ensure_bus(&pool, "bus-01").await;
    count_at(&pool, "bus-01", 1, S1_TRIP, Utc::now() - Duration::hours(1)).await;
    sqlx::query("UPDATE devices SET disabled_at = now() WHERE id = 'bus-01'")
        .execute(&pool)
        .await
        .unwrap();
    let before = (stored_counts(&pool).await, occupancy_dump(&pool).await);
    let admin = admin(&pool).await;
    assert_eq!(admin.get("bus-01").await.0, StatusCode::OK);
    let (status, body) = admin.put("bus-01", values(90, 30)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(audit_rows_of(&pool, "bus_capacity_changed").await.len(), 1);
    assert_eq!(
        (stored_counts(&pool).await, occupancy_dump(&pool).await),
        before
    );
}

#[sqlx::test]
async fn only_administrators_reach_the_capacity_routes(pool: PgPool) {
    ensure_bus(&pool, "bus-01").await;
    let operator = insert_account(&pool, "op@example.com", Role::Operator, "a long password").await;
    let passenger =
        insert_account(&pool, "p@example.com", Role::Passenger, "a long password").await;
    let api = Api::new(state(pool.clone()));
    let as_operator = bearer(operator, Role::Operator);
    let as_passenger = bearer(passenger, Role::Passenger);
    for method in ["GET", "PUT"] {
        let body = (method == "PUT").then(|| values(100, 40));
        for (headers, expected) in [
            (vec![], StatusCode::UNAUTHORIZED),
            (
                vec![("authorization", as_passenger.as_str())],
                StatusCode::FORBIDDEN,
            ),
            (
                vec![("authorization", as_operator.as_str())],
                StatusCode::FORBIDDEN,
            ),
        ] {
            let reply = api
                .call(method, &path("bus-01"), &headers, body.clone())
                .await;
            assert_eq!(reply.status, expected, "{method} {headers:?}");
        }
    }
    assert_eq!(changes(&pool).await, 0);
}

#[sqlx::test]
async fn each_saved_change_has_one_audit_entry_and_a_repeat_writes_nothing(pool: PgPool) {
    ensure_bus(&pool, "bus-01").await;
    let admin = admin(&pool).await;
    assert_eq!(admin.put("bus-01", values(100, 40)).await.0, StatusCode::OK);
    let (status, body) = admin.put("bus-01", values(100, 40)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["changes"].as_array().unwrap().len(), 1);
    assert_eq!(admin.put("bus-01", values(80, 30)).await.0, StatusCode::OK);
    assert_eq!(changes(&pool).await, 2);
    let rows = audit_rows_of(&pool, "bus_capacity_changed").await;
    let entries: Vec<_> = rows
        .iter()
        .map(|row| {
            (
                row.subject_id.clone(),
                row.before.clone(),
                row.after.clone(),
            )
        })
        .collect();
    let bus = Some("bus-01".to_owned());
    assert_eq!(
        entries,
        [
            (bus.clone(), Some(values(136, 54)), Some(values(100, 40))),
            (bus, Some(values(100, 40)), Some(values(80, 30))),
        ]
    );
    assert!(
        rows.iter()
            .all(|row| row.actor_role.as_deref() == Some("admin"))
    );
    // Newest first, with who changed it.
    let (_, body) = admin.get("bus-01").await;
    assert_eq!(
        (
            &body["capacity"],
            &body["changes"][0]["capacity"],
            &body["changes"][1]["capacity"]
        ),
        (&json!(80), &json!(80), &json!(100))
    );
}

#[sqlx::test]
async fn a_change_whose_audit_entry_cannot_be_stored_fails_closed(pool: PgPool) {
    load_network(&pool).await;
    ensure_bus(&pool, "bus-01").await;
    count_at(
        &pool,
        "bus-01",
        1,
        S1_TRIP,
        Utc::now() + Duration::seconds(30),
    )
    .await;
    let before = occupancy_dump(&pool).await;
    let id = insert_account(&pool, "admin@example.com", Role::Admin, "a long password").await;
    let mut app_state = state(pool.clone());
    app_state.events = Arc::new(FailingSink);
    let api = Api::new(app_state);
    let reply = api
        .call(
            "PUT",
            &path("bus-01"),
            &[("authorization", &bearer(id, Role::Admin))],
            Some(values(100, 40)),
        )
        .await;
    assert_eq!(
        reply.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{}",
        reply.json
    );
    assert_eq!(changes(&pool).await, 0);
    assert_eq!(audit_rows_of(&pool, "bus_capacity_changed").await.len(), 0);
    assert_eq!(occupancy_dump(&pool).await, before);
}

#[sqlx::test]
async fn a_change_and_counts_of_the_same_bus_running_together_agree_with_a_recompute(pool: PgPool) {
    load_network(&pool).await;
    ensure_bus(&pool, "bus-01").await;
    let admin = admin(&pool).await;
    let first = Utc::now() + Duration::seconds(30);
    let mut last = (136, 54);
    for round in 0..8u64 {
        last = if round % 2 == 0 { (100, 40) } else { (90, 30) };
        let offset = Duration::seconds(i64::try_from(round).unwrap());
        let (put, ()) = tokio::join!(
            admin.put("bus-01", values(last.0, last.1)),
            count_at(&pool, "bus-01", round + 1, S1_TRIP, first + offset),
        );
        assert_eq!(put.0, StatusCode::OK, "{}", put.1);
        let stored = summary(&pool, S1_TRIP, "bus-01").await.unwrap();
        // Every change is effective before the trip's first count, so the last one applies.
        assert_eq!((stored.capacity, stored.seated), last, "round {round}");
        assert_eq!(stored.raw_count, i64::try_from(round + 1).unwrap());
    }
    assert_eq!(used(&pool, S1_TRIP, "bus-01").await, last);
}

/// Research R5: of two changes of one bus, the one that commits last is in effect, even when its
/// transaction started first. With `effective_from = now()` (the transaction start) this fails.
#[sqlx::test]
async fn the_change_committed_last_is_in_effect_whatever_its_transaction_start(pool: PgPool) {
    load_network(&pool).await;
    ensure_bus(&pool, "bus-01").await;
    let admin = admin(&pool).await;

    let mut a = pool.begin().await.unwrap();
    // The first statement fixes A's now().
    sqlx::query("SELECT now()").execute(&mut *a).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    assert_eq!(admin.put("bus-01", values(100, 40)).await.0, StatusCode::OK);
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    store::lock_bus_exclusive(&mut a, "bus-01").await.unwrap();
    store::insert_capacity_change(&mut a, "bus-01", 90, 30, admin.id)
        .await
        .unwrap();
    a.commit().await.unwrap();

    let order: Vec<(i32, DateTime<Utc>)> = sqlx::query_as(
        "SELECT capacity, effective_from FROM bus_capacity_changes ORDER BY effective_from",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        order.iter().map(|(c, _)| *c).collect::<Vec<_>>(),
        [100, 90],
        "A's change must be the later one"
    );
    let (_, body) = admin.get("bus-01").await;
    assert_eq!(
        (&body["capacity"], &body["seated"]),
        (&json!(90), &json!(30))
    );
    count_at(
        &pool,
        "bus-01",
        1,
        S1_TRIP,
        Utc::now() + Duration::seconds(5),
    )
    .await;
    assert_eq!(used(&pool, S1_TRIP, "bus-01").await, (90, 30));
}

/// The bounds themselves are valid: capacity 1, no seats, and every place seated (OCC-013).
/// Found by cargo-mutants (T041): the refusal test alone let `<` become `<=`.
#[sqlx::test]
async fn the_smallest_and_fully_seated_values_are_accepted(pool: PgPool) {
    ensure_bus(&pool, "bus-01").await;
    let admin = admin(&pool).await;
    for (capacity, seated) in [(1, 0), (1, 1), (50, 50), (50, 0)] {
        let (status, body) = admin.put("bus-01", values(capacity, seated)).await;
        assert_eq!(status, StatusCode::OK, "{capacity}/{seated}: {body}");
        assert_eq!(
            (&body["capacity"], &body["seated"]),
            (&json!(capacity), &json!(seated))
        );
    }
    assert_eq!(changes(&pool).await, 4);
}
