//! 005 T024: staff disruptions and operator precedence through the HTTP routes (Story 3;
//! DIS-003, DIS-008 to DIS-014, DIS-021, DIS-023, DIS-026, DIS-028; SC-003, SC-004, SC-006).
//! Written before the handlers (T025 to T029).

use axum::http::StatusCode;
use contracts::{auth::Role, core_events::DisruptionStatus};
use core_api::disruptions::{Config, worker};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    common::{Api, Reply, bearer, insert_account, state},
    support::*,
};

struct Staff {
    api: Api,
    token: String,
    id: Uuid,
}

async fn staff(pool: &PgPool) -> Staff {
    let id = insert_account(
        pool,
        "operator@example.com",
        Role::Operator,
        "a long password",
    )
    .await;
    Staff {
        api: Api::new(state(pool.clone())),
        token: bearer(id, Role::Operator),
        id,
    }
}

impl Staff {
    fn auth(&self) -> Vec<(&str, &str)> {
        vec![("authorization", self.token.as_str())]
    }

    async fn create(&self, key: Uuid, body: Value) -> Reply {
        let key = key.to_string();
        let mut headers = self.auth();
        headers.push(("idempotency-key", key.as_str()));
        self.api
            .call("POST", "/api/v1/admin/disruptions", &headers, Some(body))
            .await
    }

    async fn put(&self, id: Uuid, body: Value) -> Reply {
        self.api
            .call(
                "PUT",
                &format!("/api/v1/admin/disruptions/{id}"),
                &self.auth(),
                Some(body),
            )
            .await
    }

    async fn action(&self, id: Uuid, action: &str, version: i64) -> Reply {
        self.api
            .call(
                "POST",
                &format!("/api/v1/admin/disruptions/{id}/{action}"),
                &self.auth(),
                Some(json!({ "expected_version": version })),
            )
            .await
    }

    async fn get(&self, id: Uuid) -> Reply {
        self.api
            .get(&format!("/api/v1/admin/disruptions/{id}"), &self.auth())
            .await
    }
}

fn body(kind: &str, scopes: Value, starts_at: chrono::DateTime<chrono::Utc>) -> Value {
    json!({ "kind": kind, "scopes": scopes, "description": "Operator notice", "starts_at": starts_at })
}

fn trip_scope() -> Value {
    json!([{ "kind": "trip", "id": S1_PLANNED }])
}

fn edit(reply: &Value, changes: Value) -> Value {
    let mut edit = json!({
        "kind": reply["kind"],
        "scopes": reply["scopes"],
        "description": reply["description"],
        "starts_at": reply["starts_at"],
        "ends_at": reply["ends_at"],
        "expected_version": reply["version"],
    });
    for (key, value) in changes.as_object().unwrap() {
        edit[key] = value.clone();
    }
    edit
}

fn id_of(reply: &Reply) -> Uuid {
    reply.json["id"].as_str().unwrap().parse().unwrap()
}

async fn audit_count(pool: &PgPool, kind: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE kind = $1")
        .bind(kind)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// An automatic disruption opened and published by a pass, read back through the staff route.
async fn automatic_opened(pool: &PgPool, staff: &Staff) -> Reply {
    delay(pool, 400, ago(3)).await;
    pass(pool).await;
    let id = automatic(pool, S1_TRIP).await[0].id;
    staff.get(id).await
}

#[sqlx::test]
async fn an_operator_creates_a_disruption_audited_and_published_once(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let created = staff
        .create(Uuid::new_v4(), body("cancellation", trip_scope(), ago(5)))
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.json);
    assert_eq!(created.json["origin"], "operator");
    assert_eq!(created.json["source"], "operator");
    assert_eq!(created.json["status"], "active");
    assert_eq!(created.json["version"], 1);
    assert_eq!(audit_count(&pool, "disruption_created").await, 1);
    let events = events(&pool).await;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].data.disruption_id, id_of(&created));
    assert_eq!(
        events[0].data.delay_minutes, None,
        "operator disruptions carry no delay"
    );
}

#[sqlx::test]
async fn invalid_creates_are_refused_and_change_nothing(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let too_many: Vec<Value> = (0..21)
        .map(|_| json!({ "kind": "line", "id": "U1" }))
        .collect();
    for bad in [
        body("other", json!([]), ago(5)),
        body("other", json!(too_many), ago(5)),
        body("other", json!([{ "kind": "line", "id": "U9" }]), ago(5)),
        body(
            "other",
            json!([{ "kind": "trip", "id": "U1-out.wd.99" }]),
            ago(5),
        ),
        json!({ "kind": "other", "scopes": [{ "kind": "line", "id": "U1" }], "description": "", "starts_at": ago(5) }),
        json!({ "kind": "other", "scopes": [{ "kind": "line", "id": "U1" }], "description": "x".repeat(501), "starts_at": ago(5) }),
        json!({ "kind": "other", "scopes": [{ "kind": "line", "id": "U1" }], "description": "bell\u{7}", "starts_at": ago(5) }),
        json!({ "kind": "other", "scopes": [{ "kind": "line", "id": "U1" }], "description": "x", "starts_at": ago(5), "ends_at": ago(6) }),
    ] {
        let reply = staff.create(Uuid::new_v4(), bad.clone()).await;
        assert_eq!(
            reply.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{bad}: {}",
            reply.json
        );
    }
    let reply = staff
        .api
        .call(
            "POST",
            "/api/v1/admin/disruptions",
            &staff.auth(),
            Some(body("other", trip_scope(), ago(5))),
        )
        .await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST, "no Idempotency-Key");
    assert_eq!(count_rows(&pool, "disruptions").await, 0);
    assert_eq!(audit_count(&pool, "disruption_created").await, 0);
    assert!(events(&pool).await.is_empty());
}

