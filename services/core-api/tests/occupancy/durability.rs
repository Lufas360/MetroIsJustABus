//! 012 T016: counts survive a restart once each, history is append-only, and a failed
//! transaction leaves nothing behind (OCC-007, OCC-017, SC-004).

use crate::common;

use chrono::Duration;
use common::{
    count,
    live::{occupancy::*, run::ACTIVE, *},
};
use core_api::{live::consumer::Outcome, occupancy::consumer::handle_count};
use sqlx::PgPool;

fn nth_count(sequence: u64) -> Vec<u8> {
    let offset = Duration::seconds(i64::try_from(sequence).unwrap() * 30);
    count_bytes(passenger_count(
        "bus-01",
        S1_TRIP,
        "hub",
        3,
        1,
        at("2026-11-16T08:00:00Z") + offset,
        sequence,
    ))
}

#[sqlx::test]
async fn counts_handled_across_a_restart_are_each_stored_once(pool: PgPool) {
    load_network(&pool).await;
    for sequence in 1..=4 {
        assert_eq!(
            handle_count(&pool, ACTIVE, &nth_count(sequence))
                .await
                .unwrap(),
            Outcome::Applied
        );
    }
    let after = restarted(&pool).await;
    // The new process gets the unacknowledged tail again, plus the rest.
    for sequence in 3..=8 {
        let expected = if sequence <= 4 {
            Outcome::Unchanged
        } else {
            Outcome::Applied
        };
        assert_eq!(
            handle_count(&after, ACTIVE, &nth_count(sequence))
                .await
                .unwrap(),
            expected,
            "{sequence}"
        );
    }
    assert_eq!(
        count(&after, "SELECT count(*) FROM passenger_counts").await,
        8
    );
    let stored = summary(&after, S1_TRIP, "bus-01").await.unwrap();
    assert_eq!((stored.raw_count, stored.count_events), (16, 8));
}

async fn refused(pool: &PgPool, statement: &str) -> String {
    sqlx::raw_sql(statement)
        .execute(pool)
        .await
        .expect_err(statement)
        .to_string()
}

#[sqlx::test]
async fn counts_and_capacity_changes_cannot_be_changed_or_removed(pool: PgPool) {
    load_network(&pool).await;
    handle_count(&pool, ACTIVE, &nth_count(1)).await.unwrap();
    insert_capacity(&pool, "bus-01", 100, 40, at("2026-11-16T07:00:00Z")).await;
    for statement in [
        "UPDATE passenger_counts SET boarded = 0",
        "DELETE FROM passenger_counts",
        "TRUNCATE passenger_counts",
    ] {
        let message = refused(&pool, statement).await;
        assert!(message.contains("OCC-007"), "{statement}: {message}");
    }
    for statement in [
        "UPDATE bus_capacity_changes SET capacity = 1",
        "DELETE FROM bus_capacity_changes",
        "TRUNCATE bus_capacity_changes",
    ] {
        let message = refused(&pool, statement).await;
        assert!(message.contains("OCC-012"), "{statement}: {message}");
    }
    assert_eq!(
        count(&pool, "SELECT count(*) FROM passenger_counts").await,
        1
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM bus_capacity_changes").await,
        1
    );
}

#[sqlx::test]
async fn a_failure_inside_the_transaction_leaves_nothing_and_redelivery_recovers(pool: PgPool) {
    load_network(&pool).await;
    handle_count(&pool, ACTIVE, &nth_count(1)).await.unwrap();
    let before = occupancy_dump(&pool).await;
    // The inbox insert comes before the count insert, so it rolls back with it.
    sqlx::raw_sql(
        "CREATE FUNCTION fail_count() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN RAISE EXCEPTION 'forced failure'; END; $$;
         CREATE TRIGGER fail_count BEFORE INSERT ON passenger_counts
             FOR EACH ROW EXECUTE FUNCTION fail_count();",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert!(handle_count(&pool, ACTIVE, &nth_count(2)).await.is_err());
    assert_eq!(
        count(&pool, "SELECT count(*) FROM telemetry_inbox").await,
        1
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM passenger_counts").await,
        1
    );
    assert_eq!(occupancy_dump(&pool).await, before);
    sqlx::raw_sql("DROP TRIGGER fail_count ON passenger_counts; DROP FUNCTION fail_count();")
        .execute(&pool)
        .await
        .unwrap();
    // The unacknowledged message is redelivered and now applies once.
    assert_eq!(
        handle_count(&pool, ACTIVE, &nth_count(2)).await.unwrap(),
        Outcome::Applied
    );
    let stored = summary(&pool, S1_TRIP, "bus-01").await.unwrap();
    assert_eq!((stored.raw_count, stored.count_events), (4, 2));
}
