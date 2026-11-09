//! US1: sign-up, sign-in, own identity and own password (AUTH-001, 004, 005, 020).

mod common;

use axum::http::StatusCode;
use common::{Api, Recorder, bearer, count, insert_account, state};
use contracts::auth::{Role, SecurityEventKind};
use serde_json::json;
use sqlx::PgPool;
use std::sync::Arc;

const PASSWORD: &str = "correct horse battery";

async fn register(api: &Api, email: &str, password: &str) -> common::Reply {
    api.post(
        "/api/v1/auth/register",
        &[],
        json!({"email": email, "password": password}),
    )
    .await
}

async fn login(api: &Api, email: &str, password: &str) -> common::Reply {
    api.post(
        "/api/v1/auth/login",
        &[("x-forwarded-for", "10.0.0.1")],
        json!({"email": email, "password": password}),
    )
    .await
}

#[sqlx::test]
async fn register_then_sign_in_then_me_returns_a_passenger(pool: PgPool) {
    let api = Api::new(state(pool.clone()));

    let created = register(&api, "Alice@Example.com", PASSWORD).await;
    assert_eq!(created.status, StatusCode::CREATED);
    assert_eq!(created.json["email"], "Alice@Example.com");
    assert_eq!(created.json["role"], "passenger");
    assert!(created.json["id"].is_string());
    assert!(created.json.get("password").is_none());
    assert!(created.json.get("password_hash").is_none());

    let signed_in = login(&api, "alice@example.com", PASSWORD).await;
    assert_eq!(signed_in.status, StatusCode::OK);
    assert_eq!(signed_in.json["token_type"], "Bearer");
    assert_eq!(signed_in.json["expires_in"], 3600);
    let token = signed_in.json["access_token"].as_str().unwrap();

    let me = api
        .get(
            "/api/v1/auth/me",
            &[("authorization", &format!("Bearer {token}"))],
        )
        .await;
    assert_eq!(me.status, StatusCode::OK);
    assert_eq!(me.json["id"], created.json["id"]);
    assert_eq!(me.json["email"], "Alice@Example.com");
    assert_eq!(me.json["role"], "passenger");
}

#[sqlx::test]
async fn a_second_registration_in_another_case_or_with_spaces_is_email_taken(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    assert_eq!(
        register(&api, "alice@example.com", PASSWORD).await.status,
        StatusCode::CREATED
    );
    let before: String = sqlx::query_scalar("SELECT password_hash FROM accounts")
        .fetch_one(&pool)
        .await
        .unwrap();

    for email in [
        "ALICE@EXAMPLE.COM",
        "  alice@example.com ",
        "Alice@Example.Com",
    ] {
        let again = register(&api, email, "another long password").await;
        assert_eq!(again.status, StatusCode::CONFLICT, "{email}");
        assert_eq!(again.json["error"], "email_taken");
    }

    assert_eq!(count(&pool, "SELECT count(*) FROM accounts").await, 1);
    let after: String = sqlx::query_scalar("SELECT password_hash FROM accounts")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(before, after, "the existing account is unchanged");
}

#[sqlx::test]
async fn a_role_in_the_body_is_ignored(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    let created = api
        .post(
            "/api/v1/auth/register",
            &[],
            json!({"email": "mallory@example.com", "password": PASSWORD, "role": "admin"}),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED);
    assert_eq!(created.json["role"], "passenger");
    let role: String = sqlx::query_scalar("SELECT role FROM accounts")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(role, "passenger");
}