async fn count_rows(pool: &PgPool, table: &str) -> i64 {
    sqlx::query_scalar(&format!("SELECT count(*) FROM {table}"))
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn a_repeated_create_writes_once_and_a_different_body_with_the_key_conflicts(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let key = Uuid::new_v4();
    let request = body("diversion", json!([{ "kind": "line", "id": "U1" }]), ago(5));
    let first = staff.create(key, request.clone()).await;
    assert_eq!(first.status, StatusCode::CREATED);
    let again = staff.create(key, request).await;
    assert_eq!(again.status, StatusCode::OK);
    assert_eq!(id_of(&again), id_of(&first));
    let other = staff
        .create(
            key,
            body("other", json!([{ "kind": "line", "id": "U1" }]), ago(5)),
        )
        .await;
    assert_eq!(other.status, StatusCode::CONFLICT);
    assert_eq!(other.json["error"], "idempotency_conflict");
    assert_eq!(count_rows(&pool, "disruptions").await, 1);
    assert_eq!(audit_count(&pool, "disruption_created").await, 1);
    assert_eq!(events(&pool).await.len(), 1);
}

#[sqlx::test]
async fn edits_publish_the_new_values_and_a_save_with_no_change_writes_nothing(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let created = staff
        .create(
            Uuid::new_v4(),
            body("diversion", json!([{ "kind": "line", "id": "U1" }]), ago(5)),
        )
        .await;
    let id = id_of(&created);
    let edited = staff
        .put(
            id,
            edit(&created.json, json!({ "description": "Detour via Hub" })),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.json);
    assert_eq!(edited.json["version"], 2);
    assert_eq!(edited.json["description"], "Detour via Hub");
    let events = events(&pool).await;
    assert_eq!(events.len(), 2);
    assert_eq!(events[1].data.description, "Detour via Hub");
    assert_eq!(audit_count(&pool, "disruption_edited").await, 1);

    // The same save again, even with the old version, is a no-op (DIS-013, research R5).
    let repeat = staff
        .put(
            id,
            edit(&created.json, json!({ "description": "Detour via Hub" })),
        )
        .await;
    assert_eq!(repeat.status, StatusCode::OK);
    assert_eq!(repeat.json["version"], 2);
    assert_eq!(crate::support::events(&pool).await.len(), 2);
    assert_eq!(audit_count(&pool, "disruption_edited").await, 1);
    let history = staff.get(id).await;
    assert_eq!(history.json["history"].as_array().unwrap().len(), 2);
}

#[sqlx::test]
async fn two_saves_of_one_version_apply_once_and_refuse_the_other(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let created = staff
        .create(
            Uuid::new_v4(),
            body("other", json!([{ "kind": "line", "id": "U1" }]), ago(5)),
        )
        .await;
    let id = id_of(&created);
    let (a, b) = tokio::join!(
        staff.put(id, edit(&created.json, json!({ "description": "First" }))),
        staff.put(id, edit(&created.json, json!({ "description": "Second" }))),
    );
    let mut statuses = [a.status, b.status];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::OK, StatusCode::CONFLICT]);
    let refused = if a.status == StatusCode::CONFLICT {
        &a
    } else {
        &b
    };
    assert_eq!(refused.json["error"], "version_conflict");
    assert_eq!(
        refused.json["current"]["version"], 2,
        "the current disruption is returned"
    );
    assert_eq!(audit_count(&pool, "disruption_edited").await, 1);
}

#[sqlx::test]
async fn a_takeover_stays_active_and_blocks_new_automatic_ones_until_closed(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let opened = automatic_opened(&pool, &staff).await;
    let id = id_of(&opened);
    let taken = staff
        .put(
            id,
            edit(&opened.json, json!({ "description": "Late, crew change" })),
        )
        .await;
    assert_eq!(taken.status, StatusCode::OK, "{}", taken.json);
    assert_eq!(taken.json["operator_controlled"], true);
    assert_eq!(taken.json["source"], "operator");
    // Telemetry no longer changes it, and a crossing opens nothing while it is active.
    delay(&pool, 200, ago(2)).await;
    pass(&pool).await;
    delay(&pool, 450, ago(1)).await;
    pass(&pool).await;
    let rows = automatic(&pool, S1_TRIP).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].status, "active", "Story 3 scenario 5");
    assert_eq!(rows[0].close_pending_since, None);
    // Once the operator closes it, a later crossing opens a new automatic disruption.
    let version = staff.get(id).await.json["version"].as_i64().unwrap();
    assert_eq!(
        staff.action(id, "close", version).await.status,
        StatusCode::OK
    );
    delay(&pool, 200, now_micros()).await;
    pass(&pool).await;
    delay(&pool, 420, now_micros()).await;
    pass(&pool).await;
    let rows = automatic(&pool, S1_TRIP).await;
    assert_eq!(rows.len(), 2);
    assert_ne!(rows[1].id, id);
    assert_eq!(rows[1].status, "active");
}

#[sqlx::test]
async fn reactivating_a_closed_automatic_one_while_a_newer_one_is_open_names_it(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let opened = automatic_opened(&pool, &staff).await;
    let a = id_of(&opened);
    let closed = staff
        .action(a, "close", opened.json["version"].as_i64().unwrap())
        .await;
    assert_eq!(closed.status, StatusCode::OK);
    delay(&pool, 200, ago(2)).await;
    pass(&pool).await;
    delay(&pool, 420, ago(1)).await;
    pass(&pool).await;
    let b = automatic(&pool, S1_TRIP).await[1].id;
    let reactivate = staff
        .put(a, edit(&closed.json, json!({ "status": "active" })))
        .await;
    assert_eq!(
        reactivate.status,
        StatusCode::CONFLICT,
        "{}",
        reactivate.json
    );
    assert_eq!(reactivate.json["error"], "automatic_already_open");
    assert_eq!(reactivate.json["newer_id"], b.to_string());
    assert_eq!(staff.get(a).await.json["status"], "closed");
}

