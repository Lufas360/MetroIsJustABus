//! 004 T012: identity deduplication and anomalies (LIV-006, LIV-007, research R3).

use crate::common;

use common::{count, live::*};
use contracts::telemetry::{StopEventKind, VehicleStatus};
use core_api::{
    live::{
        consumer::{Outcome, handle_operational, handle_position},
        store::Anomaly,
    },
    network::ActiveTimetable,
};
use sqlx::PgPool;

const ACTIVE: ActiveTimetable = ActiveTimetable::Official;

async fn status_of(pool: &PgPool, vehicle: &str) -> Option<String> {
    sqlx::query_scalar("SELECT status FROM vehicle_live WHERE vehicle_id = $1")
        .bind(vehicle)
        .fetch_optional(pool)
        .await
        .unwrap()
        .flatten()
}

#[sqlx::test]
async fn a_redelivered_event_has_no_second_effect(pool: PgPool) {
    let bytes = status(
        "bus-01",
        4,
        VehicleStatus::Breakdown,
        at("2026-11-16T08:00:00Z"),
    );
    assert_eq!(
        handle_operational(&pool, ACTIVE, &bytes).await.unwrap(),
        Outcome::Applied
    );
    assert_eq!(
        handle_operational(&pool, ACTIVE, &bytes).await.unwrap(),
        Outcome::Unchanged
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM telemetry_inbox").await,
        1
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM telemetry_anomalies").await,
        0
    );
}

#[sqlx::test]
async fn two_concurrent_copies_produce_one_effect(pool: PgPool) {
    let bytes = status(
        "bus-01",
        4,
        VehicleStatus::Breakdown,
        at("2026-11-16T08:00:00Z"),
    );
    for _ in 0..20 {
        // DELETE, not TRUNCATE: 012's passenger_counts references telemetry_inbox, and
        // PostgreSQL refuses to truncate a referenced table even when nothing references a row.
        sqlx::raw_sql(
            "DELETE FROM stop_events; DELETE FROM telemetry_inbox; DELETE FROM vehicle_live;",
        )
        .execute(&pool)
        .await
        .unwrap();
        let (first, second) = tokio::join!(
            handle_operational(&pool, ACTIVE, &bytes),
            handle_operational(&pool, ACTIVE, &bytes)
        );
        let mut outcomes = [first.unwrap(), second.unwrap()];
        outcomes.sort_by_key(|o| format!("{o:?}"));
        assert_eq!(outcomes, [Outcome::Applied, Outcome::Unchanged]);
        assert_eq!(
            count(&pool, "SELECT count(*) FROM telemetry_inbox").await,
            1
        );
    }
}

#[sqlx::test]
async fn a_conflicting_copy_is_an_anomaly_and_the_first_effect_stands(pool: PgPool) {
    let recorded = at("2026-11-16T08:00:00Z");
    let first = status("bus-01", 4, VehicleStatus::Breakdown, recorded);
    let other = status("bus-01", 4, VehicleStatus::InService, recorded);
    assert_eq!(
        handle_operational(&pool, ACTIVE, &first).await.unwrap(),
        Outcome::Applied
    );
    assert_eq!(
        handle_operational(&pool, ACTIVE, &other).await.unwrap(),
        Outcome::Anomaly(Anomaly::ConflictingCopy)
    );
    assert_eq!(
        status_of(&pool, "bus-01").await.as_deref(),
        Some("breakdown")
    );
    let (vehicle, sequence): (Option<String>, Option<i64>) = sqlx::query_as(
        "SELECT vehicle_id, sequence FROM telemetry_anomalies WHERE reason = 'conflicting_copy'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((vehicle.as_deref(), sequence), (Some("bus-01"), Some(4)));
    assert_eq!(
        count(&pool, "SELECT count(*) FROM telemetry_inbox").await,
        1
    );
}

#[sqlx::test]
async fn an_id_that_is_not_the_identity_of_the_message_is_refused(pool: PgPool) {
    let recorded = at("2026-11-16T08:00:00Z");
    let status_bytes = with_wrong_id(&status("bus-01", 4, VehicleStatus::Breakdown, recorded));
    let position_bytes = with_wrong_id(&position("bus-01", 5, None, recorded));
    let stop = with_wrong_id(&stop_bytes(stop_event(
        "bus-01",
        6,
        S1_TRIP,
        "hub",
        StopEventKind::Arrival,
        recorded,
    )));
    for outcome in [
        handle_operational(&pool, ACTIVE, &status_bytes)
            .await
            .unwrap(),
        handle_position(&pool, ACTIVE, &position_bytes)
            .await
            .unwrap(),
        handle_operational(&pool, ACTIVE, &stop).await.unwrap(),
    ] {
        assert_eq!(outcome, Outcome::Anomaly(Anomaly::IdentityMismatch));
    }
    assert_eq!(
        count(&pool, "SELECT count(*) FROM telemetry_inbox").await,
        0
    );
    assert_eq!(count(&pool, "SELECT count(*) FROM vehicle_live").await, 0);
    assert_eq!(
        count(&pool, "SELECT count(*) FROM telemetry_anomalies WHERE reason = 'identity_mismatch' AND vehicle_id = 'bus-01'").await,
        3
    );
}

#[sqlx::test]
async fn undecodable_messages_are_recorded_without_their_bytes(pool: PgPool) {
    let wrong_kind = status(
        "bus-01",
        4,
        VehicleStatus::Breakdown,
        at("2026-11-16T08:00:00Z"),
    );
    let unknown_type = String::from_utf8(wrong_kind.clone())
        .unwrap()
        .replace("telemetry.status", "telemetry.unknown");
    for (outcome, bytes) in [
        (
            handle_operational(&pool, ACTIVE, b"not json")
                .await
                .unwrap(),
            8,
        ),
        (handle_position(&pool, ACTIVE, b"{}").await.unwrap(), 2),
        (
            handle_position(&pool, ACTIVE, &wrong_kind).await.unwrap(),
            wrong_kind.len(),
        ),
        (
            handle_operational(&pool, ACTIVE, unknown_type.as_bytes())
                .await
                .unwrap(),
            unknown_type.len(),
        ),
    ] {
        assert_eq!(outcome, Outcome::Anomaly(Anomaly::Undecodable));
        let stored: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM telemetry_anomalies WHERE payload_bytes = $1 AND length(payload_sha256) = 32",
        )
        .bind(i32::try_from(bytes).unwrap())
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(stored >= 1);
    }
    assert_eq!(
        count(&pool, "SELECT count(*) FROM telemetry_anomalies").await,
        4
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM telemetry_inbox").await,
        0
    );
}

#[sqlx::test]
async fn a_redelivered_stop_event_is_stored_once(pool: PgPool) {
    load_network(&pool).await;
    let bytes = stop_bytes(stop_event(
        "bus-01",
        6,
        S1_TRIP,
        "hub",
        StopEventKind::Arrival,
        at("2026-11-16T08:05:00Z"),
    ));
    assert_eq!(
        handle_operational(&pool, ACTIVE, &bytes).await.unwrap(),
        Outcome::Applied
    );
    assert_eq!(
        handle_operational(&pool, ACTIVE, &bytes).await.unwrap(),
        Outcome::Unchanged
    );
    assert_eq!(count(&pool, "SELECT count(*) FROM stop_events").await, 1);
}
