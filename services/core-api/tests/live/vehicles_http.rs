//! 004 T016: `GET /api/v1/vehicles` (LIV-002, US1 scenarios 1 to 3 and 7) and the proposed
//! live routes, which answer 501 until their access rows are approved (LIV-012).

use crate::common;

use axum::http::StatusCode;
use chrono::{TimeDelta, Utc};
use common::{Api, live::*, network::assert_contract, state};
use contracts::{api::VehicleSnapshot, telemetry::VehicleStatus};
use core_api::{
    live::consumer::{handle_operational, handle_position},
    network::ActiveTimetable,
};
use sqlx::PgPool;

const ACTIVE: ActiveTimetable = ActiveTimetable::Official;

#[sqlx::test]
async fn vehicles_are_listed_live_or_unknown_with_their_last_position(pool: PgPool) {
    load_network(&pool).await;
    let now = Utc::now();
    let mut stale = position_report("bus-02", 1, None, now - TimeDelta::seconds(31));
    stale.lat = 40.11;
    stale.lon = -8.41;
    handle_position(&pool, ACTIVE, &position_bytes(stale))
        .await
        .unwrap();
    handle_position(
        &pool,
        ACTIVE,
        &position("bus-01", 3, Some(S1_TRIP), now - TimeDelta::seconds(29)),
    )
    .await
    .unwrap();
    handle_operational(
        &pool,
        ACTIVE,
        &status("bus-01", 4, VehicleStatus::InService, now),
    )
    .await
    .unwrap();

    let reply = Api::new(state(pool.clone()))
        .get("/api/v1/vehicles", &[])
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
    assert_contract::<Vec<VehicleSnapshot>>(&reply.json);
    let vehicles: Vec<VehicleSnapshot> = serde_json::from_value(reply.json).unwrap();
    let ids: Vec<_> = vehicles.iter().map(|v| v.vehicle_id.as_str()).collect();
    assert_eq!(ids, ["bus-01", "bus-02"]);

    let live = &vehicles[0];
    assert!(!live.stale);
    assert_eq!(live.trip_id.as_deref(), Some(S1_TRIP));
    assert_eq!(live.status, Some(VehicleStatus::InService));
    assert!(live.trip_known);
    assert_eq!(live.delay_seconds, None);

    let unknown = &vehicles[1];
    assert!(unknown.stale, "more than 30 s old");
    assert_eq!(
        (unknown.lat, unknown.lon),
        (40.11, -8.41),
        "last known position kept"
    );
    assert_eq!(unknown.status, None);
}

#[sqlx::test]
async fn the_trip_routes_are_served_and_the_stream_still_answers_501(pool: PgPool) {
    let api = Api::new(state(pool));
    let list = api.get("/api/v1/live/trips", &[]).await;
    assert_eq!(
        (list.status, list.json.clone()),
        (StatusCode::OK, serde_json::json!([]))
    );
    let missing = api
        .get("/api/v1/live/trips/S1-out.wd.1@2026-11-16", &[])
        .await;
    assert_eq!(
        (missing.status, missing.json["error"].as_str()),
        (StatusCode::NOT_FOUND, Some("not_found"))
    );
    let stream = api.get("/api/v1/live", &[]).await;
    assert_eq!(stream.status, StatusCode::NOT_IMPLEMENTED);
    assert_eq!(stream.json["requirement"], "FR-15");
}
