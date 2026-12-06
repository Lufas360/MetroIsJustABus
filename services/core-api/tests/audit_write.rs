//! US1: every audited action leaves exactly one entry in the same transaction, a failed or
//! refused change leaves none, and an action fails closed when its entry cannot be stored
//! (AUD-001 to AUD-004, AUD-012, AUD-015; SC-001, SC-006).

mod common;

use std::sync::Arc;

use axum::http::StatusCode;
use common::{
    Api, FailingSink, Reply, audit_rows, audit_rows_of, bearer, count, insert_account, state,
};
use contracts::auth::Role;
use futures::future::join_all;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

const PASSWORD: &str = "a long staff password";
const ADDRESS: &str = "203.0.113.7";

struct Setup {
    api: Api,
    admin: String,
    admin_id: Uuid,
}

async fn setup(pool: &PgPool) -> Setup {
    setup_with(pool, |_| {}).await
}

async fn setup_with(pool: &PgPool, tweak: impl FnOnce(&mut core_api::AppState)) -> Setup {
    let admin_id = insert_account(pool, "admin@example.com", Role::Admin, PASSWORD).await;
    let mut app_state = state(pool.clone());
    tweak(&mut app_state);
    Setup {
        api: Api::new(app_state),
        admin: bearer(admin_id, Role::Admin),
        admin_id,
    }
}

impl Setup {
    async fn as_admin(&self, method: &str, path: &str, body: Option<serde_json::Value>) -> Reply {
        self.api
            .call(
                method,
                path,
                &[("authorization", &self.admin), ("x-forwarded-for", ADDRESS)],
                body,
            )
            .await
    }

    async fn create_staff(&self, email: &str, role: &str) -> Reply {
        self.as_admin(
            "POST",
            "/api/v1/admin/staff",
            Some(json!({"email": email, "role": role, "initial_password": PASSWORD})),
        )
        .await
    }

    async fn register_device(&self, id: &str) -> Reply {
        self.as_admin(
            "POST",
            "/api/v1/admin/devices",
            Some(json!({"id": id, "name": format!("Device {id}"), "device_type": "bus"})),
        )
        .await
    }

    async fn issue_key(&self, device: &str) -> Reply {
        self.as_admin(
            "POST",
            &format!("/api/v1/admin/devices/{device}/keys"),
            Some(json!(null)),
        )
        .await
    }

    async fn login(&self, email: &str, password: &str, address: &str) -> Reply {
        self.api
            .post(
                "/api/v1/auth/login",
                &[("x-forwarded-for", address)],
                json!({"email": email, "password": password}),
            )
            .await
    }
}

fn id_of(reply: &Reply) -> String {
    reply.json["id"].as_str().unwrap().to_owned()
}

#[sqlx::test]
async fn staff_creation_records_the_admin_the_new_account_the_role_and_the_address(pool: PgPool) {
    let s = setup(&pool).await;
    let created = s.create_staff("ops@example.com", "operator").await;
    assert_eq!(created.status, StatusCode::CREATED);

    let rows = audit_rows_of(&pool, "account_created").await;
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(row.actor_kind, "account");
    assert_eq!(row.actor_id, Some(s.admin_id.to_string()));
    assert_eq!(row.actor_role.as_deref(), Some("admin"));
    assert_eq!(row.subject_kind.as_deref(), Some("account"));
    assert_eq!(row.subject_id, Some(id_of(&created)));
    assert_eq!(row.before, None);
    assert_eq!(row.after, Some(json!({"role": "operator"})));
    assert_eq!(row.address.as_deref(), Some(ADDRESS));
}

#[sqlx::test]
async fn self_registration_is_the_new_passenger_acting_on_itself_with_no_address(pool: PgPool) {
    let s = setup(&pool).await;
    let registered = s
        .api
        .post(
            "/api/v1/auth/register",
            &[("x-forwarded-for", ADDRESS)],
            json!({"email": "pat@example.com", "password": PASSWORD}),
        )
        .await;
    assert_eq!(registered.status, StatusCode::CREATED);

    let rows = audit_rows_of(&pool, "account_created").await;
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    let id = id_of(&registered);
    assert_eq!(row.actor_id, Some(id.clone()));
    assert_eq!(row.subject_id, Some(id));
    assert_eq!(row.actor_role.as_deref(), Some("passenger"));
    assert_eq!(row.after, Some(json!({"role": "passenger"})));
    assert_eq!(row.address, None, "passengers carry no address (AUD-015)");
}

