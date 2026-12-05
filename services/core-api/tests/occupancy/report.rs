//! 012 T035: the fare-evasion indicator, boardings against validated journeys per trip
//! (quickstart 17, OCC-018, SC-008, research R12). 007's validations are on `develop`, so the
//! route is served. Validations are seeded directly with known times, as 007 stores them.

use crate::common;

use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use common::{
    Api, bearer, count, insert_account, insert_key, insert_ticket, linked_validator,
    live::{occupancy::*, run::stop, *},
    network::assert_contract,
    passenger, state,
};
use contracts::{api::OccupancyReport, auth::Role, telemetry::StopEventKind};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

fn t(text: &str) -> DateTime<Utc> {
    at(&format!("2026-11-16T{text}Z"))
}

const REPORT: &str = "/api/v1/admin/occupancy/report";

/// Inserts one 007 validation of `kind` on `bus` at `occurred_at`; returns its id.
async fn insert_validation(
    pool: &PgPool,
    bus: &str,
    kind: &str,
    occurred_at: DateTime<Utc>,
    of: Option<i64>,
) -> i64 {
    let validator = format!("validator-of-{bus}");
    let (account, _) = passenger(pool, &format!("{}@example.com", Uuid::new_v4())).await;
    let ticket = insert_ticket(pool, account).await;
    let (outcome, reason, ticket_id, valid_until) = if kind == "rejected" {
        ("rejected", Some("invalid"), None, None)
    } else {
        (
            "accepted",
            None,
            Some(ticket.id),
            Some(occurred_at + chrono::Duration::hours(1)),
        )
    };
    sqlx::query_scalar(
        "INSERT INTO validations
             (idempotency_key, validator_id, bus_id, token_fingerprint, ticket_id, kind, outcome,
              reason, of_validation_id, occurred_at, valid_until)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
         RETURNING id",
    )
    .bind(Uuid::new_v4())
    .bind(validator)
    .bind(bus)
    .bind(vec![7u8; 32])
    .bind(ticket_id)
    .bind(kind)
    .bind(outcome)
    .bind(reason)
    .bind(of)
    .bind(occurred_at)
    .bind(valid_until)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Two trips on Monday. bus-01 runs S1_TRIP from 08:00:00 to 08:10:00 (stop events and counts,
/// 15 boarded) and S1_TRIP_2 from 09:00 to 09:05 (8 boarded); bus-02 counts 4 on S1_TRIP_2 at
/// 09:02. Validations of every kind, some outside every window.
async fn seed(pool: &PgPool) {
    load_network(pool).await;
    linked_validator(pool, "validator-of-bus-01", "bus-01", "validator-key-1").await;
    linked_validator(pool, "validator-of-bus-02", "bus-02", "validator-key-2").await;
    let now = t("09:30:00");
    stop(
        pool,
        "bus-01",
        1,
        S1_TRIP,
        "s1-a",
        StopEventKind::Departure,
        t("08:00:00"),
        now,
    )
    .await;
    send_count(pool, "bus-01", 2, S1_TRIP, "s1-a", 10, 0, t("08:00:00")).await;
    send_count(pool, "bus-01", 3, S1_TRIP, "hub", 5, 3, t("08:05:00")).await;
    stop(
        pool,
        "bus-01",
        4,
        S1_TRIP,
        "s1-b",
        StopEventKind::Arrival,
        t("08:10:00"),
        now,
    )
    .await;
    send_count(pool, "bus-01", 5, S1_TRIP_2, "s1-a", 7, 0, t("09:00:00")).await;
    send_count(pool, "bus-01", 6, S1_TRIP_2, "hub", 1, 0, t("09:05:00")).await;
    send_count(pool, "bus-02", 1, S1_TRIP_2, "hub", 4, 0, t("09:02:00")).await;
    // An unmatched count is not a boarding of any trip.
    send_count(
        pool,
        "bus-02",
        2,
        S1_TRIP_2,
        "nowhere",
        50,
        0,
        t("09:03:00"),
    )
    .await;

    // bus-01: three journeys on S1_TRIP (both edges and the middle), one on S1_TRIP_2, two outside.
    insert_validation(pool, "bus-01", "first", t("08:00:00"), None).await;
    let first = insert_validation(pool, "bus-01", "first", t("08:05:00"), None).await;
    insert_validation(pool, "bus-01", "transfer", t("08:10:00"), None).await;
    insert_validation(pool, "bus-01", "rescan", t("08:05:30"), Some(first)).await;
    insert_validation(pool, "bus-01", "rejected", t("08:06:00"), None).await;
    insert_validation(pool, "bus-01", "first", t("09:03:00"), None).await;
    insert_validation(pool, "bus-01", "first", t("08:30:00"), None).await;
    insert_validation(pool, "bus-01", "first", t("07:00:00"), None).await;
    // bus-02: one journey on its one-instant window, one outside.
    insert_validation(pool, "bus-02", "first", t("09:02:00"), None).await;
    insert_validation(pool, "bus-02", "first", t("09:30:00"), None).await;
}

async fn operator(pool: &PgPool) -> (Api, String) {
    let id = insert_account(pool, "op@example.com", Role::Operator, "a long password").await;
    (Api::new(state(pool.clone())), bearer(id, Role::Operator))
}

async fn history_dump(pool: &PgPool) -> (Vec<String>, Vec<String>) {
    let validations: Vec<String> =
        sqlx::query_scalar("SELECT to_jsonb(v)::text FROM validations v ORDER BY id")
            .fetch_all(pool)
            .await
            .unwrap();
    let counts: Vec<String> =
        sqlx::query_scalar("SELECT to_jsonb(c)::text FROM passenger_counts c ORDER BY event_id")
            .fetch_all(pool)
            .await
            .unwrap();
    (validations, counts)
}

fn expected(line: Value) -> Value {
    json!({
        "service_date": MONDAY, "line_id": line,
        "trips": [
            {"dated_trip_id": S1_TRIP, "line_id": "S1", "boardings": 15,
             "validated_journeys": 3, "difference": 12},
            {"dated_trip_id": S1_TRIP_2, "line_id": "S1", "boardings": 12,
             "validated_journeys": 2, "difference": 10}
        ],
        "unattributed": [
            {"bus_id": "bus-01", "validations": 2},
            {"bus_id": "bus-02", "validations": 1}
        ]
    })
}

#[sqlx::test]
async fn the_report_compares_boardings_with_attributed_journeys(pool: PgPool) {
    seed(&pool).await;
    let (api, token) = operator(&pool).await;
    let before = history_dump(&pool).await;
    for _ in 0..2 {
        let reply = api
            .get(
                &format!("{REPORT}?date={MONDAY}"),
                &[("authorization", &token)],
            )
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
        assert_contract::<OccupancyReport>(&reply.json);
        assert_eq!(reply.json, expected(Value::Null));
    }
    // Reading changes neither counts nor validations (SC-008).
    assert_eq!(history_dump(&pool).await, before);
    assert_eq!(count(&pool, "SELECT count(*) FROM validations").await, 10);
}

#[sqlx::test]
async fn the_report_can_be_limited_to_one_line(pool: PgPool) {
    seed(&pool).await;
    let (api, token) = operator(&pool).await;
    let reply = api
        .get(
            &format!("{REPORT}?date={MONDAY}&line=S1"),
            &[("authorization", &token)],
        )
        .await;
    assert_eq!(reply.json, expected(json!("S1")));
    let reply = api
        .get(
            &format!("{REPORT}?date={MONDAY}&line=S2"),
            &[("authorization", &token)],
        )
        .await;
    assert_eq!(
        reply.json,
        json!({"service_date": MONDAY, "line_id": "S2", "trips": [], "unattributed": []})
    );
    // Another day has no trips.
    let reply = api
        .get(
            &format!("{REPORT}?date=2026-11-17"),
            &[("authorization", &token)],
        )
        .await;
    assert_eq!(
        (
            reply.json["trips"].clone(),
            reply.json["unattributed"].clone()
        ),
        (json!([]), json!([]))
    );
}

#[sqlx::test]
async fn a_missing_or_malformed_date_is_an_invalid_request(pool: PgPool) {
    let (api, token) = operator(&pool).await;
    for query in [
        "",
        "?date=",
        "?date=2026-13-01",
        "?date=16-11-2026",
        "?line=S1",
    ] {
        let reply = api
            .get(&format!("{REPORT}{query}"), &[("authorization", &token)])
            .await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{query}");
        assert_eq!(reply.json["error"], json!("invalid_request"), "{query}");
    }
}

#[sqlx::test]
async fn only_staff_read_the_report(pool: PgPool) {
    seed(&pool).await;
    let passenger_id =
        insert_account(&pool, "p@example.com", Role::Passenger, "a long password").await;
    let admin = insert_account(&pool, "a@example.com", Role::Admin, "a long password").await;
    common::ensure_bus(&pool, "bus-09").await;
    insert_key(
        &pool,
        "bus-09",
        "mk_test-bus-key-0000000000000000000000000000",
    )
    .await;
    let (api, operator) = operator(&pool).await;
    let path = format!("{REPORT}?date={MONDAY}");
    let as_passenger = bearer(passenger_id, Role::Passenger);
    for (headers, expected) in [
        (vec![], StatusCode::UNAUTHORIZED),
        (
            vec![("authorization", as_passenger.as_str())],
            StatusCode::FORBIDDEN,
        ),
        (
            vec![(
                "x-device-key",
                "mk_test-bus-key-0000000000000000000000000000",
            )],
            StatusCode::FORBIDDEN,
        ),
        (
            vec![("x-device-key", "validator-key-1")],
            StatusCode::FORBIDDEN,
        ),
    ] {
        let reply = api.get(&path, &headers).await;
        assert_eq!(reply.status, expected, "{headers:?}");
        assert!(reply.json.get("trips").is_none());
    }
    for token in [&operator, &bearer(admin, Role::Admin)] {
        let reply = api.get(&path, &[("authorization", token)]).await;
        assert_eq!(reply.status, StatusCode::OK);
    }
}
