//! US1 (FR-18; PAS-001): the public ticket-type listing shows the single ride and the two
//! passes with their prices in cents and their kind, and a purchase takes its price from the
//! system, never from the request.

mod common;

use axum::http::StatusCode;
use common::{Api, buy, count, fake_payment::FakePayment, passenger, purchase_state};
use contracts::payment::CARD_APPROVED;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

async fn setup(pool: &PgPool) -> (Api, FakePayment) {
    let fake = FakePayment::start().await;
    let api = Api::new(purchase_state(pool.clone(), &fake, |_| {}));
    (api, fake)
}

#[sqlx::test]
async fn the_public_listing_has_the_single_ride_and_both_passes(pool: PgPool) {
    let (api, _) = setup(&pool).await;

    let reply = api.get("/api/v1/ticket-types", &[]).await;

    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(
        reply.json,
        json!([
            { "id": "3-day-pass", "name": "3-day pass", "price_cents": 600, "currency": "EUR", "kind": "pass_days" },
            { "id": "monthly-pass", "name": "Monthly pass", "price_cents": 3000, "currency": "EUR", "kind": "pass_monthly" },
            { "id": "single-ride", "name": "Single ride", "price_cents": 150, "currency": "EUR", "kind": "single_ride" }
        ])
    );
}

#[sqlx::test]
async fn the_charged_amount_is_the_types_price_whatever_the_request_says(pool: PgPool) {
    let (api, fake) = setup(&pool).await;
    let (_, token) = passenger(&pool, "a@example.com").await;

    // A client-supplied price is refused outright (006 TP-002).
    let with_price = api
        .post(
            "/api/v1/orders",
            &[
                ("authorization", &token),
                ("idempotency-key", &Uuid::new_v4().to_string()),
            ],
            json!({ "ticket_type_id": "monthly-pass", "card_number": CARD_APPROVED, "price_cents": 1 }),
        )
        .await;
    assert_eq!(with_price.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(count(&pool, "SELECT count(*) FROM orders").await, 0);
    assert_eq!(fake.posts(), 0);

    for (type_id, cents) in [("3-day-pass", 600), ("monthly-pass", 3000)] {
        let reply = buy(&api, &token, Uuid::new_v4(), type_id, CARD_APPROVED).await;
        assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.json);
        assert_eq!(reply.json["amount_cents"], cents, "{type_id}");
        assert_eq!(reply.json["currency"], "EUR");
    }
}

#[sqlx::test]
async fn an_unknown_pass_type_is_refused_before_any_order_exists(pool: PgPool) {
    let (api, fake) = setup(&pool).await;
    let (_, token) = passenger(&pool, "a@example.com").await;

    let reply = buy(&api, &token, Uuid::new_v4(), "weekly-pass", CARD_APPROVED).await;

    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reply.json["error"], "invalid_request");
    assert_eq!(count(&pool, "SELECT count(*) FROM orders").await, 0);
    assert_eq!(fake.posts(), 0);
}
