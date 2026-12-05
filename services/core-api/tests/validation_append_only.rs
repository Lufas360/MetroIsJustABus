//! US4 (QRV-005): nothing the application can send changes or removes a validation.
//!
//! Honest limit (plan, Complexity Tracking): the guard is a pair of triggers. `core-api` connects
//! as the table owner, and an owner can drop a trigger or the table. These tests prove the guard
//! stops every statement the application can send; they do not prove tamper-proofing.

mod common;

use common::{
    Api, count, insert_account, insert_ticket, linked_validator, passenger, state, token_for,
    validate,
};
use contracts::auth::Role;
use sqlx::PgPool;
use uuid::Uuid;

async fn dump(pool: &PgPool) -> String {
    sqlx::query_scalar::<_, String>(
        "SELECT coalesce(string_agg(v::text, E'\\n' ORDER BY id), '') FROM validations v",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn some_validations(pool: &PgPool) {
    let api = Api::new(state(pool.clone()));
    let (account, _) = passenger(pool, "owner@example.com").await;
    linked_validator(pool, "validator-01", "bus-01", "validator-key-1").await;
    for _ in 0..3 {
        let ticket = insert_ticket(pool, account).await;
        validate(&api, "validator-key-1", Uuid::new_v4(), &token_for(&ticket)).await;
    }
    validate(&api, "validator-key-1", Uuid::new_v4(), "not-a-token").await;
    assert_eq!(count(pool, "SELECT count(*) FROM validations").await, 4);
}

#[sqlx::test]
async fn updates_deletes_and_truncate_fail_and_leave_every_row_unchanged(pool: PgPool) {
    some_validations(&pool).await;
    let before = dump(&pool).await;
    let first: i64 = sqlx::query_scalar("SELECT min(id) FROM validations")
        .fetch_one(&pool)
        .await
        .unwrap();

    let statements = [
        "UPDATE validations SET kind = 'transfer'".to_owned(),
        format!("UPDATE validations SET bus_id = 'bus-99' WHERE id = {first}"),
        "UPDATE validations SET reason = NULL".to_owned(),
        "UPDATE validations SET occurred_at = now()".to_owned(),
        "DELETE FROM validations".to_owned(),
        format!("DELETE FROM validations WHERE id = {first}"),
        "TRUNCATE validations".to_owned(),
        "TRUNCATE validations RESTART IDENTITY".to_owned(),
    ];
    for statement in &statements {
        let refused = sqlx::query(statement).execute(&pool).await;
        let error = refused.expect_err(&format!("must be refused: {statement}"));
        assert!(
            error.to_string().contains("QRV-005"),
            "{statement}: the message must name QRV-005, got {error}"
        );
        assert_eq!(dump(&pool).await, before, "after: {statement}");
    }
}

#[sqlx::test]
async fn a_refused_change_inside_a_transaction_does_not_poison_later_validations(pool: PgPool) {
    some_validations(&pool).await;
    let mut tx = pool.begin().await.unwrap();
    assert!(
        sqlx::query("DELETE FROM validations")
            .execute(&mut *tx)
            .await
            .is_err()
    );
    tx.rollback().await.unwrap();

    let api = Api::new(state(pool.clone()));
    let account = insert_account(
        &pool,
        "later@example.com",
        Role::Passenger,
        "a long password",
    )
    .await;
    let ticket = insert_ticket(&pool, account).await;
    let reply = validate(&api, "validator-key-1", Uuid::new_v4(), &token_for(&ticket)).await;
    assert_eq!(reply.json["result"], "accepted");
    assert_eq!(count(&pool, "SELECT count(*) FROM validations").await, 5);
}