#[sqlx::test]
async fn a_closed_operator_disruption_can_be_extended_back_to_active(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let created = staff
        .create(
            Uuid::new_v4(),
            body("other", json!([{ "kind": "stop", "id": "hub" }]), ago(5)),
        )
        .await;
    let id = id_of(&created);
    let closed = staff.action(id, "close", 1).await;
    assert_eq!(closed.json["status"], "closed");
    let extended = staff
        .put(
            id,
            edit(&closed.json, json!({ "status": "active", "ends_at": null })),
        )
        .await;
    assert_eq!(extended.status, StatusCode::OK, "{}", extended.json);
    assert_eq!(extended.json["status"], "active");
    assert_eq!(extended.json["close_cause"], Value::Null);
    let statuses: Vec<_> = events(&pool).await.iter().map(|e| e.data.status).collect();
    assert_eq!(
        statuses,
        [
            DisruptionStatus::Active,
            DisruptionStatus::Closed,
            DisruptionStatus::Active
        ]
    );
}

#[sqlx::test]
async fn a_dismissal_is_final_and_blocks_the_dated_trip(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let opened = automatic_opened(&pool, &staff).await;
    let id = id_of(&opened);
    let dismissed = staff
        .action(id, "dismiss", opened.json["version"].as_i64().unwrap())
        .await;
    assert_eq!(dismissed.status, StatusCode::OK, "{}", dismissed.json);
    assert_eq!(dismissed.json["status"], "dismissed");
    assert_eq!(audit_count(&pool, "disruption_dismissed").await, 1);
    let version = dismissed.json["version"].as_i64().unwrap();
    // Dismissing again is a no-op; anything else is refused.
    assert_eq!(
        staff.action(id, "dismiss", version).await.status,
        StatusCode::OK
    );
    for reply in [
        staff
            .put(id, edit(&dismissed.json, json!({ "description": "Back" })))
            .await,
        staff
            .put(id, edit(&dismissed.json, json!({ "status": "active" })))
            .await,
        staff.action(id, "close", version).await,
    ] {
        assert_eq!(reply.status, StatusCode::CONFLICT, "{}", reply.json);
        assert_eq!(reply.json["error"], "dismissed_is_final");
    }
    delay(&pool, 200, ago(2)).await;
    pass(&pool).await;
    delay(&pool, 500, ago(1)).await;
    pass(&pool).await;
    assert_eq!(
        automatic(&pool, S1_TRIP).await.len(),
        1,
        "no automatic disruption opens again"
    );
    let statuses: Vec<_> = events(&pool).await.iter().map(|e| e.data.status).collect();
    assert_eq!(
        statuses,
        [DisruptionStatus::Active, DisruptionStatus::Dismissed]
    );
}

#[sqlx::test]
async fn a_started_trip_cancellation_closes_the_open_automatic_one_and_blocks_crossings(
    pool: PgPool,
) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let opened = automatic_opened(&pool, &staff).await;
    let automatic_id = id_of(&opened);
    let created = staff
        .create(Uuid::new_v4(), body("cancellation", trip_scope(), ago(1)))
        .await;
    assert_eq!(created.status, StatusCode::CREATED);
    let replaced = staff.get(automatic_id).await;
    assert_eq!(replaced.json["status"], "closed");
    assert_eq!(replaced.json["close_cause"], "replaced_by");
    assert_eq!(replaced.json["replaced_by"], created.json["id"]);
    // Story 3 scenario 16: one closed event for the automatic one, one active for the cancellation.
    let events = events(&pool).await;
    let kinds: Vec<_> = events
        .iter()
        .map(|e| (e.data.disruption_id == automatic_id, e.data.status))
        .collect();
    assert_eq!(
        kinds[0],
        (true, DisruptionStatus::Active),
        "the earlier automatic open"
    );
    let mut created_pair = kinds[1..].to_vec();
    created_pair.sort_by_key(|(automatic, _)| *automatic);
    assert_eq!(
        created_pair,
        [
            (false, DisruptionStatus::Active),
            (true, DisruptionStatus::Closed)
        ]
    );
    assert_eq!(events.len(), 3);
    // While the cancellation covers the trip, crossings open nothing (DIS-026).
    delay(&pool, 200, now_micros()).await;
    pass(&pool).await;
    delay(&pool, 450, now_micros()).await;
    pass(&pool).await;
    assert_eq!(automatic(&pool, S1_TRIP).await.len(), 1);
}

#[sqlx::test]
async fn a_cancellation_whose_period_starts_later_replaces_the_automatic_one_at_its_start(
    pool: PgPool,
) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let opened = automatic_opened(&pool, &staff).await;
    let automatic_id = id_of(&opened);
    let created = staff
        .create(Uuid::new_v4(), body("delay", trip_scope(), ago(-10)))
        .await;
    assert_eq!(created.status, StatusCode::CREATED);
    assert_eq!(
        staff.get(automatic_id).await.json["status"],
        "active",
        "not started yet"
    );
    // Its start is reached (moved into the past here); the timer applies DIS-028.
    sqlx::query("UPDATE disruptions SET starts_at = now() - interval '1 minute' WHERE id = $1")
        .bind(id_of(&created))
        .execute(&pool)
        .await
        .unwrap();
    worker::pass(&pool, &Config::default()).await.unwrap();
    let replaced = staff.get(automatic_id).await;
    assert_eq!(replaced.json["close_cause"], "replaced_by");
}

