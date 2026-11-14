//! US2 (FR-19; TP-003, 005, 006, 007): any retry, duplicate or race gives the same single
//! order, charge and ticket. Counts come from the database and from the fake provider, not
//! from the responses.

mod common;

use axum::http::StatusCode;
use common::{Api, buy, count, fake_payment::FakePayment, passenger, purchase_state};
use contracts::payment::{CARD_APPROVED, CARD_DECLINED};
use futures::future::join_all;
use sqlx::PgPool;
use uuid::Uuid;

async fn setup(pool: &PgPool) -> (Api, FakePayment) {
    let fake = FakePayment::start().await;
    let api = Api::new(purchase_state(pool.clone(), &fake, |_| {}));
    (api, fake)
}

#[sqlx::test]
async fn replaying_an_issued_order_returns_the_same_order_and_charges_nothing(pool: PgPool) {
    let (api, fake) = setup(&pool).await;
    let (_, token) = passenger(&pool, "a@example.com").await;
    let key = Uuid::new_v4();
    let first = buy(&api, &token, key, "single-ride", CARD_APPROVED).await;
    assert_eq!(first.status, StatusCode::CREATED);

    let again = buy(&api, &token, key, "single-ride", CARD_APPROVED).await;

    assert_eq!(again.status, StatusCode::OK, "{}", again.json);
    assert_eq!(again.json["order_id"], first.json["order_id"]);
    assert_eq!(again.json["ticket_id"], first.json["ticket_id"]);
    assert_eq!(count(&pool, "SELECT count(*) FROM orders").await, 1);
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 1);
    assert_eq!(fake.approved_charges(), 1);
    assert_eq!(
        fake.posts(),
        1,
        "a final order is replayed without calling the provider"
    );
}

#[sqlx::test]
async fn a_declined_order_is_final_for_its_key(pool: PgPool) {
    let (api, fake) = setup(&pool).await;
    let (_, token) = passenger(&pool, "a@example.com").await;
    let key = Uuid::new_v4();
    let first = buy(&api, &token, key, "single-ride", CARD_DECLINED).await;
    assert_eq!(first.status, StatusCode::PAYMENT_REQUIRED);

    let again = buy(&api, &token, key, "single-ride", CARD_DECLINED).await;

    assert_eq!(again.status, StatusCode::PAYMENT_REQUIRED);
    assert_eq!(again.json["failure_reason"], "card_declined");
    assert_eq!(fake.posts(), 1, "no new payment attempt for the same key");

    // A new key starts a new purchase, and the approved card then succeeds.
    let fresh = buy(&api, &token, Uuid::new_v4(), "single-ride", CARD_APPROVED).await;
    assert_eq!(fresh.status, StatusCode::CREATED);
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 1);
}

#[sqlx::test]
async fn the_same_key_with_different_content_is_a_conflict_and_changes_nothing(pool: PgPool) {
    let (api, fake) = setup(&pool).await;
    let (_, token) = passenger(&pool, "a@example.com").await;
    sqlx::query("INSERT INTO ticket_types (id, name, price_cents, currency) VALUES ('day', 'Day', 200, 'EUR')")
        .execute(&pool)
        .await
        .unwrap();
    let key = Uuid::new_v4();
    let first = buy(&api, &token, key, "single-ride", CARD_APPROVED).await;
    assert_eq!(first.status, StatusCode::CREATED);
    let before: serde_json::Value = serde_json::from_str(
        &sqlx::query_scalar::<_, String>("SELECT row_to_json(o)::text FROM orders o")
            .fetch_one(&pool)
            .await
            .unwrap(),
    )
    .unwrap();

    let other_type = buy(&api, &token, key, "day", CARD_APPROVED).await;
    let other_last_four = buy(&api, &token, key, "single-ride", "4242424242420000").await;

    for reply in [other_type, other_last_four] {
        assert_eq!(reply.status, StatusCode::CONFLICT, "{}", reply.json);
        assert_eq!(reply.json["error"], "idempotency_conflict");
    }
    let after: serde_json::Value = serde_json::from_str(
        &sqlx::query_scalar::<_, String>("SELECT row_to_json(o)::text FROM orders o")
            .fetch_one(&pool)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(before, after);
    assert_eq!(fake.posts(), 1);
}

#[sqlx::test]
async fn a_different_card_with_the_same_last_four_digits_is_a_conflict_after_issue(pool: PgPool) {
    let (api, fake) = setup(&pool).await;
    let (_, token) = passenger(&pool, "a@example.com").await;
    let key = Uuid::new_v4();
    let first = buy(&api, &token, key, "single-ride", CARD_APPROVED).await;
    assert_eq!(first.status, StatusCode::CREATED);
    // CARD_APPROVED is 4242424242424242; this card shares its last four digits.
    let same_last_four = "5111111111114242";

    let replay = buy(&api, &token, key, "single-ride", same_last_four).await;

    assert_eq!(replay.status, StatusCode::CONFLICT, "{}", replay.json);
    assert_eq!(replay.json["error"], "idempotency_conflict");
    assert_eq!(count(&pool, "SELECT count(*) FROM orders").await, 1);
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 1);
    assert_eq!(fake.posts(), 1);
}

