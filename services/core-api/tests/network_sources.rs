//! US4: a reviewer traces the data to its sources (NET-007, NET-008, SC-004).

mod common;

use axum::http::StatusCode;
use common::{
    Api,
    network::{assert_contract, bytes, mini_snapshot},
    state,
};
use contracts::network::{SourcesAnswer, TimetableKind};
use core_api::network::load::load;
use sqlx::PgPool;

const PATH: &str = "/api/v1/network/sources";

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn the_source_record_is_served_in_full(pool: PgPool) {
    load(&pool, &bytes(&mini_snapshot())).await.unwrap();
    let reply = Api::new(state(pool.clone())).get(PATH, &[]).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_contract::<SourcesAnswer>(&reply.json);
    let answer: SourcesAnswer = serde_json::from_value(reply.json).unwrap();
    assert_eq!(answer.snapshot_date.to_string(), "2026-11-09");
    assert_eq!(answer.active_timetable, TimetableKind::Official);
    assert_eq!(answer.validation.shape_tolerance_m, 10);
    assert_eq!(answer.validation.area.min_lat, 40.0);
    assert_eq!(answer.sources.len(), 2);
    for source in &answer.sources {
        assert!(!source.source.is_empty() && !source.prepared_by.is_empty());
        assert_eq!(source.licence, "not stated");
    }
    assert_eq!(answer.gaps[0].source_id, "netex-metro-mondego");
    assert!(
        answer
            .attributions
            .contains(&"Attribution of osm-network".to_owned())
    );
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_shared_attribution_is_listed_once(pool: PgPool) {
    let mut snapshot = mini_snapshot();
    snapshot.sources[1].attribution = snapshot.sources[0].attribution.clone();
    load(&pool, &bytes(&snapshot)).await.unwrap();
    let answer: SourcesAnswer =
        serde_json::from_value(Api::new(state(pool.clone())).get(PATH, &[]).await.json).unwrap();
    assert_eq!(answer.attributions, ["Attribution of osm-network"]);
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn the_validation_limits_are_those_of_the_loaded_snapshot(pool: PgPool) {
    let mut snapshot = mini_snapshot();
    snapshot.shape_tolerance_m = 25;
    snapshot.area.min_lat = 39.9;
    load(&pool, &bytes(&snapshot)).await.unwrap();
    let answer: SourcesAnswer =
        serde_json::from_value(Api::new(state(pool.clone())).get(PATH, &[]).await.json).unwrap();
    assert_eq!(answer.validation.shape_tolerance_m, 25);
    assert_eq!(answer.validation.area.min_lat, 39.9);
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn before_any_load_the_sources_are_not_loaded(pool: PgPool) {
    let reply = Api::new(state(pool)).get(PATH, &[]).await;
    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(reply.json["error"], "network_not_loaded");
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn an_answer_during_a_load_is_entirely_old_or_entirely_new(pool: PgPool) {
    let mut other = mini_snapshot();
    other.sources[0].title = "Changed title".into();
    other.gaps[0].description = "Changed description".into();
    let (a, b) = (bytes(&mini_snapshot()), bytes(&other));
    let api = Api::new(state(pool.clone()));
    load(&pool, &b).await.unwrap();
    let new = api.get(PATH, &[]).await.json;
    load(&pool, &a).await.unwrap();
    let old = api.get(PATH, &[]).await.json;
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
        let answer = api.get(PATH, &[]).await.json;
        assert!(answer == old || answer == new, "mixed answer: {answer}");
    }
    writer.await.unwrap();
}
