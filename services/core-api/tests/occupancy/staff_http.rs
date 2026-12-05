//! 012 T021: the staff routes, exact values and anomaly flags (quickstart 6, 7 and 15; OCC-003,
//! OCC-010, OCC-011).

use crate::common;

use axum::http::StatusCode;
use chrono::{DateTime, Duration, Utc};
use common::{
    Api, bearer, insert_account, insert_device, insert_key,
    live::{
        occupancy::*,
        run::{send_position, stop},
        *,
    },
    network::assert_contract,
    state,
};
use contracts::{
    api::{StaffTripHistory, StaffTripOccupancy},
    auth::{DeviceType, Role},
    telemetry::StopEventKind,
};
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};

const ACTIVE_VIEW: &str = "/api/v1/admin/occupancy";
const BUS_KEY: &str = "mk_test-bus-key-0000000000000000000000000000";

fn history(trip: &str) -> String {
    format!("/api/v1/admin/occupancy/trips/{trip}")
}

fn t(text: &str) -> DateTime<Utc> {
    at(&format!("2026-11-16T{text}Z"))
}

/// The trip becomes active with `vehicle` as its current vehicle (004 LIV-019).
async fn names(pool: &PgPool, vehicle: &str, sequence: u64, trip: &str, when: DateTime<Utc>) {
    send_position(
        pool,
        vehicle,
        sequence,
        Some(trip),
        when,
        when + Duration::seconds(30),
    )
    .await;
}

async fn operator(pool: &PgPool) -> (Api, String) {
    let id = insert_account(pool, "op@example.com", Role::Operator, "a long password").await;
    (Api::new(state(pool.clone())), bearer(id, Role::Operator))
}

async fn get(api: &Api, path: &str, token: &str) -> (StatusCode, Value) {
    let reply = api.get(path, &[("authorization", token)]).await;
    (reply.status, reply.json)
}