#[sqlx::test]
async fn a_cancellation_also_replaces_an_automatic_one_whose_trip_ended_and_is_in_its_hold(
    pool: PgPool,
) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let opened = automatic_opened(&pool, &staff).await;
    let automatic_id = id_of(&opened);
    ended(&pool, "silence", 400, ago(2)).await;
    pass(&pool).await;
    assert!(
        automatic(&pool, S1_TRIP).await[0]
            .close_pending_since
            .is_some()
    );
    staff
        .create(Uuid::new_v4(), body("cancellation", trip_scope(), ago(1)))
        .await;
    assert_eq!(
        staff.get(automatic_id).await.json["close_cause"],
        "replaced_by"
    );
}

#[sqlx::test]
async fn upcoming_or_ended_cancellations_and_diversions_do_not_block(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let mut ended = body("cancellation", trip_scope(), ago(60));
    ended["ends_at"] = json!(ago(30));
    for request in [
        body("cancellation", trip_scope(), ago(-60)),
        ended,
        body("diversion", trip_scope(), ago(10)),
        body("delay", json!([{ "kind": "line", "id": "S1" }]), ago(10)),
    ] {
        let reply = staff.create(Uuid::new_v4(), request).await;
        assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.json);
    }
    delay(&pool, 400, ago(1)).await;
    pass(&pool).await;
    assert_eq!(automatic(&pool, S1_TRIP).await.len(), 1);
}

#[sqlx::test]
async fn a_telemetry_status_change_makes_a_save_outdated_and_a_delay_change_does_not(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let opened = automatic_opened(&pool, &staff).await;
    let id = id_of(&opened);
    // A delay-only change between read and save: the save applies.
    delay(&pool, 450, ago(2)).await;
    pass(&pool).await;
    let saved = staff
        .put(
            id,
            edit(&opened.json, json!({ "description": "Slow traffic" })),
        )
        .await;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.json);

    // Another automatic one, read, then closed by telemetry (last stop) before the save.
    let trip = "S1-out.wd.2@2026-11-16";
    live_trip(&pool, trip, "S1-out.wd.2").await;
    log(&pool, trip, "delay_changed", Some(400), None, ago(3)).await;
    pass(&pool).await;
    let other = automatic(&pool, trip).await[0].id;
    let read = staff.get(other).await;
    log(
        &pool,
        trip,
        "trip_ended",
        Some(400),
        Some("last_stop"),
        ago(1),
    )
    .await;
    pass(&pool).await;
    let refused = staff
        .put(
            other,
            edit(&read.json, json!({ "description": "Too late" })),
        )
        .await;
    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert_eq!(refused.json["error"], "version_conflict");
    assert_eq!(refused.json["current"]["status"], "closed");
}

#[sqlx::test]
async fn editing_a_never_published_one_during_its_hold_publishes_it_and_closing_one_publishes_nothing(
    pool: PgPool,
) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    // Two trips, each opened and back under 5 minutes in one read: active, hold running, unpublished.
    let second = "S1-out.wd.2@2026-11-16";
    live_trip(&pool, second, "S1-out.wd.2").await;
    for trip in [S1_TRIP, second] {
        log(&pool, trip, "delay_changed", Some(301), None, ago(2)).await;
        log(&pool, trip, "delay_changed", Some(250), None, ago(1)).await;
    }
    pass(&pool).await;
    assert!(events(&pool).await.is_empty());
    let first = staff.get(automatic(&pool, S1_TRIP).await[0].id).await;
    let edited = staff
        .put(
            id_of(&first),
            edit(&first.json, json!({ "description": "Late" })),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.json);
    assert_eq!(edited.json["close_pending_since"], Value::Null);
    assert_eq!(
        events(&pool).await.len(),
        1,
        "the takeover publishes it as active"
    );

    let other = staff.get(automatic(&pool, second).await[0].id).await;
    let version = other.json["version"].as_i64().unwrap();
    assert_eq!(
        staff.action(id_of(&other), "close", version).await.status,
        StatusCode::OK
    );
    assert_eq!(
        events(&pool).await.len(),
        1,
        "closing a never-published one publishes nothing"
    );
}

#[sqlx::test]
async fn a_period_end_closes_with_one_event(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let mut request = body("other", json!([{ "kind": "line", "id": "U1" }]), ago(10));
    request["ends_at"] = json!(ago(-10));
    let created = staff.create(Uuid::new_v4(), request).await;
    sqlx::query("UPDATE disruptions SET ends_at = now() - interval '1 second' WHERE id = $1")
        .bind(id_of(&created))
        .execute(&pool)
        .await
        .unwrap();
    worker::pass(&pool, &Config::default()).await.unwrap();
    let closed = staff.get(id_of(&created)).await;
    assert_eq!(closed.json["status"], "closed");
    assert_eq!(closed.json["close_cause"], "period_end");
    assert_eq!(events(&pool).await.len(), 2);
}

#[sqlx::test]
async fn the_staff_list_shows_every_status_with_source_and_filters(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let opened = automatic_opened(&pool, &staff).await;
    let created = staff
        .create(
            Uuid::new_v4(),
            body("other", json!([{ "kind": "line", "id": "U1" }]), ago(5)),
        )
        .await;
    staff.action(id_of(&created), "close", 1).await;
    let all = staff
        .api
        .get("/api/v1/admin/disruptions", &staff.auth())
        .await;
    assert_eq!(all.status, StatusCode::OK, "{}", all.json);
    assert_eq!(all.json["items"].as_array().unwrap().len(), 2);
    assert!(all.json["processing"]["may_be_out_of_date"].is_boolean());
    let closed = staff
        .api
        .get("/api/v1/admin/disruptions?status=closed", &staff.auth())
        .await;
    assert_eq!(closed.json["items"][0]["id"], created.json["id"]);
    let automatic_only = staff
        .api
        .get("/api/v1/admin/disruptions?origin=automatic", &staff.auth())
        .await;
    assert_eq!(automatic_only.json["items"][0]["id"], opened.json["id"]);
    assert_eq!(automatic_only.json["items"][0]["delay_seconds"], 400);
    let by_scope = staff
        .api
        .get(
            "/api/v1/admin/disruptions?scope_kind=trip&scope_id=S1-out.wd.1",
            &staff.auth(),
        )
        .await;
    assert_eq!(by_scope.json["items"].as_array().unwrap().len(), 1);
    let bad = staff
        .api
        .get("/api/v1/admin/disruptions?status=maybe", &staff.auth())
        .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
}

