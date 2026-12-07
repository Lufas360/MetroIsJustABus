//! 005 T030: staff network editing through the HTTP routes (Story 4; NED-001 to NED-010; SC-007,
//! SC-008; quickstart section 6). Written before migration 0010 and `network::edit`
//! (T033 to T039), so every test here first failed on the missing routes.

mod common;

use axum::http::StatusCode;
use common::{
    Api, Reply, audit_rows, bearer, count, insert_account,
    live::{MONDAY, S1_TRIP, at, load_network, run::stop},
    state,
};
use contracts::{auth::Role, telemetry::StopEventKind::Departure};
use serde_json::{Value, json};
use sqlx::PgPool;

struct Staff {
    api: Api,
    token: String,
    admin: String,
}

async fn staff(pool: &PgPool) -> Staff {
    load_network(pool).await;
    let operator = insert_account(
        pool,
        "operator@example.com",
        Role::Operator,
        "a long password",
    )
    .await;
    let admin = insert_account(pool, "admin@example.com", Role::Admin, "a long password").await;
    Staff {
        api: Api::new(state(pool.clone())),
        token: bearer(operator, Role::Operator),
        admin: bearer(admin, Role::Admin),
    }
}

impl Staff {
    fn auth(&self) -> [(&str, &str); 1] {
        [("authorization", self.token.as_str())]
    }

    async fn create(&self, kind: &str, body: Value) -> Reply {
        self.api
            .call(
                "POST",
                &format!("/api/v1/admin/{kind}"),
                &self.auth(),
                Some(body),
            )
            .await
    }

    async fn read(&self, kind: &str, id: &str) -> Reply {
        self.api
            .get(&format!("/api/v1/admin/{kind}/{id}"), &self.auth())
            .await
    }

    async fn edit(&self, kind: &str, id: &str, body: Value) -> Reply {
        self.api
            .call(
                "PUT",
                &format!("/api/v1/admin/{kind}/{id}"),
                &self.auth(),
                Some(body),
            )
            .await
    }

    async fn retire(&self, kind: &str, id: &str, version: i64) -> Reply {
        self.api
            .call(
                "POST",
                &format!("/api/v1/admin/{kind}/{id}/retire"),
                &self.auth(),
                Some(json!({ "expected_version": version })),
            )
            .await
    }

    /// Retires an item at its current version and expects it to work.
    async fn retire_now(&self, kind: &str, id: &str) {
        let version = self.read(kind, id).await.json["version"].as_i64().unwrap();
        let reply = self.retire(kind, id, version).await;
        assert_eq!(reply.status, StatusCode::OK, "{kind} {id}: {}", reply.json);
    }

    async fn public(&self, path: &str) -> Reply {
        self.api.get(path, &[]).await
    }
}

/// The values of an item, as an edit body with `expected_version`.
fn edit_body(item: &Value, changes: Value) -> Value {
    let mut body = item.clone();
    let map = body.as_object_mut().unwrap();
    for field in ["id", "origin", "in_service", "version"] {
        map.remove(field);
    }
    map.insert("expected_version".into(), item["version"].clone());
    for (name, value) in changes.as_object().unwrap() {
        map.insert(name.clone(), value.clone());
    }
    body
}

/// `(id, item_kind, item_id, action, before, after)` of a `network_edits` row.
type EditRecord = (i64, String, String, String, Option<Value>, Option<Value>);

/// An RFC 3339 time as one spelling, so `Z` and `+00:00` compare equal.
fn instant(value: &Value) -> String {
    chrono::DateTime::parse_from_rfc3339(value.as_str().expect("a time"))
        .expect("RFC 3339")
        .to_rfc3339()
}

fn new_stop() -> Value {
    json!({ "id": "new-stop", "name": "New stop", "lat": 40.12, "lon": -8.42 })
}

fn new_variant() -> Value {
    json!({
        "id": "S1-new",
        "line_id": "S1",
        "direction": "outbound",
        "stops": [
            { "stop_id": "s1-a", "lat": 40.10, "lon": -8.42 },
            { "stop_id": "new-stop", "lat": 40.12, "lon": -8.42 }
        ],
        "shape": [[-8.42, 40.10], [-8.42, 40.12]]
    })
}

fn new_trip() -> Value {
    json!({
        "id": "S1-new.wd.1",
        "timetable_id": "S1.wd.official",
        "variant_id": "S1-new",
        "stop_times": [
            { "position": 1, "departure_local_time": "09:00:00", "arrival_local_time": null },
            { "position": 2, "departure_local_time": "09:05:00", "arrival_local_time": "09:04:00" }
        ]
    })
}

