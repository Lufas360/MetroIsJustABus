//! US1: no secret and no typed email is ever stored, and a network address is stored only on
//! entries made by staff (AUD-006, AUD-013, AUD-015; SC-003).

mod common;

use axum::http::StatusCode;
use common::{Api, audit_dump, audit_rows, bearer, insert_account, state};
use contracts::auth::Role;
use serde_json::json;
use sqlx::PgPool;

const ADDRESS: &str = "203.0.113.7";
const STAFF_PASSWORD: &str = "the first staff secret";
const PASSENGER_PASSWORD: &str = "the passenger secret";
const CHANGED_PASSWORD: &str = "the changed secret value";
const RESET_PASSWORD: &str = "the reset secret value";
const TYPED_EMAIL: &str = "Typo.Person@Example.org";
const PASTED_PASSWORD: &str = "correct horse battery staple";

#[sqlx::test]
async fn nothing_secret_and_nothing_typed_reaches_the_audit_log(pool: PgPool) {
    let admin = insert_account(&pool, "admin@example.com", Role::Admin, STAFF_PASSWORD).await;
    let api = Api::new(state(pool.clone()));
    let auth = bearer(admin, Role::Admin);
    let as_admin = |method: &'static str, path: String, body: Option<serde_json::Value>| {
        let api = api.clone();
        let auth = auth.clone();
        async move {
            api.call(
                method,
                &path,
                &[("authorization", &auth), ("x-forwarded-for", ADDRESS)],
                body,
            )
            .await
        }
    };

    // Every kind of audited action, with secrets everywhere a careless implementation could
    // copy one from.
    let staff = as_admin(
        "POST",
        "/api/v1/admin/staff".into(),
        Some(json!({"email": "ops@example.com", "role": "operator", "initial_password": STAFF_PASSWORD})),
    )
    .await;
    let staff_id = staff.json["id"].as_str().unwrap().to_owned();
    api.post(
        "/api/v1/auth/register",
        &[("x-forwarded-for", ADDRESS)],
        json!({"email": "pat@example.com", "password": PASSENGER_PASSWORD}),
    )
    .await;
    let signed_in = api
        .post(
            "/api/v1/auth/login",
            &[("x-forwarded-for", ADDRESS)],
            json!({"email": "ops@example.com", "password": STAFF_PASSWORD}),
        )
        .await;
    assert_eq!(signed_in.status, StatusCode::OK);
    let token = signed_in.json["access_token"].as_str().unwrap().to_owned();
    api.post(
        "/api/v1/auth/login",
        &[("x-forwarded-for", ADDRESS)],
        json!({"email": TYPED_EMAIL, "password": PASTED_PASSWORD}),
    )
    .await;
    api.post(
        "/api/v1/auth/login",
        &[("x-forwarded-for", ADDRESS)],
        json!({"email": PASTED_PASSWORD, "password": "x"}),
    )
    .await;
    for _ in 0..8 {
        api.post(
            "/api/v1/auth/login",
            &[("x-forwarded-for", ADDRESS)],
            json!({"email": TYPED_EMAIL, "password": "wrong"}),
        )
        .await;
    }
    let changed = api
        .post(
            "/api/v1/auth/password",
            &[
                ("authorization", &format!("Bearer {token}")),
                ("x-forwarded-for", ADDRESS),
            ],
            json!({"current_password": STAFF_PASSWORD, "new_password": CHANGED_PASSWORD}),
        )
        .await;
    assert_eq!(changed.status, StatusCode::NO_CONTENT);
    as_admin(
        "POST",
        format!("/api/v1/admin/staff/{staff_id}/password"),
        Some(json!({"new_password": RESET_PASSWORD})),
    )
    .await;
    as_admin(
        "POST",
        "/api/v1/admin/devices".into(),
        Some(json!({"id": "bus-09", "name": "Bus 09", "device_type": "bus"})),
    )
    .await;
    let issued = as_admin(
        "POST",
        "/api/v1/admin/devices/bus-09/keys".into(),
        Some(json!(null)),
    )
    .await;
    let key = issued.json["key"].as_str().unwrap().to_owned();
    let key_id = issued.json["key_id"].as_str().unwrap().to_owned();
    as_admin(
        "POST",
        format!("/api/v1/admin/device-keys/{key_id}/revoke"),
        None,
    )
    .await;
    as_admin("POST", "/api/v1/admin/devices/bus-09/disable".into(), None).await;
    as_admin(
        "POST",
        format!("/api/v1/admin/staff/{staff_id}/disable"),
        None,
    )
    .await;

    let dump = audit_dump(&pool).await;
    assert!(
        dump.lines().count() >= 14,
        "the scenario must have produced entries:\n{dump}"
    );

    let hashes: Vec<String> = sqlx::query_scalar("SELECT password_hash FROM accounts")
        .fetch_all(&pool)
        .await
        .unwrap();
    let key_hash_hex: String =
        sqlx::query_scalar("SELECT encode(key_hash, 'hex') FROM device_keys")
            .fetch_one(&pool)
            .await
            .unwrap();
    let mut secrets: Vec<String> = vec![
        STAFF_PASSWORD.into(),
        PASSENGER_PASSWORD.into(),
        CHANGED_PASSWORD.into(),
        RESET_PASSWORD.into(),
        PASTED_PASSWORD.into(),
        token.clone(),
        key.clone(),
        key_hash_hex,
        "$argon2".into(),
        TYPED_EMAIL.into(),
        TYPED_EMAIL.to_lowercase(),
        "typo.person".into(),
        "wrong".into(),
    ];
    secrets.extend(hashes);
    let lowered = dump.to_lowercase();
    for secret in &secrets {
        assert!(
            !lowered.contains(&secret.to_lowercase()),
            "an audit entry contains {:?}",
            &secret[..secret.len().min(12)]
        );
    }
    // The key hint is not secret and is recorded, the key is not.
    assert!(dump.contains(&key[..8]));
    assert!(!dump.contains(&key));
}

