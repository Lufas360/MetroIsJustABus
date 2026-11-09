//! The order primitives of `purchase::saga` (TP-003, 004, 006, 007, 011): fingerprint,
//! create-or-load, the lease, guarded transitions and the table constraints.

mod common;

use std::time::Duration;

use common::{count, insert_account};
use contracts::{
    api::{FailureReason, OrderState},
    auth::Role,
};
use core_api::purchase::saga::{self, Created};
use sqlx::PgPool;
use uuid::Uuid;

const CARD: &str = "4242424242424242";

async fn account(pool: &PgPool, email: &str) -> Uuid {
    insert_account(pool, email, Role::Passenger, "a long password").await
}

#[test]
fn the_fingerprint_uses_the_last_four_digits_not_the_whole_card() {
    let account = Uuid::new_v4();
    let base = saga::fingerprint(account, "single-ride", CARD);
    assert_eq!(base.len(), 32);
    // Different leading digits, same last four: the same fingerprint (research R2).
    assert_eq!(
        saga::fingerprint(account, "single-ride", "5111111111112242"),
        saga::fingerprint(account, "single-ride", "4000000000002242")
    );
    // Type, account and the last four all matter.
    assert_ne!(base, saga::fingerprint(account, "day", CARD));
    assert_ne!(base, saga::fingerprint(Uuid::new_v4(), "single-ride", CARD));
    assert_ne!(
        base,
        saga::fingerprint(account, "single-ride", "4242424242420000")
    );
}

#[sqlx::test]
async fn a_second_create_with_the_same_key_loads_the_first(pool: PgPool) {
    let owner = account(&pool, "a@example.com").await;
    let key = Uuid::new_v4();
    let print = saga::fingerprint(owner, "single-ride", CARD);

    let first = saga::create_or_load(&pool, owner, key, "single-ride", &print)
        .await
        .unwrap();
    let again = saga::create_or_load(&pool, owner, key, "single-ride", &print)
        .await
        .unwrap();

    let Created::New(order) = first else {
        panic!("expected New, got {first:?}")
    };
    assert_eq!(order.state, "pending");
    assert_eq!(order.amount_cents, 150);
    assert_eq!(order.currency, "EUR");
    assert_eq!(order.id, key);
    assert!(matches!(again, Created::Existing(existing) if existing.id == key));
    assert_eq!(count(&pool, "SELECT count(*) FROM orders").await, 1);
}

#[sqlx::test]
async fn another_account_or_other_content_is_a_conflict_and_a_bad_type_is_unknown(pool: PgPool) {
    let a = account(&pool, "a@example.com").await;
    let b = account(&pool, "b@example.com").await;
    let key = Uuid::new_v4();
    let print = saga::fingerprint(a, "single-ride", CARD);
    saga::create_or_load(&pool, a, key, "single-ride", &print)
        .await
        .unwrap();

    let other_owner = saga::create_or_load(
        &pool,
        b,
        key,
        "single-ride",
        &saga::fingerprint(b, "single-ride", CARD),
    )
    .await
    .unwrap();
    let other_content = saga::create_or_load(
        &pool,
        a,
        key,
        "single-ride",
        &saga::fingerprint(a, "single-ride", "4242424242420000"),
    )
    .await
    .unwrap();
    let unknown = saga::create_or_load(&pool, a, Uuid::new_v4(), "weekly", &print)
        .await
        .unwrap();

    assert!(matches!(other_owner, Created::Conflict));
    assert!(matches!(other_content, Created::Conflict));
    assert!(matches!(unknown, Created::UnknownType));
    assert_eq!(count(&pool, "SELECT count(*) FROM orders").await, 1);
}

#[sqlx::test]
async fn two_parallel_claims_have_exactly_one_winner_and_the_lease_expires(pool: PgPool) {
    let owner = account(&pool, "a@example.com").await;
    let key = Uuid::new_v4();
    saga::create_or_load(
        &pool,
        owner,
        key,
        "single-ride",
        &saga::fingerprint(owner, "single-ride", CARD),
    )
    .await
    .unwrap();

    let (one, two) = tokio::join!(
        saga::claim(&pool, key, Duration::from_millis(500)),
        saga::claim(&pool, key, Duration::from_millis(500)),
    );
    let winners = [one.unwrap(), two.unwrap()]
        .iter()
        .filter(|c| c.is_some())
        .count();
    assert_eq!(winners, 1);

    assert!(
        saga::claim(&pool, key, Duration::from_millis(500))
            .await
            .unwrap()
            .is_none()
    );
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert!(
        saga::claim(&pool, key, Duration::from_millis(500))
            .await
            .unwrap()
            .is_some()
    );
    saga::release(&pool, key).await.unwrap();
    assert!(
        saga::claim(&pool, key, Duration::from_millis(500))
            .await
            .unwrap()
            .is_some()
    );
}

