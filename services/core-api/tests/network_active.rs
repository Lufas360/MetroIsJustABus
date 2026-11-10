//! NET-012, NET-013, SC-004: one active timetable per environment, always labelled.

mod common;

use axum::http::StatusCode;
use common::{
    Api, count,
    network::{bytes, mini_snapshot},
    state,
};
use contracts::network::{SourcesAnswer, TimetableKind, TripsAnswer};
use core_api::network::{
    ActiveTimetable,
    load::load,
    snapshot::{Snapshot, SourceRecord},
};
use sqlx::PgPool;

/// `mini_snapshot` plus a derived timetable per line and day type.
fn with_derived() -> Snapshot {
    let mut snapshot = mini_snapshot();
    let derived: Vec<_> = snapshot
        .timetables
        .iter()
        .map(|table| {
            let mut table = table.clone();
            table.id = table.id.replace("official", "derived");
            table.kind = "derived".into();
            table.source_id = "derived-demo".into();
            for trip in &mut table.trips {
                trip.id = format!("{}.d0", trip.id);
            }
            table
        })
        .collect();
    snapshot.timetables.extend(derived);
    snapshot.sources.push(SourceRecord {
        id: "derived-demo".into(),
        title: "Derived".into(),
        source: "Derived".into(),
        url: None,
        checksum: None,
        retrieved_on: Some("2026-11-09".parse().unwrap()),
        licence: "not stated".into(),
        attribution: None,
        prepared_by: "Test".into(),
        method: Some("Midpoints".into()),
    });
    snapshot
}

fn api(pool: &PgPool, active: ActiveTimetable) -> Api {
    Api::new(state(pool.clone()).with_active_timetable(active))
}

async fn trips(api: &Api) -> TripsAnswer {
    serde_json::from_value(
        api.get("/api/v1/trips?line=S1&date=2026-11-10", &[])
            .await
            .json,
    )
    .unwrap()
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn with_derived_active_every_answer_is_labelled_derived(pool: PgPool) {
    load(&pool, &bytes(&with_derived())).await.unwrap();
    let api = api(&pool, ActiveTimetable::Derived);
    let answer = trips(&api).await;
    assert_eq!(answer.timetable.unwrap().kind, TimetableKind::Derived);
    assert!(
        answer
            .trips
            .iter()
            .all(|t| t.timetable_kind == TimetableKind::Derived)
    );
    let one = api
        .get("/api/v1/trips/S1-out.wd.1.d0?date=2026-11-10", &[])
        .await;
    assert_eq!(one.status, StatusCode::OK);
    assert_eq!(one.json["trip"]["timetable_kind"], "derived");
    let official = api
        .get("/api/v1/trips/S1-out.wd.1?date=2026-11-10", &[])
        .await;
    assert_eq!(official.status, StatusCode::NOT_FOUND);
    assert_eq!(official.json["error"], "not_found");
}

/// The ids tell the two timetables apart: the label alone comes from the setting.
#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn each_route_serves_and_labels_only_the_active_timetable(pool: PgPool) {
    load(&pool, &bytes(&with_derived())).await.unwrap();
    for (active, kind, label, derived_ids, one_id) in [
        (
            ActiveTimetable::Derived,
            TimetableKind::Derived,
            "derived",
            true,
            "S1-out.wd.1.d0",
        ),
        (
            ActiveTimetable::Official,
            TimetableKind::Official,
            "official",
            false,
            "S1-out.wd.1",
        ),
    ] {
        let api = api(&pool, active);
        let line = trips(&api).await;
        assert_eq!(line.trips.len(), 3, "{label}");
        let stop: TripsAnswer = serde_json::from_value(
            api.get("/api/v1/trips?stop=hub&date=2026-11-10", &[])
                .await
                .json,
        )
        .unwrap();
        assert_eq!(stop.trips.len(), 15, "{label}");
        assert_eq!(stop.timetable.unwrap().kind, kind);
        for trip in line.trips.iter().chain(&stop.trips) {
            assert_eq!(trip.timetable_kind, kind);
            assert_eq!(
                trip.planned_trip_id.ends_with(".d0"),
                derived_ids,
                "{}",
                trip.planned_trip_id
            );
        }
        let one = api
            .get(&format!("/api/v1/trips/{one_id}?date=2026-11-10"), &[])
            .await;
        assert_eq!(one.status, StatusCode::OK);
        assert_eq!(one.json["timetable"]["kind"], label);
        assert_eq!(one.json["trip"]["timetable_kind"], label);
    }
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn with_official_active_the_derived_timetable_is_not_offered(pool: PgPool) {
    load(&pool, &bytes(&with_derived())).await.unwrap();
    let api = api(&pool, ActiveTimetable::Official);
    assert!(
        trips(&api)
            .await
            .trips
            .iter()
            .all(|t| t.timetable_kind == TimetableKind::Official)
    );
    let derived = api
        .get("/api/v1/trips/S1-out.wd.1.d0?date=2026-11-10", &[])
        .await;
    assert_eq!(derived.status, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_retired_trip_of_the_other_timetable_does_not_exist(pool: PgPool) {
    load(&pool, &bytes(&with_derived())).await.unwrap();
    let mut next = with_derived();
    next.timetables
        .iter_mut()
        .find(|t| t.id == "S1.wd.derived")
        .unwrap()
        .trips
        .remove(0);
    load(&pool, &bytes(&next)).await.unwrap();
    let official = api(&pool, ActiveTimetable::Official);
    assert_eq!(
        official
            .get("/api/v1/trips/S1-out.wd.1.d0?date=2026-11-10", &[])
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    let derived = api(&pool, ActiveTimetable::Derived);
    assert_eq!(
        derived
            .get("/api/v1/trips/S1-out.wd.1.d0?date=2026-11-10", &[])
            .await
            .status,
        StatusCode::GONE
    );
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn the_sources_report_the_active_timetable_and_both_stay_stored(pool: PgPool) {
    load(&pool, &bytes(&with_derived())).await.unwrap();
    for (active, kind) in [
        (ActiveTimetable::Official, TimetableKind::Official),
        (ActiveTimetable::Derived, TimetableKind::Derived),
    ] {
        let answer: SourcesAnswer = serde_json::from_value(
            api(&pool, active)
                .get("/api/v1/network/sources", &[])
                .await
                .json,
        )
        .unwrap();
        assert_eq!(answer.active_timetable, kind);
    }
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM timetables WHERE kind = 'official'"
        )
        .await,
        15
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM timetables WHERE kind = 'derived'"
        )
        .await,
        15
    );
}
