//! US1: geometry is served with no timetable (NET-015, NET-016, NET-023, NET-025).

mod common;

use axum::http::StatusCode;
use common::{
    Api,
    network::{assert_contract, bytes, mini_snapshot, mini_without_timetables},
    state,
};
use contracts::network::{LineDetail, StopSummary};
use core_api::network::{load::load, snapshot::Snapshot};
use serde_json::Value;
use sqlx::PgPool;

fn api(pool: &PgPool) -> Api {
    Api::new(state(pool.clone()))
}

/// A second snapshot whose answer differs in several places, so that a mix can be detected.
fn other_snapshot() -> Snapshot {
    let mut snapshot = mini_snapshot();
    snapshot.lines[0].name = "Changed".into();
    snapshot.variants[0].stops[0].lat = Some(40.11);
    snapshot.variants[0].shape[0] = [snapshot.variants[0].shape[0][0], 40.11];
    snapshot.variants[1].stops[2].lat = Some(40.11);
    let last = snapshot.variants[1].shape.len() - 1;
    snapshot.variants[1].shape[last] = [snapshot.variants[1].shape[last][0], 40.11];
    snapshot
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_line_is_served_with_variants_stops_and_shapes_and_no_timetable(pool: PgPool) {
    load(&pool, &bytes(&mini_without_timetables()))
        .await
        .unwrap();
    let reply = api(&pool).get("/api/v1/lines/S1", &[]).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_contract::<LineDetail>(&reply.json);
    let line: LineDetail = serde_json::from_value(reply.json).unwrap();
    assert_eq!(line.variants.len(), 2);
    let outbound = line.variants.iter().find(|v| v.id == "S1-out").unwrap();
    assert_eq!(outbound.origin_stop_id, "s1-a");
    assert_eq!(outbound.destination_stop_id, "s1-b");
    let positions: Vec<i32> = outbound.stops.iter().map(|s| s.position).collect();
    assert_eq!(positions, [1, 2, 3]);
    assert_eq!(outbound.stops[0].name, "Stop s1-a");
    assert_eq!(outbound.shape[0], [-8.42, 40.10]);
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn stops_are_served_with_their_coordinates_and_lines(pool: PgPool) {
    load(&pool, &bytes(&mini_without_timetables()))
        .await
        .unwrap();
    let reply = api(&pool).get("/api/v1/stops", &[]).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_contract::<Vec<StopSummary>>(&reply.json);
    let stops: Vec<StopSummary> = serde_json::from_value(reply.json).unwrap();
    assert_eq!(stops.len(), 11);
    let hub = stops.iter().find(|s| s.id == "hub").unwrap();
    assert_eq!((hub.lat, hub.lon), (40.15, -8.35));
    assert_eq!(hub.lines, ["S1", "S2", "U1", "U2", "U3"]);
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn before_any_load_the_answer_is_network_not_loaded(pool: PgPool) {
    for path in ["/api/v1/lines/S1", "/api/v1/stops"] {
        let reply = api(&pool).get(path, &[]).await;
        assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE, "{path}");
        assert_eq!(reply.json["error"], "network_not_loaded");
    }
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn an_answer_during_a_load_is_entirely_old_or_entirely_new(pool: PgPool) {
    let (a, b) = (bytes(&mini_snapshot()), bytes(&other_snapshot()));
    let api = api(&pool);
    load(&pool, &b).await.unwrap();
    let new: Value = api.get("/api/v1/lines/S1", &[]).await.json;
    load(&pool, &a).await.unwrap();
    let old: Value = api.get("/api/v1/lines/S1", &[]).await.json;
    assert_ne!(old, new);

    let writer = {
        let pool = pool.clone();
        tokio::spawn(async move {
            for round in 0..20 {
                let file = if round % 2 == 0 { &b } else { &a };
                load(&pool, file).await.unwrap();
            }
        })
    };
    while !writer.is_finished() {
        let answer = api.get("/api/v1/lines/S1", &[]).await.json;
        assert!(answer == old || answer == new, "mixed answer: {answer}");
    }
    writer.await.unwrap();
}