#[sqlx::test]
async fn disabling_staff_records_the_state_before_and_after_and_repeating_adds_nothing(
    pool: PgPool,
) {
    let s = setup(&pool).await;
    let ops = id_of(&s.create_staff("ops@example.com", "operator").await);
    let path = format!("/api/v1/admin/staff/{ops}/disable");
    assert_eq!(
        s.as_admin("POST", &path, None).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        s.as_admin("POST", &path, None).await.status,
        StatusCode::NO_CONTENT
    );

    let rows = audit_rows_of(&pool, "account_disabled").await;
    assert_eq!(
        rows.len(),
        1,
        "a repeat changes nothing and records nothing"
    );
    let row = &rows[0];
    assert_eq!(row.actor_id, Some(s.admin_id.to_string()));
    assert_eq!(row.subject_id, Some(ops));
    assert_eq!(row.before, Some(json!({"disabled": false})));
    assert_eq!(row.after, Some(json!({"disabled": true})));
    assert_eq!(row.address.as_deref(), Some(ADDRESS));
}

#[sqlx::test]
async fn setting_a_staff_password_records_who_and_whom_but_no_value(pool: PgPool) {
    let s = setup(&pool).await;
    let ops = id_of(&s.create_staff("ops@example.com", "operator").await);
    let reply = s
        .as_admin(
            "POST",
            &format!("/api/v1/admin/staff/{ops}/password"),
            Some(json!({"new_password": "another long password"})),
        )
        .await;
    assert_eq!(reply.status, StatusCode::NO_CONTENT);

    let rows = audit_rows_of(&pool, "staff_password_set").await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].actor_id, Some(s.admin_id.to_string()));
    assert_eq!(rows[0].subject_id, Some(ops));
    assert_eq!(rows[0].before, None);
    assert_eq!(
        rows[0].after, None,
        "a password is a secret: no value is recorded"
    );
    assert_eq!(rows[0].address.as_deref(), Some(ADDRESS));
}

#[sqlx::test]
async fn changing_your_own_password_records_the_change_with_an_address_for_staff_only(
    pool: PgPool,
) {
    let s = setup(&pool).await;
    let operator = insert_account(&pool, "ops@example.com", Role::Operator, PASSWORD).await;
    let passenger = insert_account(&pool, "pat@example.com", Role::Passenger, PASSWORD).await;
    for (id, role) in [(operator, Role::Operator), (passenger, Role::Passenger)] {
        let reply = s
            .api
            .post(
                "/api/v1/auth/password",
                &[
                    ("authorization", &bearer(id, role)),
                    ("x-forwarded-for", ADDRESS),
                ],
                json!({"current_password": PASSWORD, "new_password": "a brand new password"}),
            )
            .await;
        assert_eq!(reply.status, StatusCode::NO_CONTENT);
    }

    let rows = audit_rows_of(&pool, "password_changed").await;
    assert_eq!(rows.len(), 2);
    let by = |id: Uuid| {
        rows.iter()
            .find(|r| r.actor_id == Some(id.to_string()))
            .unwrap()
    };
    assert_eq!(by(operator).address.as_deref(), Some(ADDRESS));
    assert_eq!(by(operator).actor_role.as_deref(), Some("operator"));
    assert_eq!(by(passenger).address, None);
    assert_eq!(by(passenger).actor_role.as_deref(), Some("passenger"));
    for row in &rows {
        assert_eq!(row.actor_id, row.subject_id);
        assert_eq!(row.after, None);
    }
}

