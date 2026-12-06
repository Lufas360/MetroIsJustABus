//! 012 T024: the passenger route shows a coarse level and nothing more (quickstart 1 and 14;
//! OCC-008, OCC-009; SC-001, SC-003).

use crate::common;

use axum::http::StatusCode;
use chrono::{DateTime, Duration, Utc};
use common::{
    Api,
    live::{occupancy::*, run::send_position, *},
    network::assert_contract,
    state,
};
use contracts::api::TripOccupancy;
use serde_json::{Value, json};
use sqlx::PgPool;

/// Keys no passenger-facing body may contain (OCC-009).
const FORBIDDEN: [&str; 6] = [
    "raw_count",
    "capacity",
    "seated",
    "out_of_range",
    "flagged",
    "flagged_counts",
];

fn path(trip: &str) -> String {
    format!("/api/v1/trips/{trip}/occupancy")
}

fn t(text: &str) -> DateTime<Utc> {
    at(&format!("2026-11-16T{text}Z"))
}

/// Reads the route anonymously; checks the status, the contract shape and the forbidden keys.
async fn read(api: &Api, trip: &str, expected: StatusCode) -> Value {
    let reply = api.get(&path(trip), &[]).await;
    assert_eq!(reply.status, expected, "{trip}: {}", reply.json);
    let text = reply.json.to_string();
    for key in FORBIDDEN {
        assert!(!text.contains(&format!("\"{key}\"")), "{key} in {text}");
    }
    if expected == StatusCode::OK {
        assert_contract::<TripOccupancy>(&reply.json);
    }
    reply.json
}

async fn activate(pool: &PgPool, vehicle: &str, trip: &str, when: DateTime<Utc>) {
    send_position(
        pool,
        vehicle,
        1,
        Some(trip),
        when,
        when + Duration::seconds(30),
    )
    .await;
}

/// Sends counts with these deltas one after the other and returns the level after each.
async fn levels_after(
    pool: &PgPool,
    api: &Api,
    vehicle: &str,
    trip: &str,
    deltas: &[(u32, u32)],
) -> Vec<Value> {
    let mut levels = Vec::new();
    for (index, (boarded, alighted)) in deltas.iter().enumerate() {
        let sequence = u64::try_from(index).unwrap() + 2;
        let when = t("08:01:00") + Duration::seconds(i64::try_from(index).unwrap());
        send_count(
            pool, vehicle, sequence, trip, "hub", *boarded, *alighted, when,
        )
        .await;
        let body = read(api, trip, StatusCode::OK).await;
        assert_eq!(
            body["as_of"],
            json!(when.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
        );
        levels.push(body["level"].clone());
    }
    levels
}

#[sqlx::test]
async fn the_level_crosses_each_threshold_at_the_default_capacity(pool: PgPool) {
    load_network(&pool).await;
    activate(&pool, "bus-01", S1_TRIP, t("08:00:30")).await;
    let api = Api::new(state(pool.clone()));
    // Raw after each: 54, 55, 108, 109, 136, 140, then -3.
    let levels = levels_after(
        &pool,
        &api,
        "bus-01",
        S1_TRIP,
        &[(54, 0), (1, 0), (53, 0), (1, 0), (27, 0), (4, 0), (0, 143)],
    )
    .await;
    assert_eq!(
        levels,
        ["low", "medium", "medium", "full", "full", "full", "low"].map(|l| json!(l))
    );
}

#[sqlx::test]
async fn the_level_uses_the_capacity_of_the_bus(pool: PgPool) {
    load_network(&pool).await;
    insert_capacity(&pool, "bus-02", 100, 40, t("07:00:00")).await;
    activate(&pool, "bus-02", S1_TRIP, t("08:00:30")).await;
    let api = Api::new(state(pool.clone()));
    // Raw after each: 39, 40, 80, 81.
    let levels = levels_after(
        &pool,
        &api,
        "bus-02",
        S1_TRIP,
        &[(39, 0), (1, 0), (40, 0), (1, 0)],
    )
    .await;
    assert_eq!(
        levels,
        ["low", "medium", "medium", "full"].map(|l| json!(l))
    );
}

#[sqlx::test]
async fn unknown_occupancy_and_inactive_trips_show_no_level(pool: PgPool) {
    load_network(&pool).await;
    activate(&pool, "bus-01", S1_TRIP, t("08:00:30")).await;
    // S1_TRIP_2 has counts but never became active: still no level.
    send_count(&pool, "bus-02", 2, S1_TRIP_2, "s1-a", 30, 0, t("08:58:00")).await;
    let api = Api::new(state(pool.clone()));
    assert_eq!(
        read(&api, S1_TRIP, StatusCode::OK).await,
        json!({"dated_trip_id": S1_TRIP, "active": true, "level": null, "as_of": null})
    );
    for trip in [S1_TRIP_2, "S9-out.wd.1@2026-11-16"] {
        assert_eq!(
            read(&api, trip, StatusCode::OK).await,
            json!({"dated_trip_id": trip, "active": false, "level": null, "as_of": null})
        );
    }
}

#[sqlx::test]
async fn a_malformed_id_is_not_found(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    for trip in [
        "not-a-trip",
        "S1-out.wd.1@2026-1-16",
        "S1-out.wd.1",
        "@2026-11-16",
    ] {
        let body = read(&api, trip, StatusCode::NOT_FOUND).await;
        assert_eq!(body["error"], json!("not_found"), "{trip}");
    }
}

#[sqlx::test]
async fn with_the_database_gone_the_route_answers_503_and_invents_no_level(pool: PgPool) {
    load_network(&pool).await;
    activate(&pool, "bus-01", S1_TRIP, t("08:00:30")).await;
    send_count(&pool, "bus-01", 2, S1_TRIP, "hub", 30, 0, t("08:05:00")).await;
    let api = Api::new(state(pool.clone()));
    pool.close().await;
    let reply = api.get(&path(S1_TRIP), &[]).await;
    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(reply.json["error"], json!("occupancy_unavailable"));
    assert!(reply.json.get("level").is_none());
    assert_eq!(
        reply
            .headers
            .get("retry-after")
            .map(|v| v.to_str().unwrap()),
        Some("3")
    );
}