#[sqlx::test]
async fn a_final_order_cannot_be_claimed(pool: PgPool) {
    let owner = account(&pool, "a@example.com").await;
    let key = Uuid::new_v4();
    saga::create_or_load(
        &pool,
        owner,
        key,
        "single-ride",
        &saga::fingerprint(owner, "single-ride", CARD),
    )
    .await
    .unwrap();
    saga::transition(
        &pool,
        key,
        OrderState::Pending,
        OrderState::Failed,
        None,
        Some(FailureReason::CardDeclined),
    )
    .await
    .unwrap();

    assert!(
        saga::claim(&pool, key, Duration::from_secs(1))
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test]
async fn a_lost_guarded_transition_changes_zero_rows(pool: PgPool) {
    let owner = account(&pool, "a@example.com").await;
    let key = Uuid::new_v4();
    saga::create_or_load(
        &pool,
        owner,
        key,
        "single-ride",
        &saga::fingerprint(owner, "single-ride", CARD),
    )
    .await
    .unwrap();
    let charge = Uuid::new_v4();

    let first = saga::transition(
        &pool,
        key,
        OrderState::Pending,
        OrderState::Paid,
        Some(charge),
        None,
    )
    .await
    .unwrap();
    // The same step again, and a step from a state the order is no longer in.
    let repeat = saga::transition(
        &pool,
        key,
        OrderState::Pending,
        OrderState::Paid,
        Some(charge),
        None,
    )
    .await
    .unwrap();
    let stale = saga::transition(
        &pool,
        key,
        OrderState::Pending,
        OrderState::Failed,
        None,
        Some(FailureReason::CardDeclined),
    )
    .await
    .unwrap();

    assert!(first);
    assert!(!repeat);
    assert!(!stale);
    let order = saga::load(&pool, key).await.unwrap().unwrap();
    assert_eq!(order.state, "paid");
    assert_eq!(order.charge_id, Some(charge));
    assert_eq!(order.failure_reason, None);
}

#[sqlx::test]
async fn the_table_refuses_paid_without_a_charge_and_failed_without_a_reason(pool: PgPool) {
    let owner = account(&pool, "a@example.com").await;
    let insert = |state: &'static str, reason: Option<&'static str>, charge: Option<Uuid>| {
        let pool = pool.clone();
        async move {
            sqlx::query(
                "INSERT INTO orders (id, account_id, ticket_type_id, amount_cents, currency,
                                     request_fingerprint, state, failure_reason, charge_id)
                 VALUES ($1, $2, 'single-ride', 150, 'EUR', '\\x00', $3, $4, $5)",
            )
            .bind(Uuid::new_v4())
            .bind(owner)
            .bind(state)
            .bind(reason)
            .bind(charge)
            .execute(&pool)
            .await
        }
    };

    assert!(
        insert("paid", None, None).await.is_err(),
        "paid needs a charge id"
    );
    assert!(
        insert("issued", None, None).await.is_err(),
        "issued needs a charge id"
    );
    assert!(
        insert("failed", None, None).await.is_err(),
        "failed needs a reason"
    );
    assert!(
        insert("pending", Some("card_declined"), None)
            .await
            .is_err(),
        "a reason only when failed"
    );
    assert!(
        insert("failed", Some("other"), None).await.is_err(),
        "reason values are fixed"
    );
    assert!(
        insert("done", None, None).await.is_err(),
        "state values are fixed"
    );
    assert!(insert("paid", None, Some(Uuid::new_v4())).await.is_ok());
    assert!(insert("failed", Some("card_declined"), None).await.is_ok());
}

#[sqlx::test]
async fn amount_currency_and_price_constraints_hold(pool: PgPool) {
    let owner = account(&pool, "a@example.com").await;
    let bad_order = sqlx::query(
        "INSERT INTO orders (id, account_id, ticket_type_id, amount_cents, currency, request_fingerprint, state)
         VALUES ($1, $2, 'single-ride', 0, 'EUR', '\\x00', 'pending')",
    )
    .bind(Uuid::new_v4())
    .bind(owner)
    .execute(&pool)
    .await;
    let bad_currency = sqlx::query(
        "INSERT INTO ticket_types (id, name, price_cents, currency) VALUES ('usd', 'Usd', 100, 'USD')",
    )
    .execute(&pool)
    .await;
    let bad_id = sqlx::query(
        "INSERT INTO ticket_types (id, name, price_cents, currency) VALUES ('Bad Id', 'Bad', 100, 'EUR')",
    )
    .execute(&pool)
    .await;
    let free = sqlx::query(
        "INSERT INTO ticket_types (id, name, price_cents, currency) VALUES ('free', 'Free', 0, 'EUR')",
    )
    .execute(&pool)
    .await;

    assert!(bad_order.is_err());
    assert!(bad_currency.is_err());
    assert!(bad_id.is_err());
    assert!(free.is_err());
}
