//! NET-025, SC-006: a load is repeatable and all-or-nothing.

mod common;

use common::{
    count,
    network::{bytes, mini_snapshot, mini_without_timetables, with_extra_variant},
};
use core_api::network::{
    load::{LoadError, LoadOutcome, load},
    snapshot::Snapshot,
};
use sqlx::PgPool;

fn changed(mut snapshot: Snapshot) -> Snapshot {
    snapshot.lines[0].color = "#abcdef".into();
    snapshot
}

async fn color(pool: &PgPool) -> String {
    sqlx::query_scalar("SELECT color FROM lines WHERE id = 'S1'")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn fail_inserts_into_variant_stops(pool: &PgPool) {
    sqlx::query(
        "CREATE FUNCTION boom() RETURNS trigger AS $$ BEGIN RAISE EXCEPTION 'boom'; END $$
         LANGUAGE plpgsql",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "CREATE TRIGGER boom BEFORE INSERT ON variant_stops
         FOR EACH STATEMENT EXECUTE FUNCTION boom()",
    )
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn loading_twice_changes_nothing(pool: PgPool) {
    let file = bytes(&mini_snapshot());
    assert_eq!(load(&pool, &file).await.unwrap(), LoadOutcome::Loaded);
    let before: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("SELECT loaded_at FROM network_snapshot")
            .fetch_one(&pool)
            .await
            .unwrap();
    let trips = count(&pool, "SELECT count(*) FROM planned_trips").await;
    assert_eq!(load(&pool, &file).await.unwrap(), LoadOutcome::Unchanged);
    let after: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("SELECT loaded_at FROM network_snapshot")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(before, after);
    assert_eq!(
        count(&pool, "SELECT count(*) FROM planned_trips").await,
        trips
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM network_snapshot").await,
        1
    );
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn two_concurrent_loads_give_the_same_rows(pool: PgPool) {
    let file = bytes(&mini_snapshot());
    let (first, second) = tokio::join!(load(&pool, &file), load(&pool, &file));
    let outcomes = [first.unwrap(), second.unwrap()];
    assert!(outcomes.contains(&LoadOutcome::Loaded));
    assert_eq!(count(&pool, "SELECT count(*) FROM lines").await, 5);
    assert_eq!(
        count(&pool, "SELECT count(*) FROM route_variants").await,
        10
    );
    assert_eq!(count(&pool, "SELECT count(*) FROM planned_trips").await, 45);
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_load_that_fails_halfway_leaves_the_previous_data_and_can_be_retried(pool: PgPool) {
    load(&pool, &bytes(&mini_snapshot())).await.unwrap();
    let original = color(&pool).await;
    fail_inserts_into_variant_stops(&pool).await;
    let next = bytes(&changed(mini_snapshot()));
    assert!(matches!(
        load(&pool, &next).await,
        Err(LoadError::Database(_))
    ));
    assert_eq!(color(&pool).await, original);
    assert_eq!(count(&pool, "SELECT count(*) FROM variant_stops").await, 30);
    sqlx::query("DROP TRIGGER boom ON variant_stops")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(load(&pool, &next).await.unwrap(), LoadOutcome::Loaded);
    assert_eq!(color(&pool).await, "#abcdef");
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_refused_snapshot_changes_nothing(pool: PgPool) {
    load(&pool, &bytes(&mini_snapshot())).await.unwrap();
    let original = color(&pool).await;
    let mut bad = changed(mini_snapshot());
    bad.schema_version = 9;
    assert!(matches!(
        load(&pool, &bytes(&bad)).await,
        Err(LoadError::Refused(_))
    ));
    assert_eq!(color(&pool).await, original);
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_file_that_cannot_be_parsed_is_refused_with_a_readable_problem(pool: PgPool) {
    match load(&pool, b"{ not json").await {
        Err(LoadError::Refused(problems)) => {
            assert_eq!(problems.len(), 1);
            assert!(!problems[0].how_to_fix.is_empty());
        }
        other => panic!("{other:?}"),
    }
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn absent_items_leave_service_and_return_when_present_again(pool: PgPool) {
    load(&pool, &bytes(&with_extra_variant())).await.unwrap();
    load(&pool, &bytes(&mini_without_timetables()))
        .await
        .unwrap();
    let service = |table: &'static str, id: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, bool>(&format!("SELECT in_service FROM {table} WHERE id = $1"))
                .bind(id)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };
    assert!(!service("stops", "extra").await);
    assert!(!service("route_variants", "S1-extra").await);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM variant_stops WHERE variant_id = 'S1-extra'"
        )
        .await,
        2
    );
    load(&pool, &bytes(&with_extra_variant())).await.unwrap();
    assert!(service("stops", "extra").await);
    assert!(service("route_variants", "S1-extra").await);
}

// 001b NET-040, NET-041, NET-025: arrivals load like departures.

/// Every arrival 30 seconds before its departure: valid, and different from `mini_snapshot`.
fn early_arrivals(mut snapshot: Snapshot) -> Snapshot {
    for table in &mut snapshot.timetables {
        for trip in &mut table.trips {
            trip.arrivals = trip.times.iter().map(|t| Some(t - 30)).collect();
        }
    }
    snapshot
}

async fn arrivals_equal_to(pool: &PgPool, offset: i32) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM stop_times WHERE arrival_elapsed_seconds = elapsed_seconds - $1",
    )
    .bind(offset)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn arrivals_are_stored_once_when_loaded_again_or_concurrently(pool: PgPool) {
    let file = bytes(&early_arrivals(mini_snapshot()));
    let (first, second) = tokio::join!(load(&pool, &file), load(&pool, &file));
    first.unwrap();
    second.unwrap();
    assert_eq!(load(&pool, &file).await.unwrap(), LoadOutcome::Unchanged);
    assert_eq!(count(&pool, "SELECT count(*) FROM stop_times").await, 135);
    assert_eq!(arrivals_equal_to(&pool, 30).await, 135);
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_load_that_fails_halfway_keeps_the_previous_arrivals(pool: PgPool) {
    load(&pool, &bytes(&mini_snapshot())).await.unwrap();
    sqlx::query(
        "CREATE FUNCTION boom() RETURNS trigger AS $$ BEGIN RAISE EXCEPTION 'boom'; END $$
         LANGUAGE plpgsql",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "CREATE TRIGGER boom BEFORE INSERT ON stop_times FOR EACH STATEMENT EXECUTE FUNCTION boom()",
    )
    .execute(&pool)
    .await
    .unwrap();
    let next = bytes(&early_arrivals(mini_snapshot()));
    assert!(matches!(
        load(&pool, &next).await,
        Err(LoadError::Database(_))
    ));
    assert_eq!(arrivals_equal_to(&pool, 0).await, 135);
    sqlx::query("DROP TRIGGER boom ON stop_times")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(load(&pool, &next).await.unwrap(), LoadOutcome::Loaded);
    assert_eq!(arrivals_equal_to(&pool, 30).await, 135);
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_reader_during_a_load_sees_all_old_or_all_new_arrivals(pool: PgPool) {
    use common::{Api, state};
    load(&pool, &bytes(&mini_snapshot())).await.unwrap();
    // Holds the load inside its transaction for a second, after the old stop times are deleted.
    sqlx::query(
        "CREATE FUNCTION slow() RETURNS trigger AS $$ BEGIN PERFORM pg_sleep(1); RETURN NULL; END $$
         LANGUAGE plpgsql",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "CREATE TRIGGER slow BEFORE INSERT ON stop_times FOR EACH STATEMENT EXECUTE FUNCTION slow()",
    )
    .execute(&pool)
    .await
    .unwrap();
    let api = Api::new(state(pool.clone()));
    let next = bytes(&early_arrivals(mini_snapshot()));
    let loading = load(&pool, &next);
    let reading = async {
        let mut seen = Vec::new();
        for _ in 0..12 {
            let reply = api.get("/api/v1/trips?line=S1&date=2026-11-10", &[]).await;
            let answer: contracts::network::TripsAnswer =
                serde_json::from_value(reply.json).unwrap();
            let offsets: std::collections::BTreeSet<i64> = answer
                .trips
                .iter()
                .flat_map(|t| &t.stop_times)
                .map(|s| (s.expected_at - s.arrival_at.unwrap()).num_seconds())
                .collect();
            assert_eq!(offsets.len(), 1, "a mix of two snapshots: {offsets:?}");
            seen.push(*offsets.first().unwrap());
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        }
        seen
    };
    let (loaded, seen) = tokio::join!(loading, reading);
    loaded.unwrap();
    assert_eq!(seen.first(), Some(&0), "{seen:?}");
    let latest = trips_offset(&api).await;
    assert_eq!(latest, 30);
}

async fn trips_offset(api: &common::Api) -> i64 {
    let reply = api.get("/api/v1/trips?line=S1&date=2026-11-10", &[]).await;
    let answer: contracts::network::TripsAnswer = serde_json::from_value(reply.json).unwrap();
    let stop = &answer.trips[0].stop_times[0];
    (stop.expected_at - stop.arrival_at.unwrap()).num_seconds()
}

/// 001b NET-041: rows written without an arrival, as 004's helpers write them or as an upgrade
/// leaves them until the next load, answer an unknown arrival and never the departure.
#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn stop_times_without_an_arrival_answer_null_and_keep_their_departure(pool: PgPool) {
    use common::{Api, state};
    load(&pool, &bytes(&mini_snapshot())).await.unwrap();
    sqlx::query("DELETE FROM stop_times WHERE planned_trip_id = 'S1-out.wd.1'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO stop_times (planned_trip_id, position, stop_id, elapsed_seconds)
         VALUES ('S1-out.wd.1', 1, 's1-a', 28800), ('S1-out.wd.1', 2, 'hub', 29100),
                ('S1-out.wd.1', 3, 's1-b', 29400)",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE stop_times SET arrival_elapsed_seconds = NULL WHERE planned_trip_id = 'S1-out.wd.2'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let api = Api::new(state(pool.clone()));
    let reply = api.get("/api/v1/trips?line=S1&date=2026-11-10", &[]).await;
    let answer: contracts::network::TripsAnswer = serde_json::from_value(reply.json).unwrap();
    for id in ["S1-out.wd.1", "S1-out.wd.2"] {
        let trip = answer
            .trips
            .iter()
            .find(|t| t.planned_trip_id == id)
            .unwrap();
        for stop in &trip.stop_times {
            assert_eq!(stop.arrival_local, None, "{id}");
            assert_eq!(stop.arrival_at, None, "{id}");
        }
        assert_eq!(
            trip.stop_times[0].expected_local.to_rfc3339(),
            if id == "S1-out.wd.1" {
                "2026-11-10T08:00:00+00:00"
            } else {
                "2026-11-10T09:00:00+00:00"
            }
        );
    }
}
