//! Concurrent registration for one email (SC-004, AUTH-005): the unique key on `email_key`
//! decides, not a check before the insert.

mod common;

use axum::http::StatusCode;
use common::{Api, count, state};
use serde_json::json;
use sqlx::PgPool;

#[sqlx::test]
async fn one_hundred_simultaneous_registrations_create_exactly_one_account(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    let mut tasks = Vec::new();
    for n in 0..100 {
        let api = api.clone();
        // Case and spacing vary; all normalize to the same email key.
        let email = if n % 2 == 0 {
            "Racer@Example.com"
        } else {
            " racer@example.COM "
        };
        tasks.push(tokio::spawn(async move {
            api.post(
                "/api/v1/auth/register",
                &[],
                json!({"email": email, "password": format!("password number {n:03}")}),
            )
            .await
            .status
        }));
    }
    let mut created = 0;
    let mut taken = 0;
    for task in tasks {
        match task.await.unwrap() {
            StatusCode::CREATED => created += 1,
            StatusCode::CONFLICT => taken += 1,
            other => panic!("unexpected status {other}"),
        }
    }
    assert_eq!((created, taken), (1, 99));
    assert_eq!(count(&pool, "SELECT count(*) FROM accounts").await, 1);
}

#[sqlx::test]
async fn simultaneous_registrations_for_different_emails_all_succeed(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    let mut tasks = Vec::new();
    for n in 0..20 {
        let api = api.clone();
        tasks.push(tokio::spawn(async move {
            api.post(
                "/api/v1/auth/register",
                &[],
                json!({"email": format!("user{n}@example.com"), "password": "a perfectly fine password"}),
            )
            .await
            .status
        }));
    }
    for task in tasks {
        assert_eq!(task.await.unwrap(), StatusCode::CREATED);
    }
    assert_eq!(count(&pool, "SELECT count(*) FROM accounts").await, 20);
}