#[sqlx::test]
async fn each_applied_staff_change_has_one_audit_entry_and_a_refused_one_none(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let created = staff
        .create(
            Uuid::new_v4(),
            body("other", json!([{ "kind": "line", "id": "U1" }]), ago(5)),
        )
        .await;
    let id = id_of(&created);
    staff
        .put(id, edit(&created.json, json!({ "description": "Changed" })))
        .await;
    staff
        .put(id, edit(&created.json, json!({ "description": "Stale" })))
        .await; // refused
    let current = staff.get(id).await;
    staff
        .action(id, "close", current.json["version"].as_i64().unwrap())
        .await;
    type AuditEntry = (String, Option<Value>, Option<Value>, Option<String>);
    let rows: Vec<AuditEntry> = sqlx::query_as(
        "SELECT kind, before, after, actor_id FROM audit_log WHERE subject_kind = 'disruption' ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let kinds: Vec<_> = rows.iter().map(|r| r.0.as_str()).collect();
    assert_eq!(
        kinds,
        [
            "disruption_created",
            "disruption_edited",
            "disruption_closed"
        ]
    );
    assert_eq!(
        rows[1].1.as_ref().unwrap()["description"],
        "Operator notice"
    );
    assert_eq!(rows[1].2.as_ref().unwrap()["description"], "Changed");
    assert!(
        rows.iter()
            .all(|r| r.3.as_deref() == Some(staff.id.to_string().as_str()))
    );
}

#[sqlx::test]
async fn no_route_deletes_a_disruption_and_its_history_is_append_only(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let created = staff
        .create(
            Uuid::new_v4(),
            body("other", json!([{ "kind": "line", "id": "U1" }]), ago(5)),
        )
        .await;
    let id = id_of(&created);
    let delete = staff
        .api
        .call(
            "DELETE",
            &format!("/api/v1/admin/disruptions/{id}"),
            &staff.auth(),
            None,
        )
        .await;
    assert!(
        delete.status == StatusCode::METHOD_NOT_ALLOWED || delete.status == StatusCode::NOT_FOUND,
        "{}",
        delete.status
    );
    for statement in [
        "UPDATE disruption_changes SET published = true",
        "DELETE FROM disruption_changes",
    ] {
        let error = sqlx::query(statement).execute(&pool).await.unwrap_err();
        assert!(error.to_string().contains("append-only"), "{error}");
    }
    assert_eq!(count_rows(&pool, "disruptions").await, 1);
}

#[sqlx::test]
async fn passengers_devices_and_anonymous_callers_are_refused(pool: PgPool) {
    setup(&pool).await;
    let passenger = insert_account(
        &pool,
        "rider@example.com",
        Role::Passenger,
        "a long password",
    )
    .await;
    let token = bearer(passenger, Role::Passenger);
    let api = Api::new(state(pool.clone()));
    let id = Uuid::new_v4();
    for (method, path) in [
        ("GET", "/api/v1/admin/disruptions".to_owned()),
        ("POST", "/api/v1/admin/disruptions".to_owned()),
        ("GET", format!("/api/v1/admin/disruptions/{id}")),
        ("PUT", format!("/api/v1/admin/disruptions/{id}")),
        ("POST", format!("/api/v1/admin/disruptions/{id}/close")),
        ("POST", format!("/api/v1/admin/disruptions/{id}/dismiss")),
    ] {
        let anonymous = api.call(method, &path, &[], Some(json!({}))).await;
        assert_eq!(
            anonymous.status,
            StatusCode::UNAUTHORIZED,
            "{method} {path}"
        );
        let as_passenger = api
            .call(
                method,
                &path,
                &[("authorization", token.as_str())],
                Some(json!({})),
            )
            .await;
        assert_eq!(
            as_passenger.status,
            StatusCode::FORBIDDEN,
            "{method} {path}"
        );
    }
    assert_eq!(count_rows(&pool, "disruptions").await, 0);
}

/// Story 3 scenario 7: a closed automatic disruption extended by an operator is active again and
/// operator-controlled, when no newer automatic one is open. Written after the handlers.
#[sqlx::test]
async fn a_closed_automatic_disruption_can_be_extended_by_an_operator(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let opened = automatic_opened(&pool, &staff).await;
    let id = id_of(&opened);
    ended(&pool, "last_stop", 400, ago(2)).await;
    pass(&pool).await;
    let closed = staff.get(id).await;
    assert_eq!(closed.json["close_cause"], "last_stop");
    let extended = staff
        .put(
            id,
            edit(&closed.json, json!({ "status": "active", "ends_at": null })),
        )
        .await;
    assert_eq!(extended.status, StatusCode::OK, "{}", extended.json);
    assert_eq!(extended.json["status"], "active");
    assert_eq!(extended.json["operator_controlled"], true);
    assert_eq!(extended.json["source"], "operator");
    let statuses: Vec<_> = events(&pool).await.iter().map(|e| e.data.status).collect();
    assert_eq!(
        statuses,
        [
            DisruptionStatus::Active,
            DisruptionStatus::Closed,
            DisruptionStatus::Active
        ]
    );
}

/// Story 3 scenario 10, device half: a bus or validator key on a staff route is forbidden.
#[sqlx::test]
async fn a_device_key_on_a_staff_route_is_forbidden(pool: PgPool) {
    use crate::common::{insert_device, insert_key};
    use contracts::auth::DeviceType;
    setup(&pool).await;
    insert_device(&pool, "bus-01", DeviceType::Bus).await;
    insert_key(&pool, "bus-01", "bus-01-device-key-for-tests").await;
    let api = Api::new(state(pool.clone()));
    let reply = api
        .call(
            "POST",
            "/api/v1/admin/disruptions",
            &[("x-device-key", "bus-01-device-key-for-tests")],
            Some(json!({})),
        )
        .await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.json);
    assert_eq!(count_rows(&pool, "disruptions").await, 0);
}

