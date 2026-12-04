//! US5: an administrator creates, lists, disables and resets the password of staff
//! (AUTH-006, 007; clarification Q1).

mod common;

use axum::http::StatusCode;
use common::{Api, Recorder, bearer, count, insert_account, state};
use contracts::auth::{Role, SecurityEventKind};
use serde_json::json;
use sqlx::PgPool;
use std::sync::Arc;

const PASSWORD: &str = "a long staff password";

struct Setup {
    api: Api,
    admin: String,
    admin_id: uuid::Uuid,
    recorder: Recorder,
}

async fn setup(pool: &PgPool) -> Setup {
    let admin_id = insert_account(pool, "admin@example.com", Role::Admin, PASSWORD).await;
    let recorder = Recorder::default();
    let mut app_state = state(pool.clone());
    app_state.events = Arc::new(recorder.clone());
    Setup {
        api: Api::new(app_state),
        admin: bearer(admin_id, Role::Admin),
        admin_id,
        recorder,
    }
}

impl Setup {
    async fn create(&self, auth: &str, email: &str, role: &str, password: &str) -> common::Reply {
        self.api
            .post(
                "/api/v1/admin/staff",
                &[("authorization", auth)],
                json!({"email": email, "role": role, "initial_password": password}),
            )
            .await
    }

    async fn login(&self, email: &str, password: &str) -> common::Reply {
        self.api
            .post(
                "/api/v1/auth/login",
                &[("x-forwarded-for", "10.1.1.1")],
                json!({"email": email, "password": password}),
            )
            .await
    }
}

#[sqlx::test]
async fn an_admin_creates_an_operator_who_reaches_operator_routes_but_not_admin_routes(
    pool: PgPool,
) {
    let s = setup(&pool).await;
    let created = s
        .create(&s.admin, "Ops@Example.com", "operator", PASSWORD)
        .await;
    assert_eq!(created.status, StatusCode::CREATED);
    assert_eq!(created.json["email"], "Ops@Example.com");
    assert_eq!(created.json["role"], "operator");
    assert_eq!(created.json["disabled"], false);
    assert!(created.json["created_at"].is_string());
    assert!(!created.json.to_string().contains(PASSWORD));

    let created_by: Option<uuid::Uuid> =
        sqlx::query_scalar("SELECT created_by FROM accounts WHERE email_key = 'ops@example.com'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(created_by, Some(s.admin_id));

    let signed_in = s.login("ops@example.com", PASSWORD).await;
    assert_eq!(signed_in.status, StatusCode::OK);
    let auth = format!(
        "Bearer {}",
        signed_in.json["access_token"].as_str().unwrap()
    );
    let operator_route = s
        .api
        .post(
            "/api/v1/admin/lines",
            &[("authorization", &auth)],
            json!({}),
        )
        .await;
    // Served: the route itself refuses the empty body (005 implemented it), not the access layer.
    assert_eq!(operator_route.status, StatusCode::UNPROCESSABLE_ENTITY);
    let admin_route = s
        .api
        .get("/api/v1/admin/staff", &[("authorization", &auth)])
        .await;
    assert_eq!(admin_route.status, StatusCode::FORBIDDEN);

    let kinds: Vec<_> = s
        .recorder
        .0
        .lock()
        .unwrap()
        .iter()
        .map(|e| e.kind)
        .collect();
    assert!(kinds.contains(&SecurityEventKind::AccountCreated));
}

#[sqlx::test]
async fn an_admin_can_create_another_admin_and_list_staff_only(pool: PgPool) {
    let s = setup(&pool).await;
    assert_eq!(
        s.create(&s.admin, "second@example.com", "admin", PASSWORD)
            .await
            .status,
        StatusCode::CREATED
    );
    insert_account(&pool, "passenger@example.com", Role::Passenger, PASSWORD).await;
    let listed = s
        .api
        .get("/api/v1/admin/staff", &[("authorization", &s.admin)])
        .await;
    assert_eq!(listed.status, StatusCode::OK);
    let emails: Vec<_> = listed
        .json
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["email"].as_str().unwrap())
        .collect();
    assert_eq!(
        emails,
        ["admin@example.com", "second@example.com"],
        "no passengers in the staff list"
    );
    for item in listed.json.as_array().unwrap() {
        assert!(item.get("password_hash").is_none());
        assert!(item["role"] == "admin" || item["role"] == "operator");
    }
}

#[sqlx::test]
async fn passengers_and_operators_cannot_create_staff(pool: PgPool) {
    let s = setup(&pool).await;
    let passenger = insert_account(&pool, "p@example.com", Role::Passenger, PASSWORD).await;
    let operator = insert_account(&pool, "o@example.com", Role::Operator, PASSWORD).await;
    for auth in [
        bearer(passenger, Role::Passenger),
        bearer(operator, Role::Operator),
    ] {
        let reply = s.create(&auth, "new@example.com", "admin", PASSWORD).await;
        assert_eq!(reply.status, StatusCode::FORBIDDEN);
    }
    let anonymous = s
        .api
        .post(
            "/api/v1/admin/staff",
            &[],
            json!({"email": "n@example.com", "role": "admin", "initial_password": PASSWORD}),
        )
        .await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    assert_eq!(count(&pool, "SELECT count(*) FROM accounts").await, 3);
}

#[sqlx::test]
async fn an_existing_email_in_any_case_is_email_taken(pool: PgPool) {
    let s = setup(&pool).await;
    for email in ["ADMIN@EXAMPLE.COM", " admin@example.com "] {
        let reply = s.create(&s.admin, email, "operator", PASSWORD).await;
        assert_eq!(reply.status, StatusCode::CONFLICT, "{email}");
        assert_eq!(reply.json["error"], "email_taken");
    }
    assert_eq!(count(&pool, "SELECT count(*) FROM accounts").await, 1);
}

