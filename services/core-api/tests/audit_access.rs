//! US2: only an administrator reads the audit log, and a refusal reveals nothing about it
//! (AUD-008, FR-43; SC-005).

mod common;

use axum::http::StatusCode;
use common::{Api, Reply, bearer, insert_account, insert_device, insert_key, now, state};
use contracts::auth::{DeviceType, Role, SecurityEvent};
use core_api::{audit::PgAuditSink, bootstrap::DEV_SESSION_SECRET, security_events::emit_event};
use platform::auth::issue_session;
use sqlx::PgPool;
use uuid::Uuid;

const PASSWORD: &str = "a long staff password";
const AUDIT: &str = "/api/v1/admin/audit";

async fn record_some(pool: &PgPool) {
    for n in 0..3 {
        let mut tx = pool.begin().await.unwrap();
        let event = SecurityEvent::device_disabled(Uuid::from_u128(1), &format!("bus-{n}"));
        emit_event(&PgAuditSink, &mut tx, event).await.unwrap();
        tx.commit().await.unwrap();
    }
}

fn refusal(reply: &Reply) -> (StatusCode, serde_json::Value) {
    (reply.status, reply.json.clone())
}

#[sqlx::test]
async fn an_administrator_reads_the_log(pool: PgPool) {
    let admin = insert_account(&pool, "admin@example.com", Role::Admin, PASSWORD).await;
    record_some(&pool).await;
    let api = Api::new(state(pool));
    let reply = api
        .get(AUDIT, &[("authorization", &bearer(admin, Role::Admin))])
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json["items"].as_array().unwrap().len(), 3);
}

#[sqlx::test]
async fn no_one_else_reads_it(pool: PgPool) {
    let operator = insert_account(&pool, "ops@example.com", Role::Operator, PASSWORD).await;
    let passenger = insert_account(&pool, "pat@example.com", Role::Passenger, PASSWORD).await;
    insert_device(&pool, "bus-01", DeviceType::Bus).await;
    insert_key(&pool, "bus-01", "bus-key").await;
    insert_device(&pool, "validator-01", DeviceType::Validator).await;
    insert_key(&pool, "validator-01", "validator-key").await;
    let api = Api::new(state(pool.clone()));

    let who: Vec<(&str, Vec<(&str, String)>)> = vec![
        (
            "operator",
            vec![("authorization", bearer(operator, Role::Operator))],
        ),
        (
            "passenger",
            vec![("authorization", bearer(passenger, Role::Passenger))],
        ),
        ("bus device", vec![("x-device-key", "bus-key".to_owned())]),
        (
            "validator device",
            vec![("x-device-key", "validator-key".to_owned())],
        ),
    ];
    let call = |headers: &Vec<(&str, String)>| {
        let api = api.clone();
        let headers: Vec<(String, String)> = headers
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect();
        async move {
            let borrowed: Vec<(&str, &str)> = headers
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            api.get(AUDIT, &borrowed).await
        }
    };

    // The refusals are the same whether the log is empty or full: they reveal nothing.
    let mut empty = Vec::new();
    for (name, headers) in &who {
        let reply = call(headers).await;
        assert_eq!(reply.status, StatusCode::FORBIDDEN, "{name}");
        assert_eq!(reply.json["error"], "forbidden", "{name}");
        empty.push(refusal(&reply));
    }
    record_some(&pool).await;
    for ((name, headers), before) in who.iter().zip(&empty) {
        let reply = call(headers).await;
        assert_eq!(
            refusal(&reply),
            *before,
            "{name}: the refusal changed once entries existed"
        );
        assert!(reply.json.get("items").is_none(), "{name}");
        assert!(!reply.json.to_string().contains("bus-"), "{name}");
    }
}

#[sqlx::test]
async fn a_caller_without_a_valid_credential_is_unauthenticated(pool: PgPool) {
    let admin = insert_account(&pool, "admin@example.com", Role::Admin, PASSWORD).await;
    record_some(&pool).await;
    let api = Api::new(state(pool));

    let none = api.get(AUDIT, &[]).await;
    assert_eq!(none.status, StatusCode::UNAUTHORIZED);
    assert_eq!(none.json["error"], "unauthenticated");

    let expired = issue_session(
        DEV_SESSION_SECRET.as_bytes(),
        admin,
        Role::Admin,
        now() - 7200,
    )
    .unwrap();
    let reply = api
        .get(AUDIT, &[("authorization", &format!("Bearer {expired}"))])
        .await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);

    let valid = bearer(admin, Role::Admin);
    let mut tampered = valid.clone();
    let last = tampered.pop().unwrap();
    tampered.push(if last == 'A' { 'B' } else { 'A' });
    let reply = api.get(AUDIT, &[("authorization", &tampered)]).await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);

    let wrong_key = issue_session(
        b"another secret of at least 32 bytes!!!!",
        admin,
        Role::Admin,
        now(),
    )
    .unwrap();
    let reply = api
        .get(AUDIT, &[("authorization", &format!("Bearer {wrong_key}"))])
        .await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);

    // An unknown device key is not a credential either.
    let reply = api.get(AUDIT, &[("x-device-key", "not-a-key")]).await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    assert!(none.json.get("items").is_none());
}

#[sqlx::test]
async fn a_disabled_administrator_is_refused_at_once(pool: PgPool) {
    let first = insert_account(&pool, "first@example.com", Role::Admin, PASSWORD).await;
    let second = insert_account(&pool, "second@example.com", Role::Admin, PASSWORD).await;
    record_some(&pool).await;
    let api = Api::new(state(pool.clone()));
    let auth = bearer(second, Role::Admin);
    assert_eq!(
        api.get(AUDIT, &[("authorization", &auth)]).await.status,
        StatusCode::OK
    );
    sqlx::query("UPDATE accounts SET disabled_at = now() WHERE id = $1")
        .bind(second)
        .execute(&pool)
        .await
        .unwrap();
    let reply = api.get(AUDIT, &[("authorization", &auth)]).await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    assert!(reply.json.get("items").is_none());
    let _ = first;
}