// ---------------------------------------------------------------------------------------------
// Tests added for cargo-mutants survivors (2026-11-30). Each names the mutants it catches.

async fn start_applied(pool: &PgPool, id: Uuid) -> bool {
    sqlx::query_scalar("SELECT start_applied FROM disruptions WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// `validate`: the limits are inclusive (500 characters, 20 scopes) and the scope id rule refuses
/// an empty id and one of 65 characters before any lookup (staff.rs `>` to `>=` and `==`, `||` to
/// `&&`).
#[sqlx::test]
async fn validation_limits_are_inclusive_and_bad_scope_ids_are_refused_first(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let mut long = body("other", json!([{ "kind": "line", "id": "U1" }]), ago(5));
    long["description"] = json!("x".repeat(500));
    let created = staff.create(Uuid::new_v4(), long).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.json);

    let mut scopes: Vec<Value> = ["S1", "S2", "U1", "U2", "U3"]
        .iter()
        .map(|id| json!({ "kind": "line", "id": id }))
        .collect();
    for stop in [
        "hub", "s1-a", "s1-b", "s2-a", "s2-b", "u1-a", "u1-b", "u2-a", "u2-b", "u3-a", "u3-b",
    ] {
        scopes.push(json!({ "kind": "stop", "id": stop }));
    }
    for trip in ["S1-out.wd.1", "S1-out.wd.2", "S1-in.wd.3", "S2-out.wd.1"] {
        scopes.push(json!({ "kind": "trip", "id": trip }));
    }
    assert_eq!(scopes.len(), 20);
    let twenty = staff
        .create(Uuid::new_v4(), body("other", json!(scopes.clone()), ago(5)))
        .await;
    assert_eq!(twenty.status, StatusCode::CREATED, "{}", twenty.json);
    scopes.push(json!({ "kind": "trip", "id": "S2-out.wd.2" }));
    let too_many = staff
        .create(Uuid::new_v4(), body("other", json!(scopes), ago(5)))
        .await;
    assert_eq!(too_many.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        too_many.json["message"],
        "a disruption needs 1 to 20 scopes"
    );

    for id in [String::new(), "x".repeat(65)] {
        let reply = staff
            .create(
                Uuid::new_v4(),
                body("other", json!([{ "kind": "stop", "id": id }]), ago(5)),
            )
            .await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{id:?}");
        assert_eq!(
            reply.json["message"], "a scope id must be 1 to 64 characters",
            "{id:?}"
        );
    }
}

/// `start_applied` is false only for a cancellation or delay whose period has not started, on
/// create and on edit (staff.rs `blocks_trips` to `true`, `started || !blocks` to `&&`, `delete !`).
#[sqlx::test]
async fn start_applied_is_false_only_for_an_upcoming_cancellation_or_delay(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let mut cases = Vec::new();
    for (kind, starts, expected) in [
        ("cancellation", ago(5), true),
        ("cancellation", ago(-60), false),
        ("diversion", ago(-60), true),
        ("diversion", ago(5), true),
    ] {
        let created = staff
            .create(Uuid::new_v4(), body(kind, trip_scope(), starts))
            .await;
        assert_eq!(created.status, StatusCode::CREATED, "{}", created.json);
        let id = id_of(&created);
        assert_eq!(start_applied(&pool, id).await, expected, "created {kind}");
        cases.push((created, kind, expected));
    }
    for (created, kind, expected) in cases {
        let id = id_of(&created);
        let edited = staff
            .put(
                id,
                edit(&created.json, json!({ "description": "Edited notice" })),
            )
            .await;
        assert_eq!(edited.status, StatusCode::OK, "{}", edited.json);
        assert_eq!(start_applied(&pool, id).await, expected, "edited {kind}");
    }
}

/// DIS-028 on edit: only an active cancellation or delay whose period has started replaces the
/// open automatic disruption of its trip (staff.rs line of `replace_automatic` in `edit`: each
/// `&&` to `||`, `==` to `!=`).
#[sqlx::test]
async fn an_edit_replaces_the_automatic_one_only_when_an_active_started_cancellation(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let automatic_id = id_of(&automatic_opened(&pool, &staff).await);
    let still_open = |pool: PgPool| async move {
        sqlx::query_scalar::<_, String>("SELECT status FROM disruptions WHERE id = $1")
            .bind(automatic_id)
            .fetch_one(&pool)
            .await
            .unwrap()
            == "active"
    };
    // An upcoming cancellation, edited: not started, so nothing is replaced yet.
    let upcoming = staff
        .create(Uuid::new_v4(), body("cancellation", trip_scope(), ago(-60)))
        .await;
    staff
        .put(
            id_of(&upcoming),
            edit(&upcoming.json, json!({ "description": "Later" })),
        )
        .await;
    assert!(
        still_open(pool.clone()).await,
        "an upcoming cancellation replaced it"
    );
    // A started diversion, edited: a diversion does not replace.
    let diversion = staff
        .create(Uuid::new_v4(), body("diversion", trip_scope(), ago(5)))
        .await;
    staff
        .put(
            id_of(&diversion),
            edit(&diversion.json, json!({ "description": "Detour" })),
        )
        .await;
    assert!(still_open(pool.clone()).await, "a diversion replaced it");
    // A started notice edited into a cancellation, still active: it replaces.
    let other = staff
        .create(Uuid::new_v4(), body("other", trip_scope(), ago(5)))
        .await;
    let replaced = staff
        .put(
            id_of(&other),
            edit(&other.json, json!({ "kind": "cancellation" })),
        )
        .await;
    assert_eq!(replaced.status, StatusCode::OK, "{}", replaced.json);
    assert!(
        !still_open(pool.clone()).await,
        "the cancellation did not replace it"
    );
    let closed = staff.get(automatic_id).await;
    assert_eq!(closed.json["close_cause"], "replaced_by");
    assert_eq!(closed.json["replaced_by"], other.json["id"]);
}

/// Editing a closed automatic disruption that stays closed is not a reactivation, so a newer open
/// one for the same dated trip does not refuse it (staff.rs `reactivating`: `&&` to `||` twice).
#[sqlx::test]
async fn editing_a_closed_automatic_one_that_stays_closed_ignores_a_newer_open_one(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let opened = automatic_opened(&pool, &staff).await;
    let a = id_of(&opened);
    let closed = staff
        .action(a, "close", opened.json["version"].as_i64().unwrap())
        .await;
    delay(&pool, 200, ago(2)).await;
    pass(&pool).await;
    delay(&pool, 420, ago(1)).await;
    pass(&pool).await;
    assert_eq!(automatic(&pool, S1_TRIP).await[1].status, "active");
    let edited = staff
        .put(
            a,
            edit(&closed.json, json!({ "description": "Corrected notice" })),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.json);
    assert_eq!(edited.json["status"], "closed");
    assert_eq!(edited.json["description"], "Corrected notice");
}

/// A database error while inserting answers 503 at once; only a unique violation (a racing repeat
/// of the same key) is retried (staff.rs `is_unique_violation` guard to `true`).
#[sqlx::test]
async fn a_database_error_while_creating_answers_503_without_retrying(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    sqlx::query(
        "CREATE FUNCTION refuse_insert() RETURNS trigger AS $$
         BEGIN RAISE EXCEPTION 'refused by the test'; END $$ LANGUAGE plpgsql",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "CREATE TRIGGER refuse_insert BEFORE INSERT ON disruptions
         FOR EACH ROW EXECUTE FUNCTION refuse_insert()",
    )
    .execute(&pool)
    .await
    .unwrap();
    let reply = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        staff.create(Uuid::new_v4(), body("other", trip_scope(), ago(5))),
    )
    .await
    .expect("the create answers instead of retrying forever");
    assert_eq!(
        reply.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{}",
        reply.json
    );
}

