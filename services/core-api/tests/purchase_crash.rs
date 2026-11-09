//! US3 (FR-21, NFR-03; SC-004): the crash windows between the steps of a purchase each end
//! with at most one charge and one ticket, and never a ticket for an unconfirmed payment.
//! A crash is simulated by the rows it would leave behind, and the failure inside the issue
//! transaction by a database trigger that refuses the outbox insert.

mod common;

use axum::http::StatusCode;
use common::{Api, bearer, buy, count, fake_payment::FakePayment, insert_account, purchase_state};
use contracts::{auth::Role, payment::CARD_APPROVED};
use core_api::purchase::{reconcile::reconcile_once, saga};
use sqlx::PgPool;
use uuid::Uuid;

async fn insert_order(
    pool: &PgPool,
    owner: Uuid,
    state: &str,
    charge: Option<Uuid>,
    age_secs: i64,
) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO orders (id, account_id, ticket_type_id, amount_cents, currency,
                             request_fingerprint, state, charge_id, created_at)
         VALUES ($1, $2, 'single-ride', 150, 'EUR', $3, $4, $5, now() - $6::bigint * interval '1 second')",
    )
    .bind(id)
    .bind(owner)
    .bind(saga::fingerprint(owner, "single-ride", CARD_APPROVED))
    .bind(state)
    .bind(charge)
    .bind(age_secs)
    .execute(pool)
    .await
    .unwrap();
    id
}

async fn state_of(pool: &PgPool, id: Uuid) -> String {
    sqlx::query_scalar("SELECT state FROM orders WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn crash_after_the_order_and_before_the_charge(pool: PgPool) {
    let fake = FakePayment::start().await;
    let state = purchase_state(pool.clone(), &fake, |_| {});
    let api = Api::new(state.clone());
    let owner = insert_account(&pool, "a@example.com", Role::Passenger, "a long password").await;
    let token = bearer(owner, Role::Passenger);

    // The client retries and re-sends the card: the purchase completes with one charge.
    let retried = insert_order(&pool, owner, "pending", None, 5).await;
    let reply = buy(&api, &token, retried, "single-ride", CARD_APPROVED).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
    assert_eq!(state_of(&pool, retried).await, "issued");
    assert_eq!(fake.approved_charges(), 1);

    // The client never comes back: reconciliation finds no charge and fails it only once it
    // is old enough, without ever charging.
    let abandoned_young = insert_order(&pool, owner, "pending", None, 5).await;
    let abandoned_old = insert_order(&pool, owner, "pending", None, 300).await;
    reconcile_once(&state).await.unwrap();
    assert_eq!(state_of(&pool, abandoned_young).await, "pending");
    assert_eq!(state_of(&pool, abandoned_old).await, "failed");
    assert_eq!(
        fake.approved_charges(),
        1,
        "reconciliation created no charge"
    );
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 1);
}

#[sqlx::test]
async fn crash_after_the_charge_and_before_paid_is_saved(pool: PgPool) {
    let fake = FakePayment::start().await;
    let state = purchase_state(pool.clone(), &fake, |_| {});
    let owner = insert_account(&pool, "a@example.com", Role::Passenger, "a long password").await;
    let id = insert_order(&pool, owner, "pending", None, 5).await;
    fake.record_approved(id);

    reconcile_once(&state).await.unwrap();
    reconcile_once(&state).await.unwrap();

    assert_eq!(state_of(&pool, id).await, "issued");
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 1);
    assert_eq!(fake.approved_charges(), 1);
    assert_eq!(fake.posts(), 0);
}

#[sqlx::test]
async fn crash_after_paid_and_before_the_ticket(pool: PgPool) {
    let fake = FakePayment::start().await;
    let state = purchase_state(pool.clone(), &fake, |_| {});
    let owner = insert_account(&pool, "a@example.com", Role::Passenger, "a long password").await;
    let id = insert_order(&pool, owner, "paid", Some(Uuid::new_v4()), 5).await;

    reconcile_once(&state).await.unwrap();
    reconcile_once(&state).await.unwrap();

    assert_eq!(state_of(&pool, id).await, "issued");
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 1);
    assert_eq!(fake.posts(), 0);
}

#[sqlx::test]
async fn a_failure_inside_the_issue_transaction_leaves_no_ticket_and_no_event(pool: PgPool) {
    let fake = FakePayment::start().await;
    let state = purchase_state(pool.clone(), &fake, |_| {});
    let owner = insert_account(&pool, "a@example.com", Role::Passenger, "a long password").await;
    let id = insert_order(&pool, owner, "paid", Some(Uuid::new_v4()), 5).await;
    // The ticket and the order update succeed; the outbox insert, last in the transaction,
    // is refused. Everything must roll back together.
    sqlx::query(
        "CREATE FUNCTION refuse_outbox() RETURNS trigger LANGUAGE plpgsql AS
         $$ BEGIN RAISE EXCEPTION 'outbox refused'; END $$",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("CREATE TRIGGER refuse_outbox BEFORE INSERT ON outbox FOR EACH ROW EXECUTE FUNCTION refuse_outbox()")
        .execute(&pool)
        .await
        .unwrap();

    let report = reconcile_once(&state).await.unwrap();

    assert_eq!(report.issued, 0);
    assert_eq!(report.left, 1);
    assert_eq!(
        state_of(&pool, id).await,
        "paid",
        "the order update rolled back too"
    );
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 0);
    assert_eq!(count(&pool, "SELECT count(*) FROM outbox").await, 0);

    sqlx::query("DROP TRIGGER refuse_outbox ON outbox")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(reconcile_once(&state).await.unwrap().issued, 1);
    assert_eq!(state_of(&pool, id).await, "issued");
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 1);
    assert_eq!(count(&pool, "SELECT count(*) FROM outbox").await, 1);
}
