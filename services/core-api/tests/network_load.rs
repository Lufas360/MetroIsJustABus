//! NET-025, SC-006: a load is repeatable and all-or-nothing.

mod common;

use common::{
    count,
    network::{bytes, mini_snapshot, mini_without_timetables},
};
use core_api::network::{
    load::{LoadError, LoadOutcome, load},
    snapshot::{RouteVariant, Snapshot, Stop, VariantStop},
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

/// `mini_without_timetables` plus a stop and a variant the next snapshot can drop.
fn with_extra_variant() -> Snapshot {
    let mut snapshot = mini_without_timetables();
    snapshot.stops.push(Stop {
        id: "extra".into(),
        name: "Extra".into(),
        lat: Some(40.12),
        lon: Some(-8.42),
    });
    snapshot.variants.push(RouteVariant {
        id: "S1-extra".into(),
        line_id: "S1".into(),
        direction: "outbound".into(),
        shape: vec![[-8.42, 40.10], [-8.42, 40.12]],
        stops: vec![
            VariantStop {
                stop_id: "s1-a".into(),
                lat: Some(40.10),
                lon: Some(-8.42),
                relation: Some(1),
            },
            VariantStop {
                stop_id: "extra".into(),
                lat: Some(40.12),
                lon: Some(-8.42),
                relation: Some(1),
            },
        ],
    });
    snapshot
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
