//! 004 T016: `GET /api/v1/vehicles` (LIV-002, US1 scenarios 1 to 3 and 7) and the three live
//! routes, served through the access router since Miguel approved their rows on #65 (LIV-012).

use crate::common;

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use chrono::{TimeDelta, Utc};
use common::{Api, live::*, network::assert_contract, state};
use contracts::{api::VehicleSnapshot, telemetry::VehicleStatus};
use core_api::{
    live::consumer::{handle_operational, handle_position},
    network::ActiveTimetable,
};
use sqlx::PgPool;
use tower::ServiceExt;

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
async fn the_trip_routes_and_the_stream_are_served(pool: PgPool) {
    let state = state(pool.clone());
    let api = Api::new(state.clone());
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
    // Before the hub has loaded, the stream answers 503, never the 501 scaffold (T034).
    let unloaded = api.get("/api/v1/live", &[]).await;
    assert_eq!(
        (unloaded.status, unloaded.json["error"].as_str()),
        (StatusCode::SERVICE_UNAVAILABLE, Some("live_unavailable"))
    );
    state.live.reload(&pool, Utc::now()).await.unwrap();
    let request = Request::builder()
        .uri("/api/v1/live")
        .header("x-forwarded-for", "203.0.113.1")
        .body(Body::empty())
        .unwrap();
    let stream = api.app.clone().oneshot(request).await.unwrap();
    assert_eq!(stream.status(), StatusCode::OK);
    assert!(
        stream.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/event-stream")
    );
}
