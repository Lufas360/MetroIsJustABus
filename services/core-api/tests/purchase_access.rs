//! TP-001, TP-012, FR-43: the purchase routes follow the 002 access matrix. No credential is
//! `401`; an operator, an admin and a validator device are `403`; none of them creates an
//! order. A disabled account is refused too (the 002 resolver).

mod common;

use axum::http::StatusCode;
use common::{
    Api, bearer, buy, count, fake_payment::FakePayment, insert_account, insert_device, insert_key,
    purchase_state,
};
use contracts::{
    auth::{DeviceType, Role},
    payment::CARD_APPROVED,
};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

#[sqlx::test]
async fn only_a_passenger_may_use_the_purchase_routes(pool: PgPool) {
    let fake = FakePayment::start().await;
    let api = Api::new(purchase_state(pool.clone(), &fake, |_| {}));
    let operator = insert_account(&pool, "op@example.com", Role::Operator, "a long password").await;
    let admin = insert_account(&pool, "ad@example.com", Role::Admin, "a long password").await;
    insert_device(&pool, "validator-1", DeviceType::Validator).await;
    insert_key(&pool, "validator-1", "validator-key-0001").await;
    let order = Uuid::new_v4();
    let body = json!({ "ticket_type_id": "single-ride", "card_number": CARD_APPROVED });
    let key = order.to_string();

    let routes = [
        ("POST", "/api/v1/orders".to_owned(), Some(body.clone())),
        ("GET", format!("/api/v1/orders/{order}"), None),
        ("GET", "/api/v1/tickets".to_owned(), None),
    ];
    for (method, path, body) in routes {
        let anonymous = api
            .call(method, &path, &[("idempotency-key", &key)], body.clone())
            .await;
        assert_eq!(
            anonymous.status,
            StatusCode::UNAUTHORIZED,
            "{method} {path}"
        );
        assert_eq!(anonymous.json["error"], "unauthenticated");

        let operator_token = bearer(operator, Role::Operator);
        let admin_token = bearer(admin, Role::Admin);
        for token in [operator_token, admin_token] {
            let reply = api
                .call(
                    method,
                    &path,
                    &[("authorization", &token), ("idempotency-key", &key)],
                    body.clone(),
                )
                .await;
            assert_eq!(reply.status, StatusCode::FORBIDDEN, "{method} {path}");
            assert_eq!(reply.json["error"], "forbidden");
        }
        let device = api
            .call(
                method,
                &path,
                &[
                    ("x-device-key", "validator-key-0001"),
                    ("idempotency-key", &key),
                ],
                body.clone(),
            )
            .await;
        assert_eq!(device.status, StatusCode::FORBIDDEN, "{method} {path}");
    }
    assert_eq!(count(&pool, "SELECT count(*) FROM orders").await, 0);
    assert_eq!(
        fake.posts(),
        0,
        "a refused caller never reaches the provider"
    );
}

#[sqlx::test]
async fn ticket_types_need_no_credential(pool: PgPool) {
    let fake = FakePayment::start().await;
    let api = Api::new(purchase_state(pool, &fake, |_| {}));
    assert_eq!(
        api.get("/api/v1/ticket-types", &[]).await.status,
        StatusCode::OK
    );
}

#[sqlx::test]
async fn a_disabled_account_cannot_purchase_and_its_tickets_stay_private(pool: PgPool) {
    let fake = FakePayment::start().await;
    let api = Api::new(purchase_state(pool.clone(), &fake, |_| {}));
    let gone = insert_account(
        &pool,
        "gone@example.com",
        Role::Passenger,
        "a long password",
    )
    .await;
    let other = insert_account(
        &pool,
        "other@example.com",
        Role::Passenger,
        "a long password",
    )
    .await;
    let gone_token = bearer(gone, Role::Passenger);
    let other_token = bearer(other, Role::Passenger);
    let issued = Uuid::new_v4();
    assert_eq!(
        buy(&api, &gone_token, issued, "single-ride", CARD_APPROVED)
            .await
            .status,
        StatusCode::CREATED
    );
    sqlx::query("UPDATE accounts SET disabled_at = now() WHERE id = $1")
        .bind(gone)
        .execute(&pool)
        .await
        .unwrap();

    let attempt = buy(
        &api,
        &gone_token,
        Uuid::new_v4(),
        "single-ride",
        CARD_APPROVED,
    )
    .await;
    assert_eq!(attempt.status, StatusCode::UNAUTHORIZED);
    assert_eq!(count(&pool, "SELECT count(*) FROM orders").await, 1);

    let theirs = api
        .get("/api/v1/tickets", &[("authorization", &other_token)])
        .await;
    assert_eq!(
        theirs.json,
        json!([]),
        "a disabled account's tickets are not exposed"
    );
}