#[sqlx::test]
async fn another_passengers_key_is_a_conflict_that_reveals_and_changes_nothing(pool: PgPool) {
    let (api, fake) = setup(&pool).await;
    let (_, token_a) = passenger(&pool, "a@example.com").await;
    let (_, token_b) = passenger(&pool, "b@example.com").await;
    let key = Uuid::new_v4();
    let first = buy(&api, &token_a, key, "single-ride", CARD_APPROVED).await;
    assert_eq!(first.status, StatusCode::CREATED);

    let theirs = buy(&api, &token_b, key, "single-ride", CARD_APPROVED).await;

    assert_eq!(theirs.status, StatusCode::CONFLICT);
    assert_eq!(theirs.json["error"], "idempotency_conflict");
    assert!(
        !theirs
            .json
            .to_string()
            .contains(&first.json["ticket_id"].as_str().unwrap().to_owned()),
        "the other passenger's order must not be revealed"
    );
    assert_eq!(count(&pool, "SELECT count(*) FROM orders").await, 1);
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 1);
    assert_eq!(fake.approved_charges(), 1);
}

#[sqlx::test]
async fn twenty_parallel_identical_requests_make_one_order_one_charge_one_ticket(pool: PgPool) {
    let (api, fake) = setup(&pool).await;
    let (_, token) = passenger(&pool, "a@example.com").await;
    let key = Uuid::new_v4();

    let replies =
        join_all((0..20).map(|_| buy(&api, &token, key, "single-ride", CARD_APPROVED))).await;

    for reply in &replies {
        assert!(
            [StatusCode::CREATED, StatusCode::OK, StatusCode::ACCEPTED].contains(&reply.status),
            "{} {}",
            reply.status,
            reply.json
        );
    }
    assert_eq!(count(&pool, "SELECT count(*) FROM orders").await, 1);
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 1);
    assert_eq!(fake.approved_charges(), 1);
    let settled = api
        .get(
            &format!("/api/v1/orders/{key}"),
            &[("authorization", &token)],
        )
        .await;
    assert_eq!(settled.json["state"], "issued");
}

#[sqlx::test]
async fn different_keys_of_one_passenger_do_not_block_each_other(pool: PgPool) {
    let (api, fake) = setup(&pool).await;
    let (_, token) = passenger(&pool, "a@example.com").await;

    let replies =
        join_all((0..5).map(|_| buy(&api, &token, Uuid::new_v4(), "single-ride", CARD_APPROVED)))
            .await;

    for reply in &replies {
        assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.json);
    }
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 5);
    assert_eq!(fake.approved_charges(), 5);
}

#[sqlx::test]
async fn a_request_that_does_not_get_the_lease_reports_the_current_state(pool: PgPool) {
    let (api, fake) = setup(&pool).await;
    let (account, token) = passenger(&pool, "a@example.com").await;
    let key = Uuid::new_v4();
    // An order another actor is working on: pending, with an unexpired lease.
    sqlx::query(
        "INSERT INTO orders (id, account_id, ticket_type_id, amount_cents, currency,
                             request_fingerprint, state, lease_until)
         VALUES ($1, $2, 'single-ride', 150, 'EUR', $3, 'pending', now() + interval '60 seconds')",
    )
    .bind(key)
    .bind(account)
    .bind(common::fingerprint(account, "single-ride", CARD_APPROVED))
    .execute(&pool)
    .await
    .unwrap();

    let reply = buy(&api, &token, key, "single-ride", CARD_APPROVED).await;

    assert_eq!(reply.status, StatusCode::ACCEPTED, "{}", reply.json);
    assert_eq!(reply.json["state"], "pending");
    assert_eq!(
        fake.posts(),
        0,
        "only the lease holder may call the provider"
    );
}
