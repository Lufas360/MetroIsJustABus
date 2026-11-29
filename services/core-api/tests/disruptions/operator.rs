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
    delay(&pool, 200, chrono::Utc::now()).await;
    pass(&pool).await;
    delay(&pool, 420, chrono::Utc::now()).await;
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
    delay(&pool, 200, chrono::Utc::now()).await;
    pass(&pool).await;
    delay(&pool, 450, chrono::Utc::now()).await;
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