#[sqlx::test]
async fn sign_in_is_recorded_with_an_address_for_staff_only(pool: PgPool) {
    let s = setup(&pool).await;
    insert_account(&pool, "ops@example.com", Role::Operator, PASSWORD).await;
    let passenger = insert_account(&pool, "pat@example.com", Role::Passenger, PASSWORD).await;
    assert_eq!(
        s.login("ops@example.com", PASSWORD, ADDRESS).await.status,
        StatusCode::OK
    );
    assert_eq!(
        s.login("pat@example.com", PASSWORD, ADDRESS).await.status,
        StatusCode::OK
    );

    let rows = audit_rows_of(&pool, "sign_in").await;
    assert_eq!(rows.len(), 2);
    let pat = rows
        .iter()
        .find(|r| r.actor_id == Some(passenger.to_string()))
        .unwrap();
    assert_eq!(pat.address, None);
    assert_eq!(pat.subject_id, pat.actor_id);
    let ops = rows
        .iter()
        .find(|r| r.actor_role.as_deref() == Some("operator"))
        .unwrap();
    assert_eq!(ops.address.as_deref(), Some(ADDRESS));
}

#[sqlx::test]
async fn a_wrong_password_is_a_failed_sign_in_that_names_the_account_and_never_the_email(
    pool: PgPool,
) {
    let s = setup(&pool).await;
    let account = insert_account(&pool, "ops@example.com", Role::Operator, PASSWORD).await;
    let wrong = s
        .login("Ops@Example.com", "not the password", ADDRESS)
        .await;
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);

    let rows = audit_rows_of(&pool, "sign_in_failed").await;
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(row.actor_kind, "email_fingerprint");
    assert!(row.actor_id.as_deref().unwrap().starts_with("email#"));
    assert_eq!(row.subject_id, Some(account.to_string()));
    assert_eq!(row.address, None, "failed attempts carry no address");
    assert!(
        !format!("{row:?}")
            .to_lowercase()
            .contains("ops@example.com")
    );
}

#[sqlx::test]
async fn device_actions_record_their_values_and_never_the_key(pool: PgPool) {
    let s = setup(&pool).await;
    assert_eq!(
        s.register_device("bus-09").await.status,
        StatusCode::CREATED
    );
    let issued = s.issue_key("bus-09").await;
    assert_eq!(issued.status, StatusCode::CREATED);
    let key = issued.json["key"].as_str().unwrap().to_owned();
    let key_id = issued.json["key_id"].as_str().unwrap().to_owned();
    let hint = issued.json["key_hint"].as_str().unwrap().to_owned();
    let revoke = format!("/api/v1/admin/device-keys/{key_id}/revoke");
    assert_eq!(
        s.as_admin("POST", &revoke, None).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        s.as_admin("POST", &revoke, None).await.status,
        StatusCode::NO_CONTENT
    );
    let disable = "/api/v1/admin/devices/bus-09/disable";
    assert_eq!(
        s.as_admin("POST", disable, None).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        s.as_admin("POST", disable, None).await.status,
        StatusCode::NO_CONTENT
    );

    let registered = audit_rows_of(&pool, "device_registered").await;
    assert_eq!(registered.len(), 1);
    assert_eq!(registered[0].subject_kind.as_deref(), Some("device"));
    assert_eq!(registered[0].subject_id.as_deref(), Some("bus-09"));
    assert_eq!(
        registered[0].after,
        Some(json!({"device_type": "bus", "name": "Device bus-09"}))
    );

    let issued_rows = audit_rows_of(&pool, "device_key_issued").await;
    assert_eq!(issued_rows.len(), 1);
    assert_eq!(issued_rows[0].subject_kind.as_deref(), Some("device_key"));
    assert_eq!(issued_rows[0].subject_id, Some(key_id.clone()));
    assert_eq!(
        issued_rows[0].after,
        Some(json!({"device_id": "bus-09", "key_hint": hint}))
    );

    let revoked = audit_rows_of(&pool, "device_key_revoked").await;
    assert_eq!(revoked.len(), 1, "repeating a revoke records nothing");
    assert_eq!(revoked[0].subject_id, Some(key_id));
    assert_eq!(revoked[0].before, Some(json!({"revoked": false})));
    assert_eq!(revoked[0].after, Some(json!({"revoked": true})));

    let disabled = audit_rows_of(&pool, "device_disabled").await;
    assert_eq!(disabled.len(), 1, "repeating a disable records nothing");
    assert_eq!(disabled[0].subject_id.as_deref(), Some("bus-09"));

    for row in audit_rows(&pool).await {
        assert_eq!(row.actor_id, Some(s.admin_id.to_string()));
        assert_eq!(row.address.as_deref(), Some(ADDRESS));
        assert!(
            !format!("{row:?}").contains(&key),
            "the key must never be stored"
        );
    }
}

