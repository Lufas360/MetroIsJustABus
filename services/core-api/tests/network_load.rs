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

// ---------------------------------------------------------------------------------------------
// 005 T031: snapshot loads after staff edits (NED-008, NED-009, research R12). Written before
// migration 0010 and the load changes (T033, T037).

struct Operator {
    api: common::Api,
    token: String,
}

async fn operator(pool: &PgPool) -> Operator {
    let id = common::insert_account(
        pool,
        "operator@example.com",
        contracts::auth::Role::Operator,
        "a long password",
    )
    .await;
    Operator {
        api: common::Api::new(common::state(pool.clone())),
        token: common::bearer(id, contracts::auth::Role::Operator),
    }
}

impl Operator {
    async fn call(&self, method: &str, path: &str, body: serde_json::Value) -> common::Reply {
        self.api
            .call(
                method,
                path,
                &[("authorization", self.token.as_str())],
                Some(body),
            )
            .await
    }

    /// Sends a staff change and expects it to be applied.
    async fn apply(&self, method: &str, path: &str, body: serde_json::Value) {
        let reply = self.call(method, path, body).await;
        assert!(
            reply.status.is_success(),
            "{method} {path}: {} {}",
            reply.status,
            reply.json
        );
    }

    async fn version(&self, kind: &str, id: &str) -> i64 {
        let reply = self
            .api
            .get(
                &format!("/api/v1/admin/{kind}/{id}"),
                &[("authorization", self.token.as_str())],
            )
            .await;
        assert_eq!(reply.status, axum::http::StatusCode::OK, "{}", reply.json);
        reply.json["version"].as_i64().unwrap()
    }
}

fn staff_stop() -> serde_json::Value {
    serde_json::json!({ "id": "new-stop", "name": "New stop", "lat": 40.12, "lon": -8.42 })
}

/// A staff variant on S1 from `s1-a` to `to`, which sits at (40.12, -8.42).
fn staff_variant(id: &str, to: &str) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "line_id": "S1",
        "direction": "outbound",
        "stops": [
            { "stop_id": "s1-a", "lat": 40.10, "lon": -8.42 },
            { "stop_id": to, "lat": 40.12, "lon": -8.42 }
        ],
        "shape": [[-8.42, 40.10], [-8.42, 40.12]]
    })
}

fn refused(outcome: Result<LoadOutcome, LoadError>) -> Vec<String> {
    match outcome {
        Err(LoadError::Refused(problems)) => problems.iter().map(ToString::to_string).collect(),
        other => panic!("expected a refused snapshot, got {other:?}"),
    }
}

