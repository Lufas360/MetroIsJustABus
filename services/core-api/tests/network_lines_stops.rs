//! US2: a passenger with no account consults lines and stops (NET-015, NET-016, NET-019).

mod common;

use axum::http::StatusCode;
use common::{
    Api,
    network::{assert_contract, bytes, mini_snapshot, mini_without_timetables, with_extra_variant},
    state,
};
use contracts::{api::LineSummary, network::StopSummary};
use core_api::network::load::load;
use serde_json::Value;
use sqlx::PgPool;

fn api(pool: &PgPool) -> Api {
    Api::new(state(pool.clone()))
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn the_five_lines_are_listed_with_the_snapshot_colours(pool: PgPool) {
    load(&pool, &bytes(&mini_snapshot())).await.unwrap();
    let reply = api(&pool).get("/api/v1/lines", &[]).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_contract::<Vec<LineSummary>>(&reply.json);
    let lines: Vec<LineSummary> = serde_json::from_value(reply.json).unwrap();
    assert_eq!(
        lines.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(),
        ["S1", "S2", "U1", "U2", "U3"]
    );
    assert_eq!(lines[0].color, "#000000");
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_shared_stop_lists_all_its_lines_and_appears_once(pool: PgPool) {
    load(&pool, &bytes(&mini_snapshot())).await.unwrap();
    let api = api(&pool);
    let reply = api.get("/api/v1/stops/hub", &[]).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_contract::<StopSummary>(&reply.json);
    let hub: StopSummary = serde_json::from_value(reply.json).unwrap();
    assert_eq!(hub.lines, ["S1", "S2", "U1", "U2", "U3"]);
    let stops: Vec<StopSummary> =
        serde_json::from_value(api.get("/api/v1/stops", &[]).await.json).unwrap();
    assert_eq!(stops.iter().filter(|s| s.id == "hub").count(), 1);
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn an_unknown_line_or_stop_does_not_exist(pool: PgPool) {
    load(&pool, &bytes(&mini_snapshot())).await.unwrap();
    for path in ["/api/v1/lines/X9", "/api/v1/stops/nowhere"] {
        let reply = api(&pool).get(path, &[]).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{path}");
        assert_eq!(reply.json["error"], "not_found");
    }
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn an_out_of_service_stop_does_not_exist_and_is_not_listed(pool: PgPool) {
    load(&pool, &bytes(&with_extra_variant())).await.unwrap();
    load(&pool, &bytes(&mini_without_timetables()))
        .await
        .unwrap();
    let api = api(&pool);
    assert_eq!(
        api.get("/api/v1/stops/extra", &[]).await.status,
        StatusCode::NOT_FOUND
    );
    let stops: Vec<StopSummary> =
        serde_json::from_value(api.get("/api/v1/stops", &[]).await.json).unwrap();
    assert!(stops.iter().all(|s| s.id != "extra"));
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn before_any_load_the_lines_are_not_loaded(pool: PgPool) {
    let reply = api(&pool).get("/api/v1/lines", &[]).await;
    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(reply.json["error"], "network_not_loaded");
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_stop_answer_during_a_load_is_entirely_old_or_entirely_new(pool: PgPool) {
    let mut other = mini_snapshot();
    other.stops[0].name = "Changed".into();
    other.stops[0].lat = Some(40.16);
    let (a, b) = (bytes(&mini_snapshot()), bytes(&other));
    let api = api(&pool);
    load(&pool, &b).await.unwrap();
    let new: Value = api.get("/api/v1/stops/hub", &[]).await.json;
    load(&pool, &a).await.unwrap();
    let old: Value = api.get("/api/v1/stops/hub", &[]).await.json;
    assert_ne!(old, new);

    let writer = {
        let pool = pool.clone();
        tokio::spawn(async move {
            for round in 0..20 {
                load(&pool, if round % 2 == 0 { &b } else { &a })
                    .await
                    .unwrap();
            }
        })
    };
    while !writer.is_finished() {
        let answer = api.get("/api/v1/stops/hub", &[]).await.json;
        assert!(answer == old || answer == new, "mixed answer: {answer}");
    }
    writer.await.unwrap();
}