#[sqlx::test]
async fn an_address_is_stored_only_on_entries_made_by_staff(pool: PgPool) {
    let admin = insert_account(&pool, "admin@example.com", Role::Admin, STAFF_PASSWORD).await;
    let api = Api::new(state(pool.clone()));
    api.post(
        "/api/v1/auth/register",
        &[("x-forwarded-for", ADDRESS)],
        json!({"email": "pat@example.com", "password": PASSENGER_PASSWORD}),
    )
    .await;
    api.post(
        "/api/v1/auth/login",
        &[("x-forwarded-for", ADDRESS)],
        json!({"email": "pat@example.com", "password": PASSENGER_PASSWORD}),
    )
    .await;
    api.post(
        "/api/v1/auth/login",
        &[("x-forwarded-for", ADDRESS)],
        json!({"email": "admin@example.com", "password": "wrong password"}),
    )
    .await;
    api.post(
        "/api/v1/auth/login",
        &[("x-forwarded-for", ADDRESS)],
        json!({"email": "admin@example.com", "password": STAFF_PASSWORD}),
    )
    .await;
    api.call(
        "POST",
        "/api/v1/admin/devices",
        &[
            ("authorization", &bearer(admin, Role::Admin)),
            ("x-forwarded-for", ADDRESS),
        ],
        Some(json!({"id": "bus-01", "name": "Bus 01", "device_type": "bus"})),
    )
    .await;

    let rows = audit_rows(&pool).await;
    assert!(rows.len() >= 5);
    let with_address: Vec<_> = rows.iter().filter(|r| r.address.is_some()).collect();
    assert!(!with_address.is_empty());
    for row in &rows {
        if let Some(address) = row.address.as_deref() {
            assert_eq!(address, ADDRESS);
            assert!(
                matches!(row.actor_role.as_deref(), Some("operator" | "admin")),
                "only staff entries carry an address: {row:?}"
            );
        }
        if row.actor_role.as_deref() == Some("passenger") || row.actor_kind != "account" {
            assert_eq!(row.address, None, "{row:?}");
        }
    }
    // A staff sign-in and a staff change both carry it.
    assert!(
        rows.iter()
            .any(|r| r.kind == "sign_in" && r.address.is_some())
    );
    assert!(
        rows.iter()
            .any(|r| r.kind == "device_registered" && r.address.is_some())
    );
    // A passenger's sign-in and a failed sign-in of a staff email do not.
    assert!(
        rows.iter()
            .any(|r| r.kind == "sign_in" && r.address.is_none())
    );
    assert!(
        rows.iter()
            .any(|r| r.kind == "sign_in_failed" && r.address.is_none())
    );
}

/// Inserts a row directly, to prove the table refuses what the rules forbid.
async fn insert_raw(
    pool: &PgPool,
    columns: &str,
    values: &str,
) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
    sqlx::query(&format!(
        "INSERT INTO audit_log (occurred_at, kind, actor_kind, {columns}) VALUES (now(), 'sign_in', 'account', {values})"
    ))
    .execute(pool)
    .await
}