#[sqlx::test]
async fn a_change_that_is_refused_or_rolled_back_leaves_no_entry(pool: PgPool) {
    let s = setup(&pool).await;
    assert_eq!(
        s.register_device("bus-09").await.status,
        StatusCode::CREATED
    );
    assert_eq!(
        s.register_device("bus-09").await.status,
        StatusCode::CONFLICT,
        "the duplicate id is refused"
    );
    assert_eq!(
        s.create_staff("ops@example.com", "operator").await.status,
        StatusCode::CREATED
    );
    assert_eq!(
        s.create_staff("OPS@example.com", "operator").await.status,
        StatusCode::CONFLICT,
        "the duplicate email is refused"
    );
    // The only active administrator cannot be disabled.
    let disable_self = format!("/api/v1/admin/staff/{}/disable", s.admin_id);
    assert_eq!(
        s.as_admin("POST", &disable_self, None).await.status,
        StatusCode::CONFLICT
    );
    // A key for a device that does not exist.
    assert_eq!(
        s.issue_key("no-such-device").await.status,
        StatusCode::NOT_FOUND
    );
    // A wrong current password changes nothing.
    let operator = insert_account(&pool, "o2@example.com", Role::Operator, PASSWORD).await;
    let refused = s
        .api
        .post(
            "/api/v1/auth/password",
            &[("authorization", &bearer(operator, Role::Operator))],
            json!({"current_password": "wrong password", "new_password": "a brand new password"}),
        )
        .await;
    assert_eq!(refused.status, StatusCode::UNAUTHORIZED);

    assert_eq!(audit_rows_of(&pool, "device_registered").await.len(), 1);
    assert_eq!(audit_rows_of(&pool, "account_created").await.len(), 1);
    assert_eq!(audit_rows_of(&pool, "account_disabled").await.len(), 0);
    assert_eq!(audit_rows_of(&pool, "device_key_issued").await.len(), 0);
    assert_eq!(audit_rows_of(&pool, "password_changed").await.len(), 0);
    assert_eq!(audit_rows_of(&pool, "sign_in_failed").await.len(), 1);
}

