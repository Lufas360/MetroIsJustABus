//! 004 T015: vehicle status (LIV-010, US1 scenario 7, research R9).

use crate::common;

use common::{Api, count, live::*, state};
use contracts::telemetry::VehicleStatus;
use core_api::{
    live::consumer::{Outcome, handle_operational, handle_position},
    network::ActiveTimetable,
};
use sqlx::PgPool;

const ACTIVE: ActiveTimetable = ActiveTimetable::Official;

async fn status_of(pool: &PgPool) -> String {
    sqlx::query_scalar("SELECT status FROM vehicle_live WHERE vehicle_id = 'bus-01'")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn the_status_with_the_highest_sequence_wins(pool: PgPool) {
    let t = at("2026-11-16T08:00:00Z");
    for (sequence, value, outcome) in [
        (5, VehicleStatus::Breakdown, Outcome::Applied),
        (3, VehicleStatus::InService, Outcome::Applied),
        (7, VehicleStatus::OutOfService, Outcome::Applied),
    ] {
        assert_eq!(
            handle_operational(&pool, ACTIVE, &status("bus-01", sequence, value, t))
                .await
                .unwrap(),
            outcome
        );
    }
    // The late sequence 3 entered the inbox (history) but did not replace sequence 5.
    assert_eq!(status_of(&pool).await, "out_of_service");
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM telemetry_inbox WHERE kind = 'status'"
        )
        .await,
        3
    );
    let stored: i64 = sqlx::query_scalar("SELECT status_sequence FROM vehicle_live")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, 7);
}

#[sqlx::test]
async fn a_late_status_does_not_replace_a_newer_one(pool: PgPool) {
    let t = at("2026-11-16T08:00:00Z");
    handle_operational(
        &pool,
        ACTIVE,
        &status("bus-01", 5, VehicleStatus::Breakdown, t),
    )
    .await
    .unwrap();
    handle_operational(
        &pool,
        ACTIVE,
        &status("bus-01", 3, VehicleStatus::InService, t),
    )
    .await
    .unwrap();
    assert_eq!(status_of(&pool).await, "breakdown");
}

#[sqlx::test]
async fn a_vehicle_with_a_status_but_no_position_is_not_listed(pool: PgPool) {
    let t = at("2026-11-16T08:00:00Z");
    handle_operational(
        &pool,
        ACTIVE,
        &status("bus-01", 1, VehicleStatus::Breakdown, t),
    )
    .await
    .unwrap();
    let api = Api::new(state(pool.clone()));
    assert_eq!(
        api.get("/api/v1/vehicles", &[]).await.json,
        serde_json::json!([])
    );
    handle_position(&pool, ACTIVE, &position("bus-01", 2, None, t))
        .await
        .unwrap();
    let listed = api.get("/api/v1/vehicles", &[]).await.json;
    assert_eq!(listed[0]["status"], "breakdown");
}

#[sqlx::test]
async fn a_duplicate_status_adds_nothing(pool: PgPool) {
    let bytes = status(
        "bus-01",
        1,
        VehicleStatus::Breakdown,
        at("2026-11-16T08:00:00Z"),
    );
    handle_operational(&pool, ACTIVE, &bytes).await.unwrap();
    assert_eq!(
        handle_operational(&pool, ACTIVE, &bytes).await.unwrap(),
        Outcome::Unchanged
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM telemetry_inbox").await,
        1
    );
}