async fn loaded_hash(pool: &PgPool) -> String {
    sqlx::query_scalar("SELECT content_sha256 FROM network_snapshot")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_changed_snapshot_overwrites_its_items_and_keeps_staff_items(pool: PgPool) {
    load(&pool, &bytes(&mini_snapshot())).await.unwrap();
    let staff = operator(&pool).await;
    staff
        .apply(
            "PUT",
            "/api/v1/admin/stops/s1-a",
            serde_json::json!({ "name": "Staff name", "lat": 40.10, "lon": -8.42, "expected_version": 1 }),
        )
        .await;
    staff
        .apply("POST", "/api/v1/admin/stops", staff_stop())
        .await;
    staff
        .apply(
            "POST",
            "/api/v1/admin/variants",
            staff_variant("S1-new", "new-stop"),
        )
        .await;
    staff
        .apply(
            "POST",
            "/api/v1/admin/trips",
            serde_json::json!({
                "id": "S1-new.wd.1",
                "timetable_id": "S1.wd.official",
                "variant_id": "S1-new",
                "stop_times": [
                    { "position": 1, "departure_local_time": "09:00:00", "arrival_local_time": null },
                    { "position": 2, "departure_local_time": "09:05:00", "arrival_local_time": null }
                ]
            }),
        )
        .await;
    let audit = count(&pool, "SELECT count(*) FROM audit_log").await;

    assert_eq!(
        load(&pool, &bytes(&changed(mini_snapshot())))
            .await
            .unwrap(),
        LoadOutcome::Loaded
    );
    assert_eq!(color(&pool).await, "#abcdef");
    // The snapshot's values replace the staff edit of an item it contains (NED-009) ...
    let (name, origin): (String, String) =
        sqlx::query_as("SELECT name, origin FROM stops WHERE id = 's1-a'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!((name.as_str(), origin.as_str()), ("Stop s1-a", "snapshot"));
    // ... and items created by staff stay in service.
    for (table, id) in [
        ("stops", "new-stop"),
        ("route_variants", "S1-new"),
        ("planned_trips", "S1-new.wd.1"),
    ] {
        let (in_service, origin): (bool, String) = sqlx::query_as(&format!(
            "SELECT in_service, origin FROM {table} WHERE id = $1"
        ))
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(in_service, "{id}");
        assert_eq!(origin, "staff", "{id}");
    }
    // The overwritten staff edit stays in the audit log, and the load writes no entry.
    assert_eq!(count(&pool, "SELECT count(*) FROM audit_log").await, audit);
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_snapshot_retiring_a_stop_a_staff_variant_uses_is_refused_naming_both(pool: PgPool) {
    load(&pool, &bytes(&with_extra_variant())).await.unwrap();
    let staff = operator(&pool).await;
    staff
        .apply(
            "POST",
            "/api/v1/admin/variants",
            staff_variant("S1-staff", "extra"),
        )
        .await;
    let hash = loaded_hash(&pool).await;

    let problems = refused(load(&pool, &bytes(&mini_without_timetables())).await);
    assert!(
        problems
            .iter()
            .any(|p| p.contains("retires stop extra") && p.contains("variant S1-staff")),
        "{problems:?}"
    );
    // The previous network stays.
    assert_eq!(loaded_hash(&pool).await, hash);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM stops WHERE id = 'extra' AND in_service"
        )
        .await,
        1
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM route_variants WHERE id = 'S1-extra' AND in_service"
        )
        .await,
        1
    );
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn loading_the_same_snapshot_again_keeps_staff_edits(pool: PgPool) {
    let file = bytes(&mini_snapshot());
    load(&pool, &file).await.unwrap();
    let staff = operator(&pool).await;
    staff
        .apply(
            "PUT",
            "/api/v1/admin/stops/s1-a",
            serde_json::json!({ "name": "Staff name", "lat": 40.10, "lon": -8.42, "expected_version": 1 }),
        )
        .await;
    assert_eq!(load(&pool, &file).await.unwrap(), LoadOutcome::Unchanged);
    let name: String = sqlx::query_scalar("SELECT name FROM stops WHERE id = 's1-a'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(name, "Staff name");
    assert_eq!(staff.version("stops", "s1-a").await, 2);
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn an_edit_read_before_a_load_that_changed_the_item_is_outdated(pool: PgPool) {
    load(&pool, &bytes(&mini_snapshot())).await.unwrap();
    let staff = operator(&pool).await;
    // The five lines were seeded by migration 0002, so the first load already changed them.
    let s1 = staff.version("lines", "S1").await;
    let s2 = staff.version("lines", "S2").await;
    assert_eq!(staff.version("trips", "S1-out.wd.1").await, 1);
    let mut snapshot = changed(mini_snapshot());
    // A changed stop time of one trip bumps that trip, and only that trip.
    snapshot.timetables[0].trips[0].times[2] += 60;
    snapshot.timetables[0].trips[0].arrivals[2] = Some(snapshot.timetables[0].trips[0].times[2]);
    let changed_trip = snapshot.timetables[0].trips[0].id.clone();
    let other_trip = snapshot.timetables[0].trips[1].id.clone();
    load(&pool, &bytes(&snapshot)).await.unwrap();
    assert_eq!(staff.version("lines", "S1").await, s1 + 1);
    assert_eq!(staff.version("lines", "S2").await, s2);
    assert_eq!(staff.version("trips", &changed_trip).await, 2);
    assert_eq!(staff.version("trips", &other_trip).await, 1);

    let reply = staff
        .call(
            "PUT",
            "/api/v1/admin/lines/S1",
            serde_json::json!({ "code": "S1", "name": "Old read", "color": "#000001", "expected_version": s1 }),
        )
        .await;
    assert_eq!(
        reply.status,
        axum::http::StatusCode::CONFLICT,
        "{}",
        reply.json
    );
    assert_eq!(reply.json["error"], "version_conflict");
    assert_eq!(color(&pool).await, "#abcdef");
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_snapshot_bringing_back_a_timetable_a_staff_timetable_replaced_is_refused(pool: PgPool) {
    load(&pool, &bytes(&mini_snapshot())).await.unwrap();
    let staff = operator(&pool).await;
    for trip in ["S1-out.wd.1", "S1-out.wd.2", "S1-in.wd.3"] {
        staff
            .apply(
                "POST",
                &format!("/api/v1/admin/trips/{trip}/retire"),
                serde_json::json!({ "expected_version": 1 }),
            )
            .await;
    }
    staff
        .apply(
            "POST",
            "/api/v1/admin/timetables/S1.wd.official/retire",
            serde_json::json!({ "expected_version": 1 }),
        )
        .await;
    // The partial unique index lets staff replace the retired timetable.
    staff
        .apply(
            "POST",
            "/api/v1/admin/timetables",
            serde_json::json!({
                "id": "S1.wd.staff",
                "line_id": "S1",
                "day_type": "working_day",
                "kind": "official",
                "valid_from": "2026-11-01"
            }),
        )
        .await;
    let hash = loaded_hash(&pool).await;

    let problems = refused(load(&pool, &bytes(&changed(mini_snapshot()))).await);
    assert!(
        problems
            .iter()
            .any(|p| p.contains("S1.wd.staff") && p.contains("S1.wd.official")),
        "{problems:?}"
    );
    assert_eq!(loaded_hash(&pool).await, hash);
    assert_eq!(color(&pool).await, "#000000");
    let in_service: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM timetables WHERE line_id = 'S1' AND day_type = 'working_day' AND in_service",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(in_service, ["S1.wd.staff"]);
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_snapshot_that_breaks_a_staff_trip_on_one_of_its_variants_is_refused(pool: PgPool) {
    load(&pool, &bytes(&mini_snapshot())).await.unwrap();
    let staff = operator(&pool).await;
    staff
        .apply(
            "POST",
            "/api/v1/admin/trips",
            serde_json::json!({
                "id": "S1-out.wd.9",
                "timetable_id": "S1.wd.official",
                "variant_id": "S1-out",
                "stop_times": [
                    { "position": 1, "departure_local_time": "12:00:00", "arrival_local_time": null },
                    { "position": 2, "departure_local_time": "12:05:00", "arrival_local_time": null },
                    { "position": 3, "departure_local_time": "12:10:00", "arrival_local_time": null }
                ]
            }),
        )
        .await;
    // The next snapshot shortens S1-out to two stops, and its own trips with it.
    let mut snapshot = mini_snapshot();
    let variant = snapshot
        .variants
        .iter_mut()
        .find(|v| v.id == "S1-out")
        .unwrap();
    variant.stops.truncate(2);
    variant.shape.truncate(2);
    for table in &mut snapshot.timetables {
        for trip in table.trips.iter_mut().filter(|t| t.variant_id == "S1-out") {
            trip.times.truncate(2);
            trip.arrivals.truncate(2);
        }
    }
    let hash = loaded_hash(&pool).await;
    let problems = refused(load(&pool, &bytes(&snapshot)).await);
    assert!(
        problems.iter().any(|p| p.contains("S1-out.wd.9")),
        "{problems:?}"
    );
    assert_eq!(loaded_hash(&pool).await, hash);
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_staff_trip_follows_a_stop_the_snapshot_replaces_on_its_variant(pool: PgPool) {
    load(&pool, &bytes(&mini_snapshot())).await.unwrap();
    let staff = operator(&pool).await;
    staff
        .apply(
            "POST",
            "/api/v1/admin/trips",
            serde_json::json!({
                "id": "S1-out.wd.9",
                "timetable_id": "S1.wd.official",
                "variant_id": "S1-out",
                "stop_times": [
                    { "position": 1, "departure_local_time": "12:00:00", "arrival_local_time": null },
                    { "position": 2, "departure_local_time": "12:05:00", "arrival_local_time": null },
                    { "position": 3, "departure_local_time": "12:10:00", "arrival_local_time": null }
                ]
            }),
        )
        .await;
    // The next snapshot serves a new stop, `hub2`, in place of `hub` on S1-out.
    let mut snapshot = mini_snapshot();
    let mut hub2 = snapshot.stops[0].clone();
    hub2.id = "hub2".into();
    snapshot.stops.push(hub2);
    let variant = snapshot
        .variants
        .iter_mut()
        .find(|v| v.id == "S1-out")
        .unwrap();
    variant.stops[1].stop_id = "hub2".into();
    load(&pool, &bytes(&snapshot)).await.unwrap();
    let stops: Vec<String> = sqlx::query_scalar(
        "SELECT stop_id FROM stop_times WHERE planned_trip_id = 'S1-out.wd.9' ORDER BY position",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(stops, ["s1-a", "hub2", "s1-b"]);
}
