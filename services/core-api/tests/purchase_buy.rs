//! US1 (FR-03, FR-18, FR-19; TP-001, 002, 004, 011, 012, 015, 016): a passenger buys a
//! single ride, lists their tickets and reads the ticket types. The payment provider is
//! the fake from `common::fake_payment`, reached through the real HTTP client.

mod common;

use axum::http::StatusCode;
use common::{Api, buy, count, fake_payment::FakePayment, passenger, purchase_state};
use contracts::payment::{CARD_APPROVED, CARD_DECLINED};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

/// A named request: headers and a JSON body.
type Case<'a> = (&'a str, Vec<(&'a str, &'a str)>, serde_json::Value);

async fn setup(pool: &PgPool) -> (Api, FakePayment) {
    let fake = FakePayment::start().await;
    let api = Api::new(purchase_state(pool.clone(), &fake, |_| {}));
    (api, fake)
}

#[sqlx::test]
async fn an_approved_card_issues_exactly_one_ticket_for_150_cents_eur(pool: PgPool) {
    let (api, fake) = setup(&pool).await;
    let (account, token) = passenger(&pool, "a@example.com").await;
    let key = Uuid::new_v4();

    let reply = buy(&api, &token, key, "single-ride", CARD_APPROVED).await;

    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.json);
    assert_eq!(reply.json["order_id"], json!(key));
    assert_eq!(reply.json["state"], "issued");
    assert_eq!(reply.json["amount_cents"], 150);
    assert_eq!(reply.json["currency"], "EUR");
    assert_eq!(reply.json["failure_reason"], json!(null));
    assert!(reply.json["ticket_id"].is_string());
    assert_eq!(fake.approved_charges(), 1);
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 1);
    let owner: Uuid = sqlx::query_scalar("SELECT account_id FROM tickets")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(owner, account);

    let tickets = api
        .get("/api/v1/tickets", &[("authorization", &token)])
        .await;
    assert_eq!(tickets.status, StatusCode::OK);
    assert_eq!(tickets.json.as_array().unwrap().len(), 1);
    assert_eq!(tickets.json[0]["ticket_id"], reply.json["ticket_id"]);
    assert_eq!(tickets.json[0]["order_id"], json!(key));
    assert_eq!(tickets.json[0]["ticket_type_id"], "single-ride");
}

#[sqlx::test]
async fn a_declined_card_fails_the_order_and_issues_nothing(pool: PgPool) {
    let (api, fake) = setup(&pool).await;
    let (_, token) = passenger(&pool, "a@example.com").await;
    let key = Uuid::new_v4();

    let reply = buy(&api, &token, key, "single-ride", CARD_DECLINED).await;

    assert_eq!(reply.status, StatusCode::PAYMENT_REQUIRED, "{}", reply.json);
    assert_eq!(reply.json["state"], "failed");
    assert_eq!(reply.json["failure_reason"], "card_declined");
    assert_eq!(reply.json["ticket_id"], json!(null));
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 0);
    assert_eq!(fake.approved_charges(), 0);
    assert_eq!(fake.declined_charges(), 1);
}

#[sqlx::test]
async fn ticket_types_are_public_and_list_the_single_ride(pool: PgPool) {
    let (api, _) = setup(&pool).await;

    let reply = api.get("/api/v1/ticket-types", &[]).await;

    assert_eq!(reply.status, StatusCode::OK);
    // Feature 011 added the two passes; the single ride is still listed unchanged.
    let single = reply
        .json
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == "single-ride")
        .expect("the single ride is listed");
    assert_eq!(
        *single,
        json!({ "id": "single-ride", "name": "Single ride", "price_cents": 150, "currency": "EUR", "kind": "single_ride" })
    );
}

#[sqlx::test]
async fn an_inactive_ticket_type_is_not_listed_and_cannot_be_bought(pool: PgPool) {
    let (api, fake) = setup(&pool).await;
    let (_, token) = passenger(&pool, "a@example.com").await;
    sqlx::query("INSERT INTO ticket_types (id, name, price_cents, currency, active) VALUES ('old', 'Old', 100, 'EUR', false)")
        .execute(&pool)
        .await
        .unwrap();

    let listed = api.get("/api/v1/ticket-types", &[]).await;
    assert_eq!(
        listed.json.as_array().unwrap().len(),
        3,
        "the single ride and the two passes, not the inactive type"
    );
    assert!(
        listed
            .json
            .as_array()
            .unwrap()
            .iter()
            .all(|t| t["id"] != "old")
    );

    let reply = buy(&api, &token, Uuid::new_v4(), "old", CARD_APPROVED).await;
    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reply.json["error"], "invalid_request");
    assert_eq!(count(&pool, "SELECT count(*) FROM orders").await, 0);
    assert_eq!(fake.posts(), 0);
}

