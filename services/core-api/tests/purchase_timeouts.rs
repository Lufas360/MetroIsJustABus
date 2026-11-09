//! US2 (FR-19, NFR-03; TP-008): the provider's timeout, lost-response, slow and outage cases
//! never produce a second charge or ticket, and the order stays open instead of failing.
//! The test client waits 400 ms for the provider; the fake's slow card answers after 1.5 s.

mod common;

use std::time::{Duration, Instant};

use axum::http::StatusCode;
use common::{Api, buy, count, fake_payment::FakePayment, passenger, purchase_state};
use contracts::payment::{
    CARD_APPROVED, CARD_DECLINED, CARD_RESPONSE_LOST, CARD_SLOW, CARD_TIMEOUT,
};
use core_api::purchase::saga;
use sqlx::PgPool;
use uuid::Uuid;

async fn setup(pool: &PgPool) -> (Api, FakePayment) {
    let fake = FakePayment::start().await;
    let api = Api::new(purchase_state(pool.clone(), &fake, |_| {}));
    (api, fake)
}

#[sqlx::test]
async fn the_timeout_card_leaves_the_order_pending_and_charges_nothing(pool: PgPool) {
    let (api, fake) = setup(&pool).await;
    let (_, token) = passenger(&pool, "a@example.com").await;
    let key = Uuid::new_v4();

    let started = Instant::now();
    let first = buy(&api, &token, key, "single-ride", CARD_TIMEOUT).await;

    assert!(
        started.elapsed() < Duration::from_secs(3),
        "bounded by the client timeout"
    );
    assert_eq!(first.status, StatusCode::ACCEPTED, "{}", first.json);
    assert_eq!(first.json["state"], "pending");
    assert_eq!(first.json["ticket_id"], serde_json::json!(null));

    let again = buy(&api, &token, key, "single-ride", CARD_TIMEOUT).await;
    assert_eq!(again.status, StatusCode::ACCEPTED);
    assert_eq!(count(&pool, "SELECT count(*) FROM orders").await, 1);
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 0);
    assert_eq!(fake.approved_charges(), 0);

    // The passenger can look the order up, and it is still pending (200: a lookup).
    let lookup = api
        .get(
            &format!("/api/v1/orders/{key}"),
            &[("authorization", &token)],
        )
        .await;
    assert_eq!(lookup.status, StatusCode::OK);
    assert_eq!(lookup.json["state"], "pending");
}

#[sqlx::test]
async fn a_lost_response_is_recovered_by_a_same_key_retry_with_one_ticket(pool: PgPool) {
    let (api, fake) = setup(&pool).await;
    let (_, token) = passenger(&pool, "a@example.com").await;
    let key = Uuid::new_v4();

    let first = buy(&api, &token, key, "single-ride", CARD_RESPONSE_LOST).await;
    assert_eq!(first.status, StatusCode::ACCEPTED, "{}", first.json);
    assert_eq!(
        fake.approved_charges(),
        1,
        "the provider recorded the approval"
    );
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 0);

    let retry = buy(&api, &token, key, "single-ride", CARD_RESPONSE_LOST).await;

    assert_eq!(retry.status, StatusCode::OK, "{}", retry.json);
    assert_eq!(retry.json["state"], "issued");
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 1);
    assert_eq!(fake.approved_charges(), 1, "still one charge");
}

#[sqlx::test]
async fn the_slow_card_is_unknown_first_then_issued_by_a_retry(pool: PgPool) {
    let (api, fake) = setup(&pool).await;
    let (_, token) = passenger(&pool, "a@example.com").await;
    let key = Uuid::new_v4();

    let first = buy(&api, &token, key, "single-ride", CARD_SLOW).await;
    assert_eq!(first.status, StatusCode::ACCEPTED, "{}", first.json);

    let retry = buy(&api, &token, key, "single-ride", CARD_SLOW).await;

    assert_eq!(retry.status, StatusCode::OK, "{}", retry.json);
    assert_eq!(retry.json["state"], "issued");
    assert_eq!(fake.approved_charges(), 1);
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 1);
}

#[sqlx::test]
async fn a_provider_outage_never_issues_and_a_retry_after_it_does(pool: PgPool) {
    let (api, fake) = setup(&pool).await;
    let (_, token) = passenger(&pool, "a@example.com").await;
    let key = Uuid::new_v4();
    fake.set_down(true);

    let down = buy(&api, &token, key, "single-ride", CARD_APPROVED).await;

    assert_eq!(down.status, StatusCode::ACCEPTED, "{}", down.json);
    assert_eq!(down.json["state"], "pending");
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 0);

    fake.set_down(false);
    let back = buy(&api, &token, key, "single-ride", CARD_APPROVED).await;
    assert_eq!(back.status, StatusCode::OK, "{}", back.json);
    assert_eq!(back.json["state"], "issued");
    assert_eq!(fake.approved_charges(), 1);
}

#[sqlx::test]
async fn a_provider_conflict_leaves_the_order_pending_and_is_reported(pool: PgPool) {
    let (api, fake) = setup(&pool).await;
    let (_, token) = passenger(&pool, "a@example.com").await;
    let key = Uuid::new_v4();
    // The provider already holds this key with an approved-card request.
    fake.record_approved(key);

    let reply = buy(&api, &token, key, "single-ride", CARD_DECLINED).await;

    assert_eq!(reply.status, StatusCode::CONFLICT, "{}", reply.json);
    assert_eq!(reply.json["error"], "idempotency_conflict");
    let state: String = sqlx::query_scalar("SELECT state FROM orders WHERE id = $1")
        .bind(key)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(state, "pending");
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 0);
}

#[sqlx::test]
async fn a_lease_left_by_a_dead_holder_expires_and_another_request_proceeds(pool: PgPool) {
    let (api, fake) = setup(&pool).await;
    let (account, token) = passenger(&pool, "a@example.com").await;
    let key = Uuid::new_v4();
    // A holder that crashed: pending, lease about to expire.
    sqlx::query(
        "INSERT INTO orders (id, account_id, ticket_type_id, amount_cents, currency,
                             request_fingerprint, state, lease_until)
         VALUES ($1, $2, 'single-ride', 150, 'EUR', $3, 'pending', now() + interval '600 milliseconds')",
    )
    .bind(key)
    .bind(account)
    .bind(saga::fingerprint(account, "single-ride", CARD_APPROVED))
    .execute(&pool)
    .await
    .unwrap();

    let blocked = buy(&api, &token, key, "single-ride", CARD_APPROVED).await;
    assert_eq!(blocked.status, StatusCode::ACCEPTED);
    assert_eq!(fake.posts(), 0);

    tokio::time::sleep(Duration::from_millis(800)).await;
    let proceeds = buy(&api, &token, key, "single-ride", CARD_APPROVED).await;

    assert_eq!(proceeds.status, StatusCode::OK, "{}", proceeds.json);
    assert_eq!(proceeds.json["state"], "issued");
    assert_eq!(fake.approved_charges(), 1);
}