#[sqlx::test]
async fn every_audited_action_fails_closed_when_its_entry_cannot_be_stored(pool: PgPool) {
    // Prepare targets with the real sink, then swap in a sink that refuses everything.
    let healthy = setup(&pool).await;
    let ops = id_of(&healthy.create_staff("ops@example.com", "operator").await);
    assert_eq!(
        healthy.register_device("bus-01").await.status,
        StatusCode::CREATED
    );
    let key_id = healthy.issue_key("bus-01").await.json["key_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let passenger = insert_account(&pool, "pat@example.com", Role::Passenger, PASSWORD).await;
    insert_account(&pool, "sam@example.com", Role::Operator, PASSWORD).await;
    let before = audit_rows(&pool).await.len();
    let hash_of = |email: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, String>(
                "SELECT password_hash FROM accounts WHERE email_key = $1",
            )
            .bind(email)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    let ops_hash = hash_of("ops@example.com").await;
    let pat_hash = hash_of("pat@example.com").await;

    let broken = setup_with_existing_admin(&pool, healthy.admin_id).await;
    let unavailable = |reply: &Reply| {
        assert_eq!(
            reply.status,
            StatusCode::SERVICE_UNAVAILABLE,
            "{}",
            reply.json
        );
    };

    unavailable(&broken.create_staff("new@example.com", "operator").await);
    unavailable(
        &broken
            .api
            .post(
                "/api/v1/auth/register",
                &[],
                json!({"email": "late@example.com", "password": PASSWORD}),
            )
            .await,
    );
    unavailable(
        &broken
            .as_admin("POST", &format!("/api/v1/admin/staff/{ops}/disable"), None)
            .await,
    );
    unavailable(
        &broken
            .as_admin(
                "POST",
                &format!("/api/v1/admin/staff/{ops}/password"),
                Some(json!({"new_password": "another long password"})),
            )
            .await,
    );
    unavailable(
        &broken
            .api
            .post(
                "/api/v1/auth/password",
                &[("authorization", &bearer(passenger, Role::Passenger))],
                json!({"current_password": PASSWORD, "new_password": "a brand new password"}),
            )
            .await,
    );
    unavailable(&broken.register_device("bus-02").await);
    unavailable(&broken.issue_key("bus-01").await);
    unavailable(
        &broken
            .as_admin(
                "POST",
                &format!("/api/v1/admin/device-keys/{key_id}/revoke"),
                None,
            )
            .await,
    );
    unavailable(
        &broken
            .as_admin("POST", "/api/v1/admin/devices/bus-01/disable", None)
            .await,
    );
    unavailable(&broken.login("pat@example.com", PASSWORD, "10.1.1.1").await);
    unavailable(
        &broken
            .login("pat@example.com", "wrong password", "10.1.1.1")
            .await,
    );

    // None of the changes took effect and nothing was recorded.
    assert_eq!(audit_rows(&pool).await.len(), before);
    assert_eq!(count(&pool, "SELECT count(*) FROM accounts").await, 4);
    assert_eq!(count(&pool, "SELECT count(*) FROM devices").await, 1);
    assert_eq!(count(&pool, "SELECT count(*) FROM device_keys").await, 1);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM accounts WHERE disabled_at IS NOT NULL"
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM devices WHERE disabled_at IS NOT NULL"
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM device_keys WHERE revoked_at IS NOT NULL"
        )
        .await,
        0
    );
    assert_eq!(hash_of("ops@example.com").await, ops_hash);
    assert_eq!(hash_of("pat@example.com").await, pat_hash);
}

/// The administrator already exists; only the sink changes.
async fn setup_with_existing_admin(pool: &PgPool, admin_id: Uuid) -> Setup {
    let mut app_state = state(pool.clone());
    app_state.events = Arc::new(FailingSink);
    Setup {
        api: Api::new(app_state),
        admin: bearer(admin_id, Role::Admin),
        admin_id,
    }
}

#[sqlx::test]
async fn twenty_simultaneous_staff_actions_leave_exactly_twenty_entries(pool: PgPool) {
    let s = setup(&pool).await;
    let ids: Vec<String> = (0..20).map(|n| format!("bus-{n:02}")).collect();
    let replies = join_all(ids.iter().map(|id| s.register_device(id))).await;
    assert!(replies.iter().all(|r| r.status == StatusCode::CREATED));

    let rows = audit_rows_of(&pool, "device_registered").await;
    assert_eq!(rows.len(), 20);
    let mut subjects: Vec<_> = rows.iter().map(|r| r.subject_id.clone().unwrap()).collect();
    subjects.sort();
    subjects.dedup();
    assert_eq!(subjects.len(), 20, "no entry is duplicated or lost");
    assert_eq!(count(&pool, "SELECT count(*) FROM devices").await, 20);
}

#[sqlx::test]
async fn the_same_request_retried_after_a_timeout_changes_once_and_records_once(pool: PgPool) {
    let s = setup(&pool).await;
    let ops = id_of(&s.create_staff("ops@example.com", "operator").await);
    let path = format!("/api/v1/admin/staff/{ops}/disable");
    let replies = join_all((0..5).map(|_| s.as_admin("POST", &path, None))).await;
    assert!(replies.iter().all(|r| r.status == StatusCode::NO_CONTENT));
    assert_eq!(audit_rows_of(&pool, "account_disabled").await.len(), 1);
}

