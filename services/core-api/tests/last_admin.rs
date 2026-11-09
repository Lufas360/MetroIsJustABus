//! The system cannot lock itself out: at least one administrator stays active under any
//! interleaving of disable calls (AUTH-021, SC-003).

mod common;

use axum::http::StatusCode;
use common::{Api, bearer, count, insert_account, state};
use contracts::auth::Role;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

async fn disable(api: &Api, as_admin: Uuid, target: Uuid) -> common::Reply {
    api.post(
        &format!("/api/v1/admin/staff/{target}/disable"),
        &[("authorization", &bearer(as_admin, Role::Admin))],
        json!(null),
    )
    .await
}

async fn active_admins(pool: &PgPool) -> i64 {
    count(
        pool,
        "SELECT count(*) FROM accounts WHERE role = 'admin' AND disabled_at IS NULL",
    )
    .await
}

#[sqlx::test]
async fn the_only_admin_cannot_be_disabled(pool: PgPool) {
    let only = insert_account(&pool, "only@example.com", Role::Admin, "a long password").await;
    let api = Api::new(state(pool.clone()));
    let reply = disable(&api, only, only).await;
    assert_eq!(reply.status, StatusCode::CONFLICT);
    assert_eq!(reply.json["error"], "last_admin");
    assert_eq!(active_admins(&pool).await, 1);
}

#[sqlx::test]
async fn an_admin_can_be_disabled_while_another_remains(pool: PgPool) {
    let a = insert_account(&pool, "a@example.com", Role::Admin, "a long password").await;
    let b = insert_account(&pool, "b@example.com", Role::Admin, "a long password").await;
    let api = Api::new(state(pool.clone()));
    assert_eq!(disable(&api, a, b).await.status, StatusCode::NO_CONTENT);
    assert_eq!(active_admins(&pool).await, 1);
    // B is now disabled, so its own token no longer works, and A cannot disable itself.
    assert_eq!(disable(&api, b, a).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(disable(&api, a, a).await.status, StatusCode::CONFLICT);
    assert_eq!(active_admins(&pool).await, 1);
}

#[sqlx::test]
async fn disabling_operators_never_counts_against_the_admin_floor(pool: PgPool) {
    let admin = insert_account(&pool, "a@example.com", Role::Admin, "a long password").await;
    let operator = insert_account(&pool, "o@example.com", Role::Operator, "a long password").await;
    let api = Api::new(state(pool.clone()));
    assert_eq!(
        disable(&api, admin, operator).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(active_admins(&pool).await, 1);
}

/// Two administrators disable each other at the same time, many times over: one request
/// must lose every time, so exactly one administrator stays active.
#[sqlx::test]
async fn two_concurrent_disables_of_each_other_leave_exactly_one_active_admin(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    for round in 0..15 {
        let a = insert_account(
            &pool,
            &format!("a{round}@example.com"),
            Role::Admin,
            "a long password",
        )
        .await;
        let b = insert_account(
            &pool,
            &format!("b{round}@example.com"),
            Role::Admin,
            "a long password",
        )
        .await;
        // Other rounds' admins must not count as "another admin": keep exactly two active.
        sqlx::query(
            "UPDATE accounts SET disabled_at = now() WHERE role = 'admin' AND id NOT IN ($1, $2)",
        )
        .bind(a)
        .bind(b)
        .execute(&pool)
        .await
        .unwrap();

        let (first, second) = tokio::join!(
            tokio::spawn({
                let api = api.clone();
                async move { disable(&api, a, b).await.status }
            }),
            tokio::spawn({
                let api = api.clone();
                async move { disable(&api, b, a).await.status }
            }),
        );
        let results = [first.unwrap(), second.unwrap()];
        let succeeded = results
            .iter()
            .filter(|s| **s == StatusCode::NO_CONTENT)
            .count();
        assert_eq!(succeeded, 1, "round {round}: {results:?}");
        // The loser is refused as the last admin, or as unauthenticated when the winner had
        // already committed before the loser's own account was read.
        assert!(
            results
                .iter()
                .any(|s| *s == StatusCode::CONFLICT || *s == StatusCode::UNAUTHORIZED),
            "round {round}: {results:?}"
        );
        let remaining: i64 = count(
            &pool,
            &format!(
                "SELECT count(*) FROM accounts WHERE role = 'admin' AND disabled_at IS NULL AND id IN ('{a}', '{b}')"
            ),
        )
        .await;
        assert_eq!(
            remaining, 1,
            "round {round}: at least one admin must remain"
        );
    }
}

#[sqlx::test]
async fn many_admins_disabling_each_other_never_empties_the_set(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    let mut ids = Vec::new();
    for n in 0..6 {
        ids.push(
            insert_account(
                &pool,
                &format!("admin{n}@example.com"),
                Role::Admin,
                "a long password",
            )
            .await,
        );
    }
    let mut tasks = Vec::new();
    for (i, actor) in ids.iter().enumerate() {
        for (j, target) in ids.iter().enumerate() {
            if i != j {
                let (api, actor, target) = (api.clone(), *actor, *target);
                tasks.push(tokio::spawn(async move {
                    disable(&api, actor, target).await.status
                }));
            }
        }
    }
    for task in tasks {
        let status = task.await.unwrap();
        assert!(
            [
                StatusCode::NO_CONTENT,
                StatusCode::CONFLICT,
                StatusCode::UNAUTHORIZED
            ]
            .contains(&status),
            "{status}"
        );
    }
    assert!(active_admins(&pool).await >= 1);
}