#[sqlx::test]
async fn only_operator_or_admin_roles_and_valid_input_are_accepted(pool: PgPool) {
    let s = setup(&pool).await;
    for role in ["passenger", "device", "root", ""] {
        let reply = s.create(&s.admin, "x@example.com", role, PASSWORD).await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{role}");
        assert_eq!(reply.json["error"], "invalid_request");
    }
    let weak = s
        .create(&s.admin, "x@example.com", "operator", "short")
        .await;
    assert_eq!(weak.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(weak.json["error"], "weak_password");
    let bad_email = s
        .create(&s.admin, "not-an-email", "operator", PASSWORD)
        .await;
    assert_eq!(bad_email.json["error"], "invalid_request");
    assert_eq!(count(&pool, "SELECT count(*) FROM accounts").await, 1);
}

#[sqlx::test]
async fn disabling_staff_stops_sign_in_and_existing_tokens_at_the_next_request(pool: PgPool) {
    let s = setup(&pool).await;
    let operator = insert_account(&pool, "ops@example.com", Role::Operator, PASSWORD).await;
    let token = bearer(operator, Role::Operator);
    let call = || async {
        s.api
            .post(
                "/api/v1/admin/lines",
                &[("authorization", &token)],
                json!({}),
            )
            .await
            .status
    };
    // Served: the route itself refuses the empty body (005 implemented it).
    assert_eq!(call().await, StatusCode::UNPROCESSABLE_ENTITY);

    let disabled = s
        .api
        .post(
            &format!("/api/v1/admin/staff/{operator}/disable"),
            &[("authorization", &s.admin)],
            json!(null),
        )
        .await;
    assert_eq!(disabled.status, StatusCode::NO_CONTENT);

    assert_eq!(call().await, StatusCode::UNAUTHORIZED);
    assert_eq!(
        s.login("ops@example.com", PASSWORD).await.status,
        StatusCode::UNAUTHORIZED
    );
    // Repeating is fine and emits no second event.
    let again = s
        .api
        .post(
            &format!("/api/v1/admin/staff/{operator}/disable"),
            &[("authorization", &s.admin)],
            json!(null),
        )
        .await;
    assert_eq!(again.status, StatusCode::NO_CONTENT);
    let events = s
        .recorder
        .0
        .lock()
        .unwrap()
        .iter()
        .filter(|e| e.kind == SecurityEventKind::AccountDisabled)
        .count();
    assert_eq!(events, 1);
}

#[sqlx::test]
async fn only_staff_can_be_disabled_and_unknown_ids_are_not_found(pool: PgPool) {
    let s = setup(&pool).await;
    let passenger = insert_account(&pool, "p@example.com", Role::Passenger, PASSWORD).await;
    for id in [
        passenger.to_string(),
        uuid::Uuid::new_v4().to_string(),
        "not-a-uuid".to_owned(),
    ] {
        let reply = s
            .api
            .post(
                &format!("/api/v1/admin/staff/{id}/disable"),
                &[("authorization", &s.admin)],
                json!(null),
            )
            .await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{id}");
        assert_eq!(reply.json["error"], "not_found");
    }
    let still_active: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT disabled_at FROM accounts WHERE id = $1")
            .bind(passenger)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(still_active.is_none());
}

#[sqlx::test]
async fn an_admin_sets_a_new_password_for_staff_who_forgot_theirs(pool: PgPool) {
    let s = setup(&pool).await;
    let operator = insert_account(&pool, "ops@example.com", Role::Operator, PASSWORD).await;
    let set = s
        .api
        .post(
            &format!("/api/v1/admin/staff/{operator}/password"),
            &[("authorization", &s.admin)],
            json!({"new_password": "a replacement password"}),
        )
        .await;
    assert_eq!(set.status, StatusCode::NO_CONTENT);
    assert_eq!(
        s.login("ops@example.com", PASSWORD).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        s.login("ops@example.com", "a replacement password")
            .await
            .status,
        StatusCode::OK
    );

    let kinds: Vec<_> = s
        .recorder
        .0
        .lock()
        .unwrap()
        .iter()
        .map(|e| e.kind)
        .collect();
    assert!(kinds.contains(&SecurityEventKind::StaffPasswordSet));
    assert!(!format!("{:?}", s.recorder.0.lock().unwrap()).contains("a replacement password"));
}

#[sqlx::test]
async fn setting_a_staff_password_enforces_the_rules_and_the_target_kind(pool: PgPool) {
    let s = setup(&pool).await;
    let operator = insert_account(&pool, "ops@example.com", Role::Operator, PASSWORD).await;
    let passenger = insert_account(&pool, "p@example.com", Role::Passenger, PASSWORD).await;
    let weak = s
        .api
        .post(
            &format!("/api/v1/admin/staff/{operator}/password"),
            &[("authorization", &s.admin)],
            json!({"new_password": "short"}),
        )
        .await;
    assert_eq!(weak.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(weak.json["error"], "weak_password");
    let not_staff = s
        .api
        .post(
            &format!("/api/v1/admin/staff/{passenger}/password"),
            &[("authorization", &s.admin)],
            json!({"new_password": "a replacement password"}),
        )
        .await;
    assert_eq!(not_staff.status, StatusCode::NOT_FOUND);
    assert_eq!(
        s.login("ops@example.com", PASSWORD).await.status,
        StatusCode::OK
    );
    assert_eq!(
        s.login("p@example.com", PASSWORD).await.status,
        StatusCode::OK
    );
}