#[sqlx::test]
async fn tickets_are_the_callers_own_newest_first_and_limited(pool: PgPool) {
    let (api, _) = setup(&pool).await;
    let (_, token_a) = passenger(&pool, "a@example.com").await;
    let (_, token_b) = passenger(&pool, "b@example.com").await;
    let mut a_orders = Vec::new();
    for _ in 0..3 {
        let key = Uuid::new_v4();
        let reply = buy(&api, &token_a, key, "single-ride", CARD_APPROVED).await;
        assert_eq!(reply.status, StatusCode::CREATED);
        a_orders.push(key);
    }
    let reply_b = buy(&api, &token_b, Uuid::new_v4(), "single-ride", CARD_APPROVED).await;
    assert_eq!(reply_b.status, StatusCode::CREATED);

    let all = api
        .get("/api/v1/tickets", &[("authorization", &token_a)])
        .await;
    let listed: Vec<String> = all
        .json
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["order_id"].as_str().unwrap().to_owned())
        .collect();
    let expected: Vec<String> = a_orders.iter().rev().map(Uuid::to_string).collect();
    assert_eq!(listed, expected, "own tickets only, newest first");

    let limited = api
        .get("/api/v1/tickets?limit=2", &[("authorization", &token_a)])
        .await;
    assert_eq!(limited.json.as_array().unwrap().len(), 2);

    for bad in ["limit=0", "limit=101", "limit=abc"] {
        let reply = api
            .get(
                &format!("/api/v1/tickets?{bad}"),
                &[("authorization", &token_a)],
            )
            .await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
        assert_eq!(reply.json["error"], "invalid_request");
    }
}

#[sqlx::test]
async fn another_passenger_cannot_read_an_order_or_see_its_ticket(pool: PgPool) {
    let (api, _) = setup(&pool).await;
    let (_, token_a) = passenger(&pool, "a@example.com").await;
    let (_, token_b) = passenger(&pool, "b@example.com").await;
    let key = Uuid::new_v4();
    buy(&api, &token_a, key, "single-ride", CARD_APPROVED).await;

    let own = api
        .get(
            &format!("/api/v1/orders/{key}"),
            &[("authorization", &token_a)],
        )
        .await;
    assert_eq!(own.status, StatusCode::OK);
    assert_eq!(own.json["state"], "issued");

    let other = api
        .get(
            &format!("/api/v1/orders/{key}"),
            &[("authorization", &token_b)],
        )
        .await;
    assert_eq!(other.status, StatusCode::NOT_FOUND);
    assert_eq!(other.json["error"], "not_found");

    let missing = api
        .get(
            &format!("/api/v1/orders/{}", Uuid::new_v4()),
            &[("authorization", &token_b)],
        )
        .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(
        missing.json, other.json,
        "another's order looks like a missing one"
    );

    let malformed = api
        .get("/api/v1/orders/not-a-uuid", &[("authorization", &token_a)])
        .await;
    assert_eq!(malformed.status, StatusCode::NOT_FOUND);
    assert_eq!(malformed.json["error"], "not_found");

    let tickets_b = api
        .get("/api/v1/tickets", &[("authorization", &token_b)])
        .await;
    assert_eq!(tickets_b.json, json!([]));
}

#[sqlx::test]
async fn the_price_comes_from_the_system_and_a_client_price_is_refused(pool: PgPool) {
    let (api, fake) = setup(&pool).await;
    let (_, token) = passenger(&pool, "a@example.com").await;

    let reply = api
        .post(
            "/api/v1/orders",
            &[
                ("authorization", &token),
                ("idempotency-key", &Uuid::new_v4().to_string()),
            ],
            json!({ "ticket_type_id": "single-ride", "card_number": CARD_APPROVED, "amount_cents": 1 }),
        )
        .await;

    assert_eq!(
        reply.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        reply.json
    );
    assert_eq!(reply.json["error"], "invalid_request");
    assert_eq!(count(&pool, "SELECT count(*) FROM orders").await, 0);
    assert_eq!(fake.posts(), 0);
}

#[sqlx::test]
async fn invalid_requests_create_no_order_and_never_reach_the_provider(pool: PgPool) {
    let (api, fake) = setup(&pool).await;
    let (_, token) = passenger(&pool, "a@example.com").await;
    let key = Uuid::new_v4().to_string();
    let good = json!({ "ticket_type_id": "single-ride", "card_number": CARD_APPROVED });

    let cases: Vec<Case> = vec![
        ("missing key", vec![("authorization", &token)], good.clone()),
        (
            "malformed key",
            vec![("authorization", &token), ("idempotency-key", "nope")],
            good.clone(),
        ),
        (
            "unknown ticket type",
            vec![("authorization", &token), ("idempotency-key", &key)],
            json!({ "ticket_type_id": "weekly", "card_number": CARD_APPROVED }),
        ),
        (
            "missing card",
            vec![("authorization", &token), ("idempotency-key", &key)],
            json!({ "ticket_type_id": "single-ride" }),
        ),
        (
            "short card",
            vec![("authorization", &token), ("idempotency-key", &key)],
            json!({ "ticket_type_id": "single-ride", "card_number": "4242" }),
        ),
    ];
    for (name, headers, body) in cases {
        let reply = api.post("/api/v1/orders", &headers, body).await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{name}");
        assert_eq!(reply.json["error"], "invalid_request", "{name}");
    }
    assert_eq!(count(&pool, "SELECT count(*) FROM orders").await, 0);
    assert_eq!(fake.posts(), 0);
}