/// Concurrent repeats of one create (same key, same body) all answer the same disruption: the
/// racing insert's unique violation is retried as a repeat (staff.rs guard to `false`).
#[sqlx::test]
async fn concurrent_repeats_of_one_create_answer_one_disruption(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    for _ in 0..5 {
        let key = Uuid::new_v4();
        let request = body("other", trip_scope(), ago(5));
        let replies =
            futures::future::join_all((0..8).map(|_| staff.create(key, request.clone()))).await;
        let mut ids = std::collections::HashSet::new();
        for reply in &replies {
            assert!(reply.status.is_success(), "{} {}", reply.status, reply.json);
            ids.insert(reply.json["id"].as_str().unwrap().to_owned());
        }
        assert_eq!(ids.len(), 1);
    }
}

/// The period timers return how many disruptions they changed (staff.rs `+=` to `*=` in
/// `close_ended_periods` and `apply_started_periods`).
#[sqlx::test]
async fn the_period_timers_count_what_they_changed(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let mut ending = body("other", json!([{ "kind": "line", "id": "U1" }]), ago(10));
    ending["ends_at"] = json!(ago(-10));
    let ending = id_of(&staff.create(Uuid::new_v4(), ending).await);
    let starting = id_of(
        &staff
            .create(Uuid::new_v4(), body("cancellation", trip_scope(), ago(-60)))
            .await,
    );
    sqlx::query("UPDATE disruptions SET ends_at = now() - interval '1 second' WHERE id = $1;")
        .bind(ending)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE disruptions SET starts_at = now() - interval '1 second' WHERE id = $1")
        .bind(starting)
        .execute(&pool)
        .await
        .unwrap();
    use core_api::disruptions::staff as timers;
    assert_eq!(timers::close_ended_periods(&pool).await.unwrap(), 1);
    assert_eq!(timers::apply_started_periods(&pool).await.unwrap(), 1);
    assert_eq!(timers::close_ended_periods(&pool).await.unwrap(), 0);
    assert_eq!(timers::apply_started_periods(&pool).await.unwrap(), 0);
}

/// The staff list pages at the limit: a full last page has no cursor, one more item gives one
/// (staff.rs `limit + 1` to `- 1` and `* 1`, `>` to `==`, `<`, `>=`).
#[sqlx::test]
async fn the_staff_list_pages_exactly_at_the_limit(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let page = |query: &'static str| {
        let staff = &staff;
        async move {
            staff
                .api
                .get(&format!("/api/v1/admin/disruptions?{query}"), &staff.auth())
                .await
                .json
        }
    };
    for minutes in [30, 20] {
        staff
            .create(Uuid::new_v4(), body("other", trip_scope(), ago(minutes)))
            .await;
    }
    let full = page("limit=2").await;
    assert_eq!(full["items"].as_array().unwrap().len(), 2);
    assert_eq!(full["next_cursor"], Value::Null);
    staff
        .create(Uuid::new_v4(), body("other", trip_scope(), ago(10)))
        .await;
    let first = page("limit=2").await;
    assert_eq!(first["items"].as_array().unwrap().len(), 2);
    let cursor = first["next_cursor"]
        .as_str()
        .expect("a next page")
        .to_owned();
    let second = staff
        .api
        .get(
            &format!("/api/v1/admin/disruptions?limit=2&cursor={cursor}"),
            &staff.auth(),
        )
        .await
        .json;
    assert_eq!(second["items"].as_array().unwrap().len(), 1);
    assert_eq!(second["next_cursor"], Value::Null);
}