/// `S1-out.wd.1`'s stop times, shifted by ten minutes: 08:10, 08:15, 08:20.
fn shifted_times() -> Value {
    json!([
        { "position": 1, "departure_local_time": "08:10:00", "arrival_local_time": "08:10:00" },
        { "position": 2, "departure_local_time": "08:15:00", "arrival_local_time": "08:14:30" },
        { "position": 3, "departure_local_time": "08:20:00", "arrival_local_time": "08:20:00" }
    ])
}

/// Everything a refused edit must leave alone: the stored network, the edit record and the
/// audit log (SC-007).
async fn state_digest(pool: &PgPool) -> Vec<i64> {
    let mut digest = Vec::new();
    for sql in [
        "SELECT count(*) FROM lines WHERE in_service",
        "SELECT count(*) FROM stops WHERE in_service",
        "SELECT count(*) FROM route_variants WHERE in_service",
        "SELECT count(*) FROM timetables WHERE in_service",
        "SELECT count(*) FROM planned_trips WHERE in_service",
        "SELECT count(*) FROM variant_stops",
        "SELECT coalesce(sum(elapsed_seconds), 0) FROM stop_times",
        "SELECT coalesce(sum(arrival_elapsed_seconds), 0) FROM stop_times",
        "SELECT coalesce(sum(version), 0) FROM lines",
        "SELECT coalesce(sum(version), 0) FROM stops",
        "SELECT coalesce(sum(version), 0) FROM route_variants",
        "SELECT coalesce(sum(version), 0) FROM timetables",
        "SELECT coalesce(sum(version), 0) FROM planned_trips",
        "SELECT count(*) FROM network_edits",
        "SELECT count(*) FROM audit_log",
    ] {
        digest.push(count(pool, sql).await);
    }
    digest
}

