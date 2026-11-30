//! 004 T014: positions and the persisted watermark (LIV-001, US1 scenarios 1 and 4 to 6).

use crate::common;

use common::live::*;
use core_api::{
    live::consumer::{Outcome, handle_position},
    network::ActiveTimetable,
};
use sqlx::PgPool;

const ACTIVE: ActiveTimetable = ActiveTimetable::Official;

async fn stored(pool: &PgPool, vehicle: &str) -> (i64, Option<String>, bool) {
    sqlx::query_as(
        "SELECT position_sequence, position_trip_id, trip_known FROM vehicle_live WHERE vehicle_id = $1",
    )
    .bind(vehicle)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test]
async fn a_newer_position_replaces_the_stored_one_and_an_older_one_never_does(pool: PgPool) {
    load_network(&pool).await;
    let t = at("2026-11-16T08:00:00Z");
    assert_eq!(
        handle_position(&pool, ACTIVE, &position("bus-01", 10, Some(S1_TRIP), t))
            .await
            .unwrap(),
        Outcome::Applied
    );
    assert_eq!(
        handle_position(&pool, ACTIVE, &position("bus-01", 12, Some(S1_TRIP), t))
            .await
            .unwrap(),
        Outcome::Applied
    );
    for sequence in [11, 12, 3] {
        assert_eq!(
            handle_position(&pool, ACTIVE, &position("bus-01", sequence, None, t))
                .await
                .unwrap(),
            Outcome::Unchanged,
            "sequence {sequence}"
        );
    }
    assert_eq!(
        stored(&pool, "bus-01").await,
        (12, Some(S1_TRIP.into()), true)
    );
}

#[sqlx::test]
async fn the_watermark_survives_a_restart(pool: PgPool) {
    let t = at("2026-11-16T08:00:00Z");
    handle_position(&pool, ACTIVE, &position("bus-01", 20, None, t))
        .await
        .unwrap();
    let after_restart = restarted(&pool).await;
    assert_eq!(
        handle_position(&after_restart, ACTIVE, &position("bus-01", 19, None, t))
            .await
            .unwrap(),
        Outcome::Unchanged
    );
    assert_eq!(stored(&after_restart, "bus-01").await.0, 20);
}

#[sqlx::test]
async fn a_position_without_a_trip_or_with_an_unknown_trip_is_still_stored(pool: PgPool) {
    load_network(&pool).await;
    let t = at("2026-11-16T08:00:00Z");
    handle_position(&pool, ACTIVE, &position("bus-01", 1, None, t))
        .await
        .unwrap();
    assert_eq!(stored(&pool, "bus-01").await, (1, None, true));
    handle_position(
        &pool,
        ACTIVE,
        &position("bus-02", 1, Some("ghost@2026-11-16"), t),
    )
    .await
    .unwrap();
    assert_eq!(
        stored(&pool, "bus-02").await,
        (1, Some("ghost@2026-11-16".into()), false)
    );
    handle_position(
        &pool,
        ACTIVE,
        &position("bus-02", 2, Some("S1-out.wd.1@2026-11-14"), t),
    )
    .await
    .unwrap();
    assert!(!stored(&pool, "bus-02").await.2, "no service on a Saturday");
}