#[sqlx::test]
async fn invalid_registrations_are_refused_with_the_rule_named(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    let cases = [
        ("short@example.com", "short", "weak_password", "10 to 128"),
        (
            "same@example.com",
            "same@example.com",
            "weak_password",
            "email",
        ),
        (
            "common@example.com",
            "password123",
            "weak_password",
            "common",
        ),
    ];
    for (email, password, code, rule) in cases {
        let reply = register(&api, email, password).await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{password}");
        assert_eq!(reply.json["error"], code);
        assert!(
            reply.json["message"].as_str().unwrap().contains(rule),
            "{:?}",
            reply.json
        );
    }
    let bad_email = register(&api, "not-an-email", PASSWORD).await;
    assert_eq!(bad_email.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(bad_email.json["error"], "invalid_request");
    assert_eq!(count(&pool, "SELECT count(*) FROM accounts").await, 0);
}

#[sqlx::test]
async fn malformed_bodies_are_invalid_requests(pool: PgPool) {
    let api = Api::new(state(pool));
    for body in [
        json!({}),
        json!({"email": "a@b.cd"}),
        json!({"email": 5, "password": 6}),
        json!([]),
    ] {
        let reply = api.post("/api/v1/auth/register", &[], body).await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(reply.json["error"], "invalid_request");
    }
}

#[sqlx::test]
async fn wrong_password_and_unknown_email_give_identical_responses(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    insert_account(&pool, "alice@example.com", Role::Passenger, PASSWORD).await;

    let wrong = login(&api, "alice@example.com", "not the password").await;
    let unknown = login(&api, "nobody@example.com", "not the password").await;
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
    assert_eq!(unknown.status, StatusCode::UNAUTHORIZED);
    assert_eq!(wrong.json["error"], "invalid_credentials");
    assert_eq!(wrong.json, unknown.json);
    assert!(wrong.headers.get("retry-after").is_none());
}

#[sqlx::test]
async fn the_sixth_failure_for_one_email_is_rate_limited_and_success_clears_it(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    insert_account(&pool, "alice@example.com", Role::Passenger, PASSWORD).await;

    for attempt in 1..=4 {
        let reply = login(&api, "alice@example.com", "wrong password").await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "attempt {attempt}");
    }
    // A success clears the counter, so four more failures are still allowed.
    assert_eq!(
        login(&api, "alice@example.com", PASSWORD).await.status,
        StatusCode::OK
    );
    for attempt in 1..=5 {
        let reply = login(&api, "ALICE@example.com", "wrong password").await;
        assert_eq!(
            reply.status,
            StatusCode::UNAUTHORIZED,
            "attempt {attempt} after reset"
        );
    }
    let blocked = login(&api, "alice@example.com", "wrong password").await;
    assert_eq!(blocked.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(blocked.json["error"], "rate_limited");
    let retry: u64 = blocked.headers["retry-after"]
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!((1..=900).contains(&retry), "{retry}");

    // Even the right password waits while blocked, and other emails are unaffected.
    assert_eq!(
        login(&api, "alice@example.com", PASSWORD).await.status,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(
        login(&api, "bob@example.com", "wrong password")
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
}

#[sqlx::test]
async fn a_disabled_account_cannot_sign_in(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    let id = insert_account(&pool, "alice@example.com", Role::Passenger, PASSWORD).await;
    sqlx::query("UPDATE accounts SET disabled_at = now() WHERE id = $1")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    let reply = login(&api, "alice@example.com", PASSWORD).await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    assert_eq!(reply.json["error"], "invalid_credentials");
}

#[sqlx::test]
async fn changing_the_password_replaces_the_old_one(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    let id = insert_account(&pool, "alice@example.com", Role::Passenger, PASSWORD).await;
    let auth = bearer(id, Role::Passenger);

    let changed = api
        .post(
            "/api/v1/auth/password",
            &[("authorization", &auth)],
            json!({"current_password": PASSWORD, "new_password": "a brand new password"}),
        )
        .await;
    assert_eq!(changed.status, StatusCode::NO_CONTENT);

    assert_eq!(
        login(&api, "alice@example.com", PASSWORD).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        login(&api, "alice@example.com", "a brand new password")
            .await
            .status,
        StatusCode::OK
    );
}

#[sqlx::test]
async fn a_wrong_current_password_changes_nothing_and_counts_toward_the_limit(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    let id = insert_account(&pool, "alice@example.com", Role::Passenger, PASSWORD).await;
    let auth = bearer(id, Role::Passenger);
    let before: String = sqlx::query_scalar("SELECT password_hash FROM accounts")
        .fetch_one(&pool)
        .await
        .unwrap();

    let attempt = || async {
        api.post(
            "/api/v1/auth/password",
            &[("authorization", &auth), ("x-forwarded-for", "10.0.0.2")],
            json!({"current_password": "wrong password", "new_password": "a brand new password"}),
        )
        .await
    };
    for _ in 0..5 {
        let reply = attempt().await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
        assert_eq!(reply.json["error"], "invalid_credentials");
    }
    assert_eq!(attempt().await.status, StatusCode::TOO_MANY_REQUESTS);

    let after: String = sqlx::query_scalar("SELECT password_hash FROM accounts")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(before, after);
}

#[sqlx::test]
async fn the_new_password_must_satisfy_the_same_rules(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    let id = insert_account(&pool, "alice@example.com", Role::Passenger, PASSWORD).await;
    let auth = bearer(id, Role::Passenger);
    for (new_password, rule) in [
        ("short", "10 to 128"),
        ("alice@example.com", "email"),
        ("password123", "common"),
    ] {
        let reply = api
            .post(
                "/api/v1/auth/password",
                &[("authorization", &auth)],
                json!({"current_password": PASSWORD, "new_password": new_password}),
            )
            .await;
        assert_eq!(
            reply.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{new_password}"
        );
        assert_eq!(reply.json["error"], "weak_password");
        assert!(reply.json["message"].as_str().unwrap().contains(rule));
    }
    assert_eq!(
        login(&api, "alice@example.com", PASSWORD).await.status,
        StatusCode::OK
    );
}

#[sqlx::test]
async fn account_events_are_emitted_without_secrets(pool: PgPool) {
    let recorder = Recorder::default();
    let mut app_state = state(pool.clone());
    app_state.events = Arc::new(recorder.clone());
    let api = Api::new(app_state);

    register(&api, "alice@example.com", PASSWORD).await;
    login(&api, "alice@example.com", "wrong password").await;
    login(&api, "alice@example.com", PASSWORD).await;

    let events = recorder.0.lock().unwrap().clone();
    let kinds: Vec<_> = events.iter().map(|e| e.kind).collect();
    assert_eq!(
        kinds,
        [
            SecurityEventKind::AccountCreated,
            SecurityEventKind::SignInFailed,
            SecurityEventKind::SignIn
        ]
    );
    let dump = format!("{events:?}");
    assert!(!dump.contains(PASSWORD));
    assert!(!dump.contains("wrong password"));
}
