//! US1 (QRV-001, QRV-002; FR-23, FR-43): a passenger fetches the QR token of a ticket they own.

mod common;

use axum::http::StatusCode;
use common::{
    Api, bearer, insert_account, insert_device, insert_key, insert_ticket, passenger, state,
};
use contracts::{
    auth::{DeviceType, Role},
    validation::QrResponse,
};
use core_api::{bootstrap::DEV_QR_SIGNING_SECRET, qr};
use sqlx::PgPool;

fn qr_path(ticket: impl std::fmt::Display) -> String {
    format!("/api/v1/tickets/{ticket}/qr")
}

#[sqlx::test]
async fn the_owner_gets_a_signed_token_for_their_ticket(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    let (account, auth) = passenger(&pool, "owner@example.com").await;
    let ticket = insert_ticket(&pool, account).await;

    let reply = api
        .get(&qr_path(ticket.id), &[("authorization", &auth)])
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(
        reply
            .headers
            .get("cache-control")
            .map(|v| v.to_str().unwrap()),
        Some("no-store")
    );
    let body: QrResponse = serde_json::from_value(reply.json.clone()).unwrap();
    assert_eq!(body.ticket_id, ticket.id);
    assert_eq!(body.issued_at.timestamp(), ticket.issued_at);
    assert_eq!(
        body.issued_at.timestamp_subsec_nanos(),
        0,
        "whole seconds, as the token has"
    );
    // the token verifies under the secret and names exactly this ticket and time
    assert_eq!(
        qr::parse_and_verify(DEV_QR_SIGNING_SECRET.as_bytes(), &body.token),
        Ok((ticket.id, ticket.issued_at))
    );
}

#[sqlx::test]
async fn the_token_is_the_same_each_time_and_holds_no_personal_data(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    let (account, auth) = passenger(&pool, "owner@example.com").await;
    let ticket = insert_ticket(&pool, account).await;
    let first = api
        .get(&qr_path(ticket.id), &[("authorization", &auth)])
        .await;
    let second = api
        .get(&qr_path(ticket.id), &[("authorization", &auth)])
        .await;
    assert_eq!(first.json["token"], second.json["token"]);
    let text = first.json.to_string();
    assert!(!text.contains(&account.to_string()), "no account id");
    assert!(!text.contains("owner@example.com"), "no email");
    assert!(!text.contains("4242"), "no card data");
}

#[sqlx::test]
async fn another_accounts_ticket_a_missing_one_and_a_malformed_id_are_all_not_found(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    let (owner, _) = passenger(&pool, "owner@example.com").await;
    let (_, other_auth) = passenger(&pool, "other@example.com").await;
    let ticket = insert_ticket(&pool, owner).await;

    let foreign = api
        .get(&qr_path(ticket.id), &[("authorization", &other_auth)])
        .await;
    let missing = api
        .get(
            &qr_path(uuid::Uuid::new_v4()),
            &[("authorization", &other_auth)],
        )
        .await;
    let malformed = api
        .get(&qr_path("not-a-uuid"), &[("authorization", &other_auth)])
        .await;
    for (name, reply) in [
        ("foreign", &foreign),
        ("missing", &missing),
        ("malformed", &malformed),
    ] {
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{name}");
        assert_eq!(reply.json["error"], "not_found", "{name}");
    }
    assert_eq!(
        foreign.json, missing.json,
        "a foreign ticket looks like a missing one"
    );
    assert!(foreign.json.get("token").is_none());
}

#[sqlx::test]
async fn only_a_signed_in_passenger_may_ask(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    let (owner, _) = passenger(&pool, "owner@example.com").await;
    let ticket = insert_ticket(&pool, owner).await;
    let operator = insert_account(&pool, "op@example.com", Role::Operator, "a long password").await;
    let admin = insert_account(&pool, "admin@example.com", Role::Admin, "a long password").await;
    insert_device(&pool, "bus-01", DeviceType::Bus).await;
    insert_key(&pool, "bus-01", "bus-key-1").await;
    insert_device(&pool, "validator-01", DeviceType::Validator).await;
    insert_key(&pool, "validator-01", "validator-key-1").await;

    let anonymous = api.get(&qr_path(ticket.id), &[]).await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    let operator = api
        .get(
            &qr_path(ticket.id),
            &[("authorization", &bearer(operator, Role::Operator))],
        )
        .await;
    let admin = api
        .get(
            &qr_path(ticket.id),
            &[("authorization", &bearer(admin, Role::Admin))],
        )
        .await;
    let bus = api
        .get(&qr_path(ticket.id), &[("x-device-key", "bus-key-1")])
        .await;
    let validator = api
        .get(&qr_path(ticket.id), &[("x-device-key", "validator-key-1")])
        .await;
    for (name, reply) in [
        ("operator", operator),
        ("admin", admin),
        ("bus", bus),
        ("validator", validator),
    ] {
        assert_eq!(reply.status, StatusCode::FORBIDDEN, "{name}");
        assert!(reply.json.get("token").is_none(), "{name}");
    }
}