#[sqlx::test]
async fn the_active_view_shows_exact_values_and_unknown_without_a_count(pool: PgPool) {
    load_network(&pool).await;
    names(&pool, "bus-01", 1, S1_TRIP, t("08:00:30")).await;
    send_count(&pool, "bus-01", 2, S1_TRIP, "hub", 120, 0, t("08:05:00")).await;
    names(&pool, "bus-02", 1, S1_TRIP_2, t("09:00:30")).await;
    let (api, token) = operator(&pool).await;

    let (status, body) = get(&api, ACTIVE_VIEW, &token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_contract::<Vec<StaffTripOccupancy>>(&body);
    assert_eq!(
        body,
        json!([
            {
                "dated_trip_id": S1_TRIP, "line_id": "S1", "vehicle_id": "bus-01",
                "raw_count": 120, "capacity": 136, "seated": 54, "level": "full",
                "out_of_range": false, "flagged_counts": 0,
                "last_recorded_at": "2026-11-16T08:05:00Z"
            },
            {
                "dated_trip_id": S1_TRIP_2, "line_id": "S1", "vehicle_id": "bus-02",
                "raw_count": null, "capacity": null, "seated": null, "level": null,
                "out_of_range": false, "flagged_counts": 0, "last_recorded_at": null
            }
        ])
    );
}

#[sqlx::test]
async fn counts_out_of_range_are_flagged_and_stay_counted_when_back_in_range(pool: PgPool) {
    load_network(&pool).await;
    names(&pool, "bus-01", 1, S1_TRIP, t("08:00:30")).await;
    let (api, token) = operator(&pool).await;
    let current = |body: Value| {
        let item = &body[0];
        (
            item["raw_count"].clone(),
            item["level"].clone(),
            item["out_of_range"].clone(),
            item["flagged_counts"].clone(),
        )
    };

    send_count(&pool, "bus-01", 2, S1_TRIP, "s1-a", 0, 2, t("08:01:00")).await;
    let (_, body) = get(&api, ACTIVE_VIEW, &token).await;
    assert_eq!(
        current(body),
        (json!(-2), json!("low"), json!(true), json!(1))
    );

    send_count(&pool, "bus-01", 3, S1_TRIP, "hub", 5, 0, t("08:05:00")).await;
    let (_, body) = get(&api, ACTIVE_VIEW, &token).await;
    assert_eq!(
        current(body),
        (json!(3), json!("low"), json!(false), json!(1))
    );

    // 140 on 136: flagged and full.
    send_count(&pool, "bus-01", 4, S1_TRIP, "hub", 137, 0, t("08:06:00")).await;
    let (_, body) = get(&api, ACTIVE_VIEW, &token).await;
    assert_eq!(
        current(body),
        (json!(140), json!("full"), json!(true), json!(2))
    );
}

#[sqlx::test]
async fn an_ended_trip_leaves_the_active_view_and_keeps_its_full_history(pool: PgPool) {
    load_network(&pool).await;
    names(&pool, "bus-01", 1, S1_TRIP, t("08:00:10")).await;
    send_count(&pool, "bus-01", 2, S1_TRIP, "s1-a", 10, 0, t("08:00:40")).await;
    send_count(&pool, "bus-01", 3, S1_TRIP, "hub", 5, 3, t("08:05:00")).await;
    send_count(&pool, "bus-01", 4, S1_TRIP, "nowhere", 1, 0, t("08:07:00")).await;
    stop(
        &pool,
        "bus-01",
        5,
        S1_TRIP,
        "s1-b",
        StopEventKind::Arrival,
        t("08:11:00"),
        t("08:11:30"),
    )
    .await;
    send_count(&pool, "bus-01", 6, S1_TRIP, "s1-b", 0, 4, t("08:11:10")).await;
    let (api, token) = operator(&pool).await;

    let (status, body) = get(&api, ACTIVE_VIEW, &token).await;
    assert_eq!((status, body), (StatusCode::OK, json!([])));

    let (status, body) = get(&api, &history(S1_TRIP), &token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_contract::<StaffTripHistory>(&body);
    assert_eq!(
        body,
        json!({
            "dated_trip_id": S1_TRIP, "active": false, "current_vehicle_id": "bus-01",
            "buses": [{
                "vehicle_id": "bus-01", "capacity": 136, "seated": 54,
                "first_recorded_at": "2026-11-16T08:00:40Z", "raw_count": 8, "level": "low",
                "out_of_range": false, "flagged_counts": 0,
                "counts": [
                    {"stop_id": "s1-a", "boarded": 10, "alighted": 0, "count_after": 10,
                     "flagged": false, "recorded_at": "2026-11-16T08:00:40Z", "sequence": 2},
                    {"stop_id": "hub", "boarded": 5, "alighted": 3, "count_after": 12,
                     "flagged": false, "recorded_at": "2026-11-16T08:05:00Z", "sequence": 3},
                    {"stop_id": "s1-b", "boarded": 0, "alighted": 4, "count_after": 8,
                     "flagged": false, "recorded_at": "2026-11-16T08:11:10Z", "sequence": 6}
                ]
            }],
            "unmatched": [{
                "vehicle_id": "bus-01", "stop_id": "nowhere", "boarded": 1, "alighted": 0,
                "recorded_at": "2026-11-16T08:07:00Z", "sequence": 4, "reason": "unknown_stop"
            }]
        })
    );
}

#[sqlx::test]
async fn the_history_flags_each_count_in_recorded_order(pool: PgPool) {
    load_network(&pool).await;
    // Delivered out of order; recorded order is -2 (flagged), then 3.
    send_count(&pool, "bus-01", 3, S1_TRIP, "hub", 5, 0, t("08:05:00")).await;
    send_count(&pool, "bus-01", 2, S1_TRIP, "s1-a", 0, 2, t("08:01:00")).await;
    let (api, token) = operator(&pool).await;
    let (status, body) = get(&api, &history(S1_TRIP), &token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // Counted before the trip was ever active: no current vehicle.
    assert_eq!(body["active"], json!(false));
    assert_eq!(body["current_vehicle_id"], Value::Null);
    let counts: Vec<_> = body["buses"][0]["counts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["count_after"].clone(), c["flagged"].clone()))
        .collect();
    assert_eq!(counts, [(json!(-2), json!(true)), (json!(3), json!(false))]);
    assert_eq!(body["buses"][0]["flagged_counts"], json!(1));
}

#[sqlx::test]
async fn an_id_with_no_count_is_not_found(pool: PgPool) {
    load_network(&pool).await;
    names(&pool, "bus-02", 1, S1_TRIP_2, t("09:00:30")).await;
    let (api, token) = operator(&pool).await;
    for id in [S1_TRIP_2, "S1-out.wd.1@2026-11-17", "not-a-trip"] {
        let (status, body) = get(&api, &history(id), &token).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{id}");
        assert_eq!(body["error"], json!("not_found"));
    }
}

#[sqlx::test]
async fn a_replacement_bus_counts_from_zero_and_the_view_follows_the_current_vehicle(pool: PgPool) {
    load_network(&pool).await;
    let (api, token) = operator(&pool).await;
    let shown = |body: Value| (body[0]["vehicle_id"].clone(), body[0]["raw_count"].clone());

    names(&pool, "bus-a", 1, S1_TRIP, t("08:00:00")).await;
    send_count(&pool, "bus-a", 2, S1_TRIP, "s1-a", 10, 0, t("08:00:40")).await;
    names(&pool, "bus-b", 1, S1_TRIP, t("08:00:45")).await;
    send_count(&pool, "bus-b", 2, S1_TRIP, "hub", 3, 0, t("08:05:00")).await;
    let (_, body) = get(&api, ACTIVE_VIEW, &token).await;
    assert_eq!(shown(body), (json!("bus-b"), json!(3)));

    // A is current again: its own count, not the sum of both.
    names(&pool, "bus-a", 3, S1_TRIP, t("08:05:30")).await;
    let (_, body) = get(&api, ACTIVE_VIEW, &token).await;
    assert_eq!(shown(body), (json!("bus-a"), json!(10)));

    // C becomes current with no count: unknown, not zero and not A's.
    names(&pool, "bus-c", 1, S1_TRIP, t("08:06:00")).await;
    let (_, body) = get(&api, ACTIVE_VIEW, &token).await;
    assert_eq!(shown(body.clone()), (json!("bus-c"), Value::Null));
    assert_eq!(body[0]["level"], Value::Null);

    let (_, body) = get(&api, &history(S1_TRIP), &token).await;
    assert_eq!(body["current_vehicle_id"], json!("bus-c"));
    let buses: Vec<_> = body["buses"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| (b["vehicle_id"].clone(), b["raw_count"].clone()))
        .collect();
    assert_eq!(
        buses,
        [(json!("bus-a"), json!(10)), (json!("bus-b"), json!(3))]
    );
}

#[sqlx::test]
async fn with_the_database_unreachable_both_routes_answer_503_occupancy_unavailable(pool: PgPool) {
    load_network(&pool).await;
    send_count(&pool, "bus-01", 1, S1_TRIP, "hub", 5, 0, t("08:05:00")).await;
    let id = insert_account(&pool, "op@example.com", Role::Operator, "a long password").await;
    let token = bearer(id, Role::Operator);
    // Sessions still resolve on the working pool; the routes read through a closed one.
    let mut app_state = state(pool.clone());
    app_state.db = {
        let broken = PgPoolOptions::new()
            .max_connections(1)
            .connect_with((*pool.connect_options()).clone())
            .await
            .unwrap();
        broken.close().await;
        broken
    };
    let api = Api::new(app_state);
    for path in [ACTIVE_VIEW.to_owned(), history(S1_TRIP)] {
        let reply = api.get(&path, &[("authorization", &token)]).await;
        assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE, "{path}");
        assert_eq!(
            reply.json["error"],
            json!("occupancy_unavailable"),
            "{path}"
        );
        assert_eq!(
            reply
                .headers
                .get("retry-after")
                .map(|v| v.to_str().unwrap()),
            Some("3"),
            "{path}"
        );
    }
}

#[sqlx::test]
async fn only_operators_and_administrators_reach_the_staff_routes(pool: PgPool) {
    load_network(&pool).await;
    send_count(&pool, "bus-01", 1, S1_TRIP, "hub", 5, 0, t("08:05:00")).await;
    let passenger =
        insert_account(&pool, "p@example.com", Role::Passenger, "a long password").await;
    let admin = insert_account(&pool, "a@example.com", Role::Admin, "a long password").await;
    insert_device(&pool, "bus-09", DeviceType::Bus).await;
    insert_key(&pool, "bus-09", BUS_KEY).await;
    let (api, operator) = operator(&pool).await;
    let as_passenger = bearer(passenger, Role::Passenger);
    let as_admin = bearer(admin, Role::Admin);
    for path in [ACTIVE_VIEW.to_owned(), history(S1_TRIP)] {
        let refusals = [
            (vec![], StatusCode::UNAUTHORIZED),
            (
                vec![("authorization", as_passenger.as_str())],
                StatusCode::FORBIDDEN,
            ),
            (vec![("x-device-key", BUS_KEY)], StatusCode::FORBIDDEN),
        ];
        for (headers, expected) in refusals {
            let reply = api.get(&path, &headers).await;
            assert_eq!(reply.status, expected, "{path} {headers:?}");
            let body = reply.json.to_string();
            assert!(!body.contains("raw_count"), "{path}: {body}");
        }
        for token in [&operator, &as_admin] {
            let reply = api.get(&path, &[("authorization", token)]).await;
            assert_eq!(reply.status, StatusCode::OK, "{path}");
        }
    }
}