/// Every staff filter value is read (handlers.rs `parse_staff_query`: each deleted match arm).
#[sqlx::test]
async fn every_staff_filter_value_is_accepted_and_filters(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let opened = automatic_opened(&pool, &staff).await;
    let at_hub = staff
        .create(
            Uuid::new_v4(),
            body("other", json!([{ "kind": "stop", "id": "hub" }]), ago(5)),
        )
        .await;
    let dismissed = staff
        .create(
            Uuid::new_v4(),
            body("other", json!([{ "kind": "line", "id": "U1" }]), ago(4)),
        )
        .await;
    staff.action(id_of(&dismissed), "dismiss", 1).await;
    let ids = |reply: &Value| -> Vec<String> {
        let mut ids: Vec<String> = reply["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["id"].as_str().unwrap().to_owned())
            .collect();
        ids.sort();
        ids
    };
    let id = |reply: &Reply| reply.json["id"].as_str().unwrap().to_owned();
    let mut active = vec![id(&opened), id(&at_hub)];
    active.sort();
    for (query, expected) in [
        ("status=active", active.clone()),
        ("status=dismissed", vec![id(&dismissed)]),
        ("origin=operator", {
            let mut ops = vec![id(&at_hub), id(&dismissed)];
            ops.sort();
            ops
        }),
        ("source=operator", {
            let mut ops = vec![id(&at_hub), id(&dismissed)];
            ops.sort();
            ops
        }),
        ("scope_kind=stop&scope_id=hub", vec![id(&at_hub)]),
        ("source=telemetry", vec![id(&opened)]),
        ("scope_kind=line&scope_id=U1", vec![id(&dismissed)]),
    ] {
        let reply = staff
            .api
            .get(&format!("/api/v1/admin/disruptions?{query}"), &staff.auth())
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{query}: {}", reply.json);
        assert_eq!(ids(&reply.json), expected, "{query}");
    }
}

/// An operator disruption that reaches the end of its period on its own is closed with one event,
/// although only its status changes (its end was already published).
/// `a_period_end_closes_with_one_event` moves `ends_at` in SQL, which also changes the period, so
/// this case had no test. Written while checking the cargo-mutants survivor in `publish`, which
/// turned out to be equivalent.
#[sqlx::test]
async fn a_period_that_ends_on_its_own_publishes_the_close(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let mut request = body("other", json!([{ "kind": "line", "id": "U1" }]), ago(10));
    request["ends_at"] = json!(now_micros() + chrono::Duration::seconds(2));
    let created = staff.create(Uuid::new_v4(), request).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.json);
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    pass(&pool).await;
    assert_eq!(staff.get(id_of(&created)).await.json["status"], "closed");
    let events = events(&pool).await;
    assert_eq!(events.len(), 2, "creation and close");
    assert_eq!(
        events[1].data.status,
        contracts::core_events::DisruptionStatus::Closed
    );
}

/// A scope id of exactly 64 characters is accepted (staff.rs `validate`, `>` to `>=` on the scope
/// id length). The stop is created through 005's network editing, which allows such ids.
#[sqlx::test]
async fn a_scope_id_of_64_characters_is_accepted(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let id = "s".repeat(64);
    let stop = staff
        .api
        .call(
            "POST",
            "/api/v1/admin/stops",
            &staff.auth(),
            Some(json!({ "id": id, "name": "Long id", "lat": 40.12, "lon": -8.42 })),
        )
        .await;
    assert_eq!(stop.status, StatusCode::CREATED, "{}", stop.json);
    let created = staff
        .create(
            Uuid::new_v4(),
            body("other", json!([{ "kind": "stop", "id": id }]), ago(5)),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.json);
}

// ---------------------------------------------------------------------------------------------
// Times at the store's precision (Luís's review of #93, 2026-12-04). PostgreSQL keeps
// microseconds; a request may carry nanoseconds.

/// A period shorter than a microsecond is refused as invalid, not stored and failed by the
/// database check (`503`).
#[sqlx::test]
async fn a_period_shorter_than_a_microsecond_is_refused_as_invalid(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let request = json!({
        "kind": "other",
        "scopes": [{ "kind": "line", "id": "U1" }],
        "description": "Operator notice",
        "starts_at": "2026-12-01T08:00:00.000000100Z",
        "ends_at": "2026-12-01T08:00:00.000000900Z",
    });
    let reply = staff.create(Uuid::new_v4(), request).await;
    assert_eq!(
        reply.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        reply.json
    );
    assert_eq!(reply.json["message"], "ends_at must be after starts_at");
}

/// A save that repeats the stored times with more digits than the store keeps changes nothing:
/// no new version and no event.
#[sqlx::test]
async fn a_save_repeating_the_stored_times_in_nanoseconds_changes_nothing(pool: PgPool) {
    setup(&pool).await;
    let staff = staff(&pool).await;
    let mut request = body("other", json!([{ "kind": "line", "id": "U1" }]), ago(10));
    request["starts_at"] = json!("2026-12-01T08:00:00.123456Z");
    request["ends_at"] = json!("2099-12-01T08:00:00.654321Z");
    let created = staff.create(Uuid::new_v4(), request).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.json);
    let repeat = edit(
        &created.json,
        json!({
            "starts_at": "2026-12-01T08:00:00.123456789Z",
            "ends_at": "2099-12-01T08:00:00.654321999Z",
        }),
    );
    let saved = staff.put(id_of(&created), repeat).await;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.json);
    assert_eq!(saved.json["version"], 1, "{}", saved.json);
    assert_eq!(events(&pool).await.len(), 1);
}