#[sqlx::test]
async fn the_table_refuses_an_address_on_a_row_that_is_not_staff_made(pool: PgPool) {
    insert_raw(
        &pool,
        "actor_id, actor_role, address",
        "'00000000-0000-0000-0000-0000000000a1', 'admin', '203.0.113.7'",
    )
    .await
    .expect("a staff row may carry an address");
    insert_raw(
        &pool,
        "actor_id, actor_role, address",
        "'00000000-0000-0000-0000-0000000000a2', 'operator', '203.0.113.7'",
    )
    .await
    .expect("an operator row may carry an address");
    for role in ["'passenger'", "NULL"] {
        let refused = insert_raw(
            &pool,
            "actor_id, actor_role, address",
            &format!("'00000000-0000-0000-0000-0000000000a3', {role}, '203.0.113.7'"),
        )
        .await;
        assert!(refused.is_err(), "role {role} must not carry an address");
    }
    let too_long = format!("'{}'", "1".repeat(65));
    assert!(
        insert_raw(
            &pool,
            "actor_id, actor_role, address",
            &format!("'00000000-0000-0000-0000-0000000000a4', 'admin', {too_long}")
        )
        .await
        .is_err(),
        "an address over 64 characters is refused"
    );
}

#[sqlx::test]
async fn the_table_refuses_oversized_values_and_inconsistent_rows(pool: PgPool) {
    let big = format!("'{{\"v\": \"{}\"}}'::jsonb", "x".repeat(4096));
    assert!(
        insert_raw(
            &pool,
            "actor_id, before",
            &format!("'00000000-0000-0000-0000-0000000000a1', {big}")
        )
        .await
        .is_err(),
        "a before value over 4096 bytes is refused"
    );
    assert!(
        insert_raw(
            &pool,
            "actor_id, after",
            &format!("'00000000-0000-0000-0000-0000000000a1', {big}")
        )
        .await
        .is_err(),
        "an after value over 4096 bytes is refused"
    );
    insert_raw(
        &pool,
        "actor_id, after",
        "'00000000-0000-0000-0000-0000000000a1', '{\"disabled\": true}'::jsonb",
    )
    .await
    .expect("a small value is stored");
    // A system actor has no id, every other actor has one.
    assert!(insert_raw(&pool, "actor_id", "NULL").await.is_err());
    assert!(
        sqlx::query("INSERT INTO audit_log (occurred_at, kind, actor_kind, actor_id) VALUES (now(), 'account_created', 'system', 'x')")
            .execute(&pool)
            .await
            .is_err()
    );
    sqlx::query("INSERT INTO audit_log (occurred_at, kind, actor_kind) VALUES (now(), 'account_created', 'system')")
        .execute(&pool)
        .await
        .expect("a system actor has no id");
    // An account is named by a uuid, as actor or as subject.
    assert!(insert_raw(&pool, "actor_id", "'actor-7'").await.is_err());
    assert!(
        insert_raw(
            &pool,
            "actor_id, subject_kind, subject_id",
            "'00000000-0000-0000-0000-0000000000a1', 'account', 'not-a-uuid'"
        )
        .await
        .is_err()
    );
    insert_raw(
        &pool,
        "actor_id, subject_kind, subject_id",
        "'00000000-0000-0000-0000-0000000000a1', 'device', 'bus-01'",
    )
    .await
    .expect("a device is named by its id");
    // A subject is named by kind and id together.
    assert!(
        insert_raw(
            &pool,
            "actor_id, subject_kind",
            "'00000000-0000-0000-0000-0000000000a1', 'account'"
        )
        .await
        .is_err()
    );
    assert!(
        insert_raw(
            &pool,
            "actor_id, subject_id",
            "'00000000-0000-0000-0000-0000000000a1', 'x'"
        )
        .await
        .is_err()
    );
    assert!(
        insert_raw(
            &pool,
            "actor_id, subject_kind, subject_id",
            "'00000000-0000-0000-0000-0000000000a1', 'ticket', 'x'"
        )
        .await
        .is_err(),
        "an unknown subject kind is refused"
    );
    assert!(
        sqlx::query("INSERT INTO audit_log (occurred_at, kind, actor_kind, actor_id) VALUES (now(), 'Not Snake', 'account', '00000000-0000-0000-0000-0000000000a1')")
            .execute(&pool)
            .await
            .is_err(),
        "a kind must be snake case"
    );
}