/// 005 T009: the four disruption kinds are stored with subject kind `disruption` and read back by
/// the audit page. The three network kinds need `0010`'s subject kinds and are tested with it.
#[sqlx::test]
async fn disruption_staff_changes_are_stored_and_read_back(pool: PgPool) {
    use contracts::{
        auth::{DisruptionValues, SecurityEvent},
        core_events::{DisruptionKind, DisruptionScope, DisruptionStatus},
    };
    use core_api::{audit::PgAuditSink, security_events::SecurityEventSink};

    let setup = setup(&pool).await;
    let operator = insert_account(&pool, "operator@example.com", Role::Operator, PASSWORD).await;
    let disruption = Uuid::new_v4();
    let values = |status| DisruptionValues {
        kind: DisruptionKind::Cancellation,
        status,
        scopes: vec![DisruptionScope::Trip("U1-out.wd.1".into())],
        starts_at: "2026-12-01T08:00:00Z".parse().unwrap(),
        ends_at: None,
        description: "No service".into(),
    };
    let active = values(DisruptionStatus::Active);
    let events = [
        SecurityEvent::disruption_created(operator, Role::Operator, disruption, &active),
        SecurityEvent::disruption_edited(operator, Role::Operator, disruption, &active, &active),
        SecurityEvent::disruption_closed(
            operator,
            Role::Operator,
            disruption,
            &active,
            &values(DisruptionStatus::Closed),
        ),
        SecurityEvent::disruption_dismissed(
            operator,
            Role::Operator,
            disruption,
            &active,
            &values(DisruptionStatus::Dismissed),
        ),
    ];
    let mut tx = pool.begin().await.unwrap();
    for event in events {
        PgAuditSink.record(&mut tx, event).await.unwrap();
    }
    tx.commit().await.unwrap();

    for kind in [
        "disruption_created",
        "disruption_edited",
        "disruption_closed",
        "disruption_dismissed",
    ] {
        let rows = audit_rows_of(&pool, kind).await;
        assert_eq!(rows.len(), 1, "{kind}");
        assert_eq!(rows[0].subject_kind.as_deref(), Some("disruption"));
        assert_eq!(
            rows[0].subject_id.as_deref(),
            Some(disruption.to_string().as_str())
        );
        assert_eq!(rows[0].actor_role.as_deref(), Some("operator"));
        let page = setup
            .api
            .get(
                &format!("/api/v1/admin/audit?kind={kind}"),
                &[("authorization", &setup.admin)],
            )
            .await;
        assert_eq!(page.status, StatusCode::OK, "{kind}");
        assert_eq!(
            page.json["items"][0]["subject"]["kind"],
            json!("disruption")
        );
    }
}

/// 012 T011 (OCC-014): a `bus_capacity_changed` entry is stored with subject kind `device` and
/// read back by the audit route with its `before` and `after`. The capacity route itself is
/// 012's US5; here the entry is written through the sink as that route will write it.
#[sqlx::test]
async fn a_bus_capacity_change_is_stored_and_read_back(pool: PgPool) {
    use contracts::auth::SecurityEvent;
    use core_api::{audit::PgAuditSink, security_events::SecurityEventSink};

    let setup = setup(&pool).await;
    common::ensure_bus(&pool, "bus-07").await;
    let mut tx = pool.begin().await.unwrap();
    PgAuditSink
        .record(
            &mut tx,
            SecurityEvent::bus_capacity_changed(setup.admin_id, "bus-07", (136, 54), (100, 40)),
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let rows = audit_rows_of(&pool, "bus_capacity_changed").await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].subject_kind.as_deref(), Some("device"));
    assert_eq!(rows[0].subject_id.as_deref(), Some("bus-07"));
    assert_eq!(rows[0].actor_role.as_deref(), Some("admin"));
    let page = setup
        .api
        .get(
            "/api/v1/admin/audit?kind=bus_capacity_changed",
            &[("authorization", &setup.admin)],
        )
        .await;
    assert_eq!(page.status, StatusCode::OK);
    let item = &page.json["items"][0];
    assert_eq!(item["kind"], json!("bus_capacity_changed"));
    assert_eq!(item["subject"]["kind"], json!("device"));
    assert_eq!(item["subject"]["id"], json!("bus-07"));
    assert_eq!(item["before"], json!({"capacity": 136, "seated": 54}));
    assert_eq!(item["after"], json!({"capacity": 100, "seated": 40}));
}
