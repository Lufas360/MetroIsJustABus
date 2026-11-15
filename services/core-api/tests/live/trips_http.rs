//! 004 T022: the trip routes (LIV-013) through a router built here, because their access rows
//! await Miguel's review and `access.rs` keeps them at 501; and the trip fields of
//! `/api/v1/vehicles`, which all describe the vehicle's current trip (quickstart 2b).

use crate::common;

use axum::{Router, http::StatusCode, routing::get};
use chrono::{TimeDelta, Utc};
use common::{
    Api,
    live::{run::*, *},
    network::assert_contract,
    state,
};
use contracts::{
    api::{LiveTrip, LiveTripDetail, LiveTripState, TripEndReason, VehicleSnapshot},
    telemetry::StopEventKind::{Arrival, Departure},
};
use core_api::live::handlers::{list_live_trips, live_trip_detail};
use sqlx::PgPool;

fn trips_api(pool: &PgPool) -> Api {
    Api {
        app: Router::new()
            .route("/api/v1/live/trips", get(list_live_trips))
            .route("/api/v1/live/trips/{dated_trip_id}", get(live_trip_detail))
            .with_state(state(pool.clone())),
    }
}

#[sqlx::test]
async fn active_trips_are_listed_in_id_order(pool: PgPool) {
    load_network(&pool).await;
    let now = at("2026-11-16T09:20:00Z");
    stop(
        &pool,
        "bus-02",
        1,
        S1_TRIP_2,
        "s1-a",
        Departure,
        at("2026-11-16T09:01:00Z"),
        now,
    )
    .await;
    send_position(
        &pool,
        "bus-01",
        1,
        Some(S1_TRIP),
        at("2026-11-16T08:00:00Z"),
        now,
    )
    .await;
    stop(
        &pool,
        "bus-03",
        1,
        "S1-out.wd.1@2026-11-16",
        "s1-b",
        Arrival,
        at("2026-11-16T08:11:00Z"),
        now,
    )
    .await;
    send_position(
        &pool,
        "bus-04",
        1,
        Some("S2-out.wd.1@2026-11-16"),
        at("2026-11-16T08:00:00Z"),
        now,
    )
    .await;

    let reply = trips_api(&pool).get("/api/v1/live/trips", &[]).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
    assert_contract::<Vec<LiveTrip>>(&reply.json);
    let trips: Vec<LiveTrip> = serde_json::from_value(reply.json).unwrap();
    let listed: Vec<_> = trips
        .iter()
        .map(|t| (t.dated_trip_id.as_str(), t.delay_seconds))
        .collect();
    // S1_TRIP ended at its last stop; S1_TRIP_2 and the S2 trip are active.
    assert_eq!(
        listed,
        [(S1_TRIP_2, Some(60)), ("S2-out.wd.1@2026-11-16", None)]
    );
    assert_eq!(trips[0].line_id, "S1");
    assert_eq!(trips[0].delay_recorded_at, Some(at("2026-11-16T09:01:00Z")));
}

#[sqlx::test]
async fn a_trip_detail_shows_its_state_and_matched_events_in_stop_order(pool: PgPool) {
    load_network(&pool).await;
    let now = at("2026-11-16T08:20:00Z");
    stop(
        &pool,
        "bus-01",
        4,
        S1_TRIP,
        "s1-b",
        Arrival,
        at("2026-11-16T08:12:00Z"),
        now,
    )
    .await;
    stop(
        &pool,
        "bus-01",
        3,
        S1_TRIP,
        "hub",
        Departure,
        at("2026-11-16T08:06:00Z"),
        now,
    )
    .await;
    stop(
        &pool,
        "bus-01",
        2,
        S1_TRIP,
        "hub",
        Arrival,
        at("2026-11-16T08:05:30Z"),
        now,
    )
    .await;
    stop(
        &pool,
        "bus-01",
        1,
        S1_TRIP,
        "nowhere",
        Arrival,
        at("2026-11-16T08:01:00Z"),
        now,
    )
    .await;

    let reply = trips_api(&pool)
        .get(&format!("/api/v1/live/trips/{S1_TRIP}"), &[])
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
    assert_contract::<LiveTripDetail>(&reply.json);
    let detail: LiveTripDetail = serde_json::from_value(reply.json).unwrap();
    assert_eq!(detail.state, LiveTripState::Ended);
    assert_eq!(detail.ended_reason, Some(TripEndReason::LastStop));
    let events: Vec<_> = detail
        .stop_events
        .iter()
        .map(|e| (e.stop_position, e.kind, e.delay_seconds))
        .collect();
    assert_eq!(
        events,
        [(2, Arrival, 30), (2, Departure, 60), (3, Arrival, 120)]
    );
    assert_eq!(detail.trip.delay_seconds, Some(120));

    let missing = trips_api(&pool)
        .get("/api/v1/live/trips/S1-out.wd.2@2026-11-16", &[])
        .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.json["error"], "not_found");
}

/// Quickstart 2b: `trip_id`, `trip_known` and `delay_seconds` describe one trip.
#[sqlx::test]
async fn vehicle_trip_fields_always_describe_the_same_trip(pool: PgPool) {
    load_network(&pool).await;
    let now = Utc::now();
    let recent = |seconds| now - TimeDelta::seconds(seconds);
    // bus-01's last position names S1_TRIP, but a later stop event names S1_TRIP_2.
    send_position(&pool, "bus-01", 1, Some(S1_TRIP), recent(20), now).await;
    stop(
        &pool,
        "bus-01",
        2,
        S1_TRIP_2,
        "hub",
        Arrival,
        at("2026-11-16T09:06:00Z"),
        now,
    )
    .await;
    // bus-02 also names S1_TRIP_2 (a replacement), bus-03 an ended trip, bus-04 an unknown one.
    send_position(&pool, "bus-02", 1, Some(S1_TRIP_2), recent(10), now).await;
    stop(
        &pool,
        "bus-03",
        1,
        "S1-in.wd.3@2026-11-16",
        "s1-a",
        Arrival,
        at("2026-11-16T10:12:00Z"),
        now,
    )
    .await;
    send_position(
        &pool,
        "bus-03",
        2,
        Some("S1-in.wd.3@2026-11-16"),
        recent(5),
        now,
    )
    .await;
    send_position(&pool, "bus-04", 1, Some("ghost@2026-11-16"), recent(5), now).await;

    let reply = Api::new(state(pool.clone()))
        .get("/api/v1/vehicles", &[])
        .await;
    assert_contract::<Vec<VehicleSnapshot>>(&reply.json);
    let vehicles: Vec<VehicleSnapshot> = serde_json::from_value(reply.json).unwrap();
    let fields: Vec<_> = vehicles
        .iter()
        .map(|v| {
            (
                v.vehicle_id.as_str(),
                v.trip_id.as_deref(),
                v.trip_known,
                v.delay_seconds,
            )
        })
        .collect();
    assert_eq!(
        fields,
        [
            ("bus-01", Some(S1_TRIP_2), true, Some(60)),
            ("bus-02", Some(S1_TRIP_2), true, Some(60)),
            ("bus-03", Some("S1-in.wd.3@2026-11-16"), true, None),
            ("bus-04", Some("ghost@2026-11-16"), false, None),
        ]
    );
}