fn assert_validation_failed(reply: &Reply, mentions: &str) {
    assert_eq!(
        reply.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        reply.json
    );
    assert_eq!(reply.json["error"], "validation_failed", "{}", reply.json);
    let problems = reply.json["problems"].as_array().unwrap();
    assert!(!problems.is_empty());
    for problem in problems {
        for field in ["failed", "why", "how_to_fix"] {
            assert!(problem[field].as_str().is_some_and(|t| !t.is_empty()));
        }
    }
    assert!(
        problems
            .iter()
            .any(|p| p["failed"].as_str().unwrap().contains(mentions)),
        "no problem mentions {mentions:?}: {}",
        reply.json
    );
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_stop_and_a_variant_through_it_are_created_audited_and_shown(pool: PgPool) {
    let staff = staff(&pool).await;
    let stop = staff.create("stops", new_stop()).await;
    assert_eq!(stop.status, StatusCode::CREATED, "{}", stop.json);
    assert_eq!(stop.json["origin"], "staff");
    assert_eq!(stop.json["version"], 1);
    assert_eq!(stop.json["in_service"], true);
    let variant = staff.create("variants", new_variant()).await;
    assert_eq!(variant.status, StatusCode::CREATED, "{}", variant.json);
    assert_eq!(variant.json["stops"], new_variant()["stops"]);
    let trip = staff.create("trips", new_trip()).await;
    assert_eq!(trip.status, StatusCode::CREATED, "{}", trip.json);
    assert_eq!(trip.json["stop_times"], new_trip()["stop_times"]);

    let shown = staff.public("/api/v1/stops/new-stop").await;
    assert_eq!(shown.status, StatusCode::OK);
    assert_eq!(shown.json["lines"], json!(["S1"]));
    let line = staff.public("/api/v1/lines/S1").await;
    let variants = line.json["variants"].as_array().unwrap();
    let created = variants.iter().find(|v| v["id"] == "S1-new").unwrap();
    assert_eq!(created["origin_stop_id"], "s1-a");
    assert_eq!(created["destination_stop_id"], "new-stop");
    let answer = staff
        .public(&format!("/api/v1/trips/S1-new.wd.1?date={MONDAY}"))
        .await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.json);
    let times = &answer.json["trip"]["stop_times"];
    assert_eq!(
        instant(&times[0]["expected_local"]),
        instant(&json!("2026-11-16T09:00:00+00:00"))
    );
    assert_eq!(times[0]["arrival_local"], Value::Null);
    assert_eq!(times[1]["stop_id"], "new-stop");
    assert_eq!(
        instant(&times[1]["arrival_local"]),
        instant(&json!("2026-11-16T09:04:00+00:00"))
    );

    let audit = audit_rows(&pool).await;
    let kinds: Vec<_> = audit
        .iter()
        .map(|row| (row.kind.as_str(), row.subject_kind.as_deref()))
        .collect();
    assert_eq!(
        kinds,
        [
            ("network_item_created", Some("stop")),
            ("network_item_created", Some("variant")),
            ("network_item_created", Some("trip")),
        ]
    );
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_sixth_line_is_accepted_and_one_of_the_five_can_be_retired(pool: PgPool) {
    let staff = staff(&pool).await;
    let line = staff
        .create(
            "lines",
            json!({ "id": "L6", "code": "L6", "name": "Linha 6", "color": "#123456" }),
        )
        .await;
    assert_eq!(line.status, StatusCode::CREATED, "{}", line.json);
    let lines = staff.public("/api/v1/lines").await;
    assert!(
        lines
            .json
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["id"] == "L6")
    );

    // A line still used answers in_use with its variants and timetables (NED-004).
    // The five lines were seeded by migration 0002, so the first load already changed them.
    let version = staff.read("lines", "U3").await.json["version"]
        .as_i64()
        .unwrap();
    let refused = staff.retire("lines", "U3", version).await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.json);
    assert_eq!(refused.json["error"], "in_use");
    let used_by = refused.json["used_by"].as_array().unwrap();
    assert!(used_by.contains(&json!({ "kind": "variant", "id": "U3-out" })));
    assert!(used_by.contains(&json!({ "kind": "timetable", "id": "U3.wd.official" })));

    for (_, code, _) in common::network::DAY_TYPES {
        for trip in [
            format!("U3-out.{code}.1"),
            format!("U3-out.{code}.2"),
            format!("U3-in.{code}.3"),
        ] {
            staff.retire_now("trips", &trip).await;
        }
        staff
            .retire_now("timetables", &format!("U3.{code}.official"))
            .await;
    }
    staff.retire_now("variants", "U3-out").await;
    staff.retire_now("variants", "U3-in").await;
    staff.retire_now("lines", "U3").await;

    let lines = staff.public("/api/v1/lines").await;
    assert!(
        !lines
            .json
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["id"] == "U3")
    );
    assert_eq!(
        staff.public("/api/v1/lines/U3").await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        staff
            .public(&format!("/api/v1/trips?line=U3&date={MONDAY}"))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    // Retired, not deleted: the item keeps its id and staff can still read it (NED-002).
    let kept = staff.read("lines", "U3").await;
    assert_eq!(kept.status, StatusCode::OK);
    assert_eq!(kept.json["in_service"], false);
    assert_eq!(
        staff
            .public(&format!("/api/v1/trips/U3-out.wd.1?date={MONDAY}"))
            .await
            .status,
        StatusCode::GONE
    );
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_trip_time_edit_is_shown_and_stored_stop_events_keep_their_times(pool: PgPool) {
    let staff = staff(&pool).await;
    let now = at("2026-11-16T08:10:00Z");
    stop(
        &pool,
        "bus-01",
        1,
        S1_TRIP,
        "s1-a",
        Departure,
        at("2026-11-16T08:03:20Z"),
        now,
    )
    .await;
    let events = || async {
        sqlx::query_as::<
            _,
            (
                Option<i32>,
                Option<chrono::DateTime<chrono::Utc>>,
                Option<i32>,
            ),
        >(
            "SELECT stop_position, scheduled_at, delay_seconds FROM stop_events
             WHERE dated_trip_id = $1 ORDER BY sequence",
        )
        .bind(S1_TRIP)
        .fetch_all(&pool)
        .await
        .unwrap()
    };
    let before = events().await;
    assert_eq!(before.len(), 1);
    let delays_before = count(&pool, "SELECT count(*) FROM trip_delay_log").await;

    let item = staff.read("trips", "S1-out.wd.1").await;
    assert_eq!(item.status, StatusCode::OK, "{}", item.json);
    assert_eq!(item.json["origin"], "snapshot");
    let reply = staff
        .edit(
            "trips",
            "S1-out.wd.1",
            edit_body(&item.json, json!({ "stop_times": shifted_times() })),
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
    assert_eq!(reply.json["version"], 2);
    assert_eq!(reply.json["stop_times"], shifted_times());

    let answer = staff
        .public(&format!("/api/v1/trips/S1-out.wd.1?date={MONDAY}"))
        .await;
    let times = &answer.json["trip"]["stop_times"];
    assert_eq!(
        instant(&times[0]["expected_local"]),
        instant(&json!("2026-11-16T08:10:00+00:00"))
    );
    assert_eq!(
        instant(&times[1]["arrival_local"]),
        instant(&json!("2026-11-16T08:14:30+00:00"))
    );
    assert_eq!(
        instant(&times[2]["expected_local"]),
        instant(&json!("2026-11-16T08:20:00+00:00"))
    );
    // SC-008: the stored event keeps the scheduled time it was compared with.
    assert_eq!(events().await, before);
    assert_eq!(
        count(&pool, "SELECT count(*) FROM trip_delay_log").await,
        delays_before
    );
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_stop_time_after_36_hours_is_refused(pool: PgPool) {
    let staff = staff(&pool).await;
    let item = staff.read("trips", "S1-out.wd.1").await.json;
    let before = state_digest(&pool).await;
    let late = json!([
        { "position": 1, "departure_local_time": "35:50:00", "arrival_local_time": null },
        { "position": 2, "departure_local_time": "35:55:00", "arrival_local_time": null },
        { "position": 3, "departure_local_time": "36:00:01", "arrival_local_time": null }
    ]);
    let reply = staff
        .edit(
            "trips",
            "S1-out.wd.1",
            edit_body(&item, json!({ "stop_times": late })),
        )
        .await;
    assert_validation_failed(&reply, "S1-out.wd.1");
    for malformed in ["8:00", "08:60:00", "08:00:00.5", "-1:00:00"] {
        let times = json!([
            { "position": 1, "departure_local_time": malformed, "arrival_local_time": null },
            { "position": 2, "departure_local_time": "09:00:00", "arrival_local_time": null },
            { "position": 3, "departure_local_time": "09:10:00", "arrival_local_time": null }
        ]);
        let reply = staff
            .edit(
                "trips",
                "S1-out.wd.1",
                edit_body(&item, json!({ "stop_times": times })),
            )
            .await;
        assert_eq!(
            reply.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{malformed}"
        );
        assert_eq!(reply.json["error"], "invalid_request", "{malformed}");
    }
    assert_eq!(state_digest(&pool).await, before);
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn every_001_and_001b_check_refuses_a_bad_edit_and_changes_nothing(pool: PgPool) {
    let staff = staff(&pool).await;
    let trip = staff.read("trips", "S1-out.wd.1").await.json;
    let variant = staff.read("variants", "S1-out").await.json;
    let times = |list: [(&str, Option<&str>); 3]| {
        Value::Array(
            list.iter()
                .enumerate()
                .map(|(index, (departure, arrival))| {
                    json!({
                        "position": index + 1,
                        "departure_local_time": departure,
                        "arrival_local_time": arrival,
                    })
                })
                .collect(),
        )
    };
    let before = state_digest(&pool).await;
    let cases: Vec<(&str, Reply, &str)> = vec![
        (
            "stop outside the area",
            staff
                .create(
                    "stops",
                    json!({ "id": "far", "name": "Far", "lat": 41.5, "lon": -8.42 }),
                )
                .await,
            "far",
        ),
        (
            "stop far from the shape",
            staff
                .create(
                    "variants",
                    json!({
                        "id": "S1-bent",
                        "line_id": "S1",
                        "direction": "outbound",
                        "stops": [
                            { "stop_id": "s1-a", "lat": 40.10, "lon": -8.42 },
                            { "stop_id": "hub", "lat": 40.15, "lon": -8.35 }
                        ],
                        "shape": [[-8.42, 40.10], [-8.42, 40.15]]
                    }),
                )
                .await,
            "hub",
        ),
        (
            "variant with one stop",
            staff
                .create(
                    "variants",
                    json!({
                        "id": "S1-one",
                        "line_id": "S1",
                        "direction": "outbound",
                        "stops": [{ "stop_id": "s1-a", "lat": 40.10, "lon": -8.42 }],
                        "shape": [[-8.42, 40.10], [-8.42, 40.12]]
                    }),
                )
                .await,
            "S1-one",
        ),
        (
            "variant of an unknown line",
            staff
                .create(
                    "variants",
                    with(new_variant(), json!({ "line_id": "X9" })),
                )
                .await,
            "X9",
        ),
        (
            "times going backwards",
            staff
                .edit(
                    "trips",
                    "S1-out.wd.1",
                    edit_body(
                        &trip,
                        json!({ "stop_times": times([("08:00:00", None), ("07:55:00", None), ("08:10:00", None)]) }),
                    ),
                )
                .await,
            "S1-out.wd.1",
        ),
        (
            "an arrival after its departure",
            staff
                .edit(
                    "trips",
                    "S1-out.wd.1",
                    edit_body(
                        &trip,
                        json!({ "stop_times": times([("08:00:00", None), ("08:05:00", Some("08:06:00")), ("08:10:00", None)]) }),
                    ),
                )
                .await,
            "S1-out.wd.1",
        ),
        (
            "a time missing for a stop",
            staff
                .edit(
                    "trips",
                    "S1-out.wd.1",
                    edit_body(
                        &trip,
                        json!({ "stop_times": [
                            { "position": 1, "departure_local_time": "08:00:00", "arrival_local_time": null },
                            { "position": 2, "departure_local_time": "08:05:00", "arrival_local_time": null }
                        ] }),
                    ),
                )
                .await,
            "S1-out.wd.1",
        ),
        (
            "a trip on an unknown variant",
            staff
                .create(
                    "trips",
                    with(new_trip(), json!({ "variant_id": "nope" })),
                )
                .await,
            "nope",
        ),
        (
            "a trip of another line's timetable",
            staff
                .create(
                    "trips",
                    json!({
                        "id": "S2-x.wd.1",
                        "timetable_id": "S2.wd.official",
                        "variant_id": "S1-out",
                        "stop_times": times([("08:00:00", None), ("08:05:00", None), ("08:10:00", None)])
                    }),
                )
                .await,
            "S2-x.wd.1",
        ),
        (
            "a second timetable for one line, day type and kind",
            staff
                .create(
                    "timetables",
                    json!({
                        "id": "S1.wd.again",
                        "line_id": "S1",
                        "day_type": "working_day",
                        "kind": "official",
                        "valid_from": "2026-09-10"
                    }),
                )
                .await,
            "S1.wd.again",
        ),
        (
            "a line code already used",
            staff
                .create(
                    "lines",
                    json!({ "id": "S1-bis", "code": "S1", "name": "Copy", "color": "#000000" }),
                )
                .await,
            "S1",
        ),
        (
            "a stop moved outside the area",
            staff
                .edit(
                    "stops",
                    "hub",
                    edit_body(
                        &staff.read("stops", "hub").await.json,
                        json!({ "lat": 41.0, "lon": -8.35 }),
                    ),
                )
                .await,
            "hub",
        ),
        (
            "a snapshot variant given a position no source supports",
            staff
                .edit(
                    "variants",
                    "S1-out",
                    edit_body(
                        &variant,
                        json!({ "stops": [
                            { "stop_id": "s1-a", "lat": 40.10, "lon": -8.42 },
                            { "stop_id": "hub", "lat": 40.1501, "lon": -8.35 },
                            { "stop_id": "s1-b", "lat": 40.20, "lon": -8.42 }
                        ] }),
                    ),
                )
                .await,
            "hub",
        ),
    ];
    for (case, reply, mentions) in &cases {
        assert_eq!(
            reply.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{case}: {}",
            reply.json
        );
        assert_validation_failed(reply, mentions);
    }
    // SC-007: nothing stored, nothing audited.
    assert_eq!(state_digest(&pool).await, before);
}

/// `value` with some fields replaced.
fn with(mut value: Value, changes: Value) -> Value {
    for (name, change) in changes.as_object().unwrap() {
        value[name] = change.clone();
    }
    value
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn malformed_bodies_ids_and_moves_are_invalid_requests(pool: PgPool) {
    let staff = staff(&pool).await;
    let before = state_digest(&pool).await;
    for id in ["", ".", "..", "has space", "ümlaut", "a/b", &"x".repeat(65)] {
        let reply = staff
            .create(
                "stops",
                json!({ "id": id, "name": "Bad", "lat": 40.12, "lon": -8.42 }),
            )
            .await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{id:?}");
        assert_eq!(reply.json["error"], "invalid_request", "{id:?}");
    }
    for body in [
        json!({ "id": "v", "line_id": "S1", "direction": "sideways", "stops": [], "shape": [] }),
        json!({ "id": "t", "line_id": "S1", "day_type": "holiday", "kind": "official", "valid_from": "2026-09-10" }),
        json!({ "name": "no id", "lat": 40.12, "lon": -8.42 }),
    ] {
        let kind = if body.get("direction").is_some() {
            "variants"
        } else if body.get("day_type").is_some() {
            "timetables"
        } else {
            "stops"
        };
        let reply = staff.create(kind, body.clone()).await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(reply.json["error"], "invalid_request", "{body}");
    }
    // NET-021: a trip that moves to another variant or timetable gets a new identifier.
    let trip = staff.read("trips", "S1-out.wd.1").await.json;
    for change in [
        json!({ "variant_id": "S1-in" }),
        json!({ "timetable_id": "S1.sa.official" }),
    ] {
        let reply = staff
            .edit("trips", "S1-out.wd.1", edit_body(&trip, change.clone()))
            .await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{change}");
        assert_eq!(reply.json["error"], "invalid_request", "{change}");
    }
    let table = staff.read("timetables", "S1.wd.official").await.json;
    let reply = staff
        .edit(
            "timetables",
            "S1.wd.official",
            edit_body(&table, json!({ "day_type": "saturday" })),
        )
        .await;
    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reply.json["error"], "invalid_request");
    for (kind, id) in [("stops", "nope"), ("lines", "nope"), ("trips", "nope")] {
        assert_eq!(staff.read(kind, id).await.status, StatusCode::NOT_FOUND);
        assert_eq!(
            staff.retire(kind, id, 1).await.status,
            StatusCode::NOT_FOUND
        );
    }
    let reply = staff
        .edit(
            "stops",
            "nope",
            json!({ "name": "x", "lat": 40.12, "lon": -8.42, "expected_version": 1 }),
        )
        .await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    assert_eq!(state_digest(&pool).await, before);

    let dotted = with(new_stop(), json!({ "id": "stop.1" }));
    assert_eq!(
        staff.create("stops", dotted).await.status,
        StatusCode::CREATED
    );
    assert_eq!(staff.read("stops", "stop.1").await.status, StatusCode::OK);
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn retiring_an_item_in_use_lists_its_users(pool: PgPool) {
    let staff = staff(&pool).await;
    let before = state_digest(&pool).await;
    let stop = staff.retire("stops", "hub", 1).await;
    assert_eq!(stop.status, StatusCode::CONFLICT, "{}", stop.json);
    assert_eq!(stop.json["error"], "in_use");
    let used_by = stop.json["used_by"].as_array().unwrap();
    assert_eq!(used_by.len(), 10, "{}", stop.json);
    assert!(used_by.contains(&json!({ "kind": "variant", "id": "S1-out" })));
    let table = staff.retire("timetables", "S1.wd.official", 1).await;
    assert_eq!(table.status, StatusCode::CONFLICT);
    assert_eq!(
        table.json["used_by"],
        json!([
            { "kind": "trip", "id": "S1-in.wd.3" },
            { "kind": "trip", "id": "S1-out.wd.1" },
            { "kind": "trip", "id": "S1-out.wd.2" }
        ])
    );
    let variant = staff.retire("variants", "S1-in", 1).await;
    assert_eq!(variant.status, StatusCode::CONFLICT);
    assert_eq!(variant.json["used_by"].as_array().unwrap().len(), 3);
    assert_eq!(state_digest(&pool).await, before);

    // Once its trips are retired, the variant can go, and retiring it again writes nothing.
    for code in ["wd", "sa", "sh"] {
        staff.retire_now("trips", &format!("S1-in.{code}.3")).await;
    }
    staff.retire_now("variants", "S1-in").await;
    let edits = count(&pool, "SELECT count(*) FROM network_edits").await;
    let again = staff.retire("variants", "S1-in", 1).await;
    assert_eq!(again.status, StatusCode::OK);
    assert_eq!(again.json["in_service"], false);
    assert_eq!(
        count(&pool, "SELECT count(*) FROM network_edits").await,
        edits
    );
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_stale_version_conflicts_and_a_repeat_writes_nothing(pool: PgPool) {
    let staff = staff(&pool).await;
    let item = staff.read("stops", "s1-a").await.json;
    let renamed = edit_body(&item, json!({ "name": "Renamed" }));
    let first = staff.edit("stops", "s1-a", renamed.clone()).await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.json);
    assert_eq!(first.json["version"], 2);
    let edits = count(&pool, "SELECT count(*) FROM network_edits").await;
    let audit = count(&pool, "SELECT count(*) FROM audit_log").await;

    // The same request again: already applied, nothing written (NED-008).
    let repeat = staff.edit("stops", "s1-a", renamed).await;
    assert_eq!(repeat.status, StatusCode::OK);
    assert_eq!(repeat.json["version"], 2);
    // A second operator saving other values from the same version is refused as outdated.
    let other = staff
        .edit(
            "stops",
            "s1-a",
            edit_body(&item, json!({ "name": "Other" })),
        )
        .await;
    assert_eq!(other.status, StatusCode::CONFLICT, "{}", other.json);
    assert_eq!(other.json["error"], "version_conflict");
    assert_eq!(other.json["current"]["name"], "Renamed");
    assert_eq!(other.json["current"]["version"], 2);
    assert_eq!(
        staff.retire("stops", "new-stop-none", 1).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM network_edits").await,
        edits
    );
    assert_eq!(count(&pool, "SELECT count(*) FROM audit_log").await, audit);
    assert_eq!(
        staff.public("/api/v1/stops/s1-a").await.json["name"],
        "Renamed"
    );
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn creating_an_existing_id_is_a_repeat_or_a_conflict(pool: PgPool) {
    let staff = staff(&pool).await;
    assert_eq!(
        staff.create("stops", new_stop()).await.status,
        StatusCode::CREATED
    );
    let edits = count(&pool, "SELECT count(*) FROM network_edits").await;
    let repeat = staff.create("stops", new_stop()).await;
    assert_eq!(repeat.status, StatusCode::OK, "{}", repeat.json);
    assert_eq!(repeat.json["version"], 1);
    let other = staff
        .create(
            "stops",
            json!({ "id": "new-stop", "name": "Other", "lat": 40.12, "lon": -8.42 }),
        )
        .await;
    assert_eq!(other.status, StatusCode::CONFLICT);
    assert_eq!(other.json["error"], "already_exists");
    // An id from the snapshot is never taken over by a create, and a retired id is never reused.
    let snapshot_id = staff
        .create(
            "stops",
            json!({ "id": "s1-a", "name": "Stop s1-a", "lat": 40.10, "lon": -8.42 }),
        )
        .await;
    assert_eq!(snapshot_id.status, StatusCode::CONFLICT);
    assert_eq!(snapshot_id.json["error"], "already_exists");
    staff.retire_now("stops", "new-stop").await;
    let reused = staff
        .create(
            "stops",
            json!({ "id": "new-stop", "name": "Again", "lat": 40.12, "lon": -8.42 }),
        )
        .await;
    assert_eq!(reused.status, StatusCode::CONFLICT);
    assert_eq!(reused.json["error"], "already_exists");
    assert_eq!(
        count(&pool, "SELECT count(*) FROM network_edits").await,
        edits + 1
    );
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_reader_during_edits_sees_all_of_an_edit_or_none(pool: PgPool) {
    let staff = staff(&pool).await;
    let early = json!([
        { "position": 1, "departure_local_time": "08:00:00", "arrival_local_time": "08:00:00" },
        { "position": 2, "departure_local_time": "08:05:00", "arrival_local_time": "08:05:00" },
        { "position": 3, "departure_local_time": "08:10:00", "arrival_local_time": "08:10:00" }
    ]);
    let late = shifted_times();
    let first_departures = |answer: &Value| -> Vec<String> {
        answer["trip"]["stop_times"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| instant(&t["expected_local"]))
            .collect()
    };
    let path = format!("/api/v1/trips/S1-out.wd.1?date={MONDAY}");
    let whole_early = first_departures(&staff.public(&path).await.json);
    for round in 0..12 {
        let times = if round % 2 == 0 { &late } else { &early };
        let current = staff.read("trips", "S1-out.wd.1").await.json;
        let body = edit_body(&current, json!({ "stop_times": times }));
        let (edit, a, b, c) = tokio::join!(
            staff.edit("trips", "S1-out.wd.1", body),
            staff.public(&path),
            staff.public(&path),
            staff.public(&path),
        );
        assert_eq!(edit.status, StatusCode::OK, "{}", edit.json);
        for read in [a, b, c] {
            let seen = first_departures(&read.json);
            let whole_late: Vec<String> = [
                "2026-11-16T08:10:00+00:00",
                "2026-11-16T08:15:00+00:00",
                "2026-11-16T08:20:00+00:00",
            ]
            .iter()
            .map(|t| instant(&json!(t)))
            .collect();
            assert!(
                seen == whole_early || seen == whole_late,
                "round {round}: a reader saw part of an edit: {seen:?}"
            );
        }
    }
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn each_applied_edit_has_one_audit_entry_and_one_full_edit_record(pool: PgPool) {
    let staff = staff(&pool).await;
    let created = staff.create("stops", new_stop()).await.json;
    let edited = staff
        .edit(
            "stops",
            "new-stop",
            edit_body(&created, json!({ "name": "Renamed stop" })),
        )
        .await
        .json;
    staff.retire_now("stops", "new-stop").await;
    let trip = staff.read("trips", "S1-out.wd.1").await.json;
    staff
        .edit(
            "trips",
            "S1-out.wd.1",
            edit_body(&trip, json!({ "stop_times": shifted_times() })),
        )
        .await;

    let records: Vec<EditRecord> = sqlx::query_as(
        "SELECT id, item_kind, item_id, action, before, after FROM network_edits ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let actions: Vec<_> = records
        .iter()
        .map(|r| (r.1.as_str(), r.2.as_str(), r.3.as_str()))
        .collect();
    assert_eq!(
        actions,
        [
            ("stop", "new-stop", "created"),
            ("stop", "new-stop", "edited"),
            ("stop", "new-stop", "retired"),
            ("trip", "S1-out.wd.1", "edited"),
        ]
    );
    assert_eq!(records[0].4, None);
    assert_eq!(records[0].5.as_ref().unwrap()["name"], "New stop");
    assert_eq!(records[1].4.as_ref().unwrap()["name"], "New stop");
    assert_eq!(records[1].5.as_ref().unwrap()["name"], "Renamed stop");
    assert_eq!(records[2].4.as_ref().unwrap()["in_service"], true);
    assert_eq!(records[2].5.as_ref().unwrap()["in_service"], false);
    // FR-41: the full values, stop times included.
    assert_eq!(
        records[3].4.as_ref().unwrap()["stop_times"],
        trip["stop_times"]
    );
    assert_eq!(
        records[3].5.as_ref().unwrap()["stop_times"],
        shifted_times()
    );
    assert_eq!(edited["version"], 2);

    let audit = audit_rows(&pool).await;
    assert_eq!(audit.len(), records.len());
    for (row, record) in audit.iter().zip(&records) {
        assert_eq!(row.subject_id.as_deref(), Some(record.2.as_str()));
        assert_eq!(row.subject_kind.as_deref(), Some(record.1.as_str()));
        assert_eq!(row.actor_role.as_deref(), Some("operator"));
        let summary = row.after.as_ref().unwrap();
        assert_eq!(summary["edit_id"], record.0);
        assert_eq!(summary["item_kind"], record.1);
    }
    assert_eq!(audit[1].after.as_ref().unwrap()["fields"], json!(["name"]));
    // Read back through the audit route, one kind at a time (moved from T009).
    for kind in [
        "network_item_created",
        "network_item_edited",
        "network_item_retired",
    ] {
        let reply = staff
            .api
            .get(
                &format!("/api/v1/admin/audit?kind={kind}"),
                &[("authorization", staff.admin.as_str())],
            )
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
        let items = reply.json["items"].as_array().unwrap();
        assert!(!items.is_empty(), "{kind}");
        assert!(items.iter().all(|item| item["kind"] == kind));
    }
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn the_source_record_states_staff_edits_after_the_first_one(pool: PgPool) {
    let staff = staff(&pool).await;
    let before = staff.public("/api/v1/network/sources").await;
    assert_eq!(before.status, StatusCode::OK);
    assert_eq!(before.json["staff_edits"], Value::Null);
    let sources_before = before.json["sources"].clone();
    staff.create("stops", new_stop()).await;
    let after = staff.public("/api/v1/network/sources").await;
    let edits = &after.json["staff_edits"];
    assert_eq!(edits["count"], 1, "{}", after.json);
    assert_eq!(
        edits["note"],
        "Staff have edited the network after the snapshot was loaded; the audit log records each change."
    );
    assert!(edits["last_edited_at"].as_str().unwrap().ends_with('Z'));
    assert!(edits["last_edited_local"].as_str().is_some());
    // No timetable was created by staff, so the staff source record is not listed yet.
    assert_eq!(after.json["sources"], sources_before);
    staff
        .create(
            "timetables",
            json!({
                "id": "S1.wd.derived",
                "line_id": "S1",
                "day_type": "working_day",
                "kind": "derived",
                "valid_from": "2026-09-10"
            }),
        )
        .await;
    let listed = staff.public("/api/v1/network/sources").await;
    assert!(
        listed.json["sources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["id"] == "staff-edits"),
        "{}",
        listed.json
    );
    assert_eq!(listed.json["staff_edits"]["count"], 2);
}

#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn a_variant_edit_moves_its_trips_to_the_new_stops(pool: PgPool) {
    let staff = staff(&pool).await;
    staff.create("stops", new_stop()).await;
    staff
        .create(
            "stops",
            json!({ "id": "new-stop-b", "name": "New stop B", "lat": 40.12, "lon": -8.42 }),
        )
        .await;
    staff.create("variants", new_variant()).await;
    assert_eq!(
        staff.create("trips", new_trip()).await.status,
        StatusCode::CREATED
    );
    let variant = staff.read("variants", "S1-new").await.json;
    let reply = staff
        .edit(
            "variants",
            "S1-new",
            edit_body(
                &variant,
                json!({ "stops": [
                    { "stop_id": "s1-a", "lat": 40.10, "lon": -8.42 },
                    { "stop_id": "new-stop-b", "lat": 40.12, "lon": -8.42 }
                ] }),
            ),
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
    let answer = staff
        .public(&format!("/api/v1/trips/S1-new.wd.1?date={MONDAY}"))
        .await;
    assert_eq!(
        answer.json["trip"]["stop_times"][1]["stop_id"],
        "new-stop-b"
    );
    // The trip's own values did not change, so its version did not either.
    assert_eq!(staff.read("trips", "S1-new.wd.1").await.json["version"], 1);
}
