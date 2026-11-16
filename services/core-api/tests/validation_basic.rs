//! US1 (QRV-003 to 008, 014, 015; FR-04, FR-23, FR-24, FR-28; SC-001, SC-004): a validator
//! submits a token and gets an accepted or rejected answer, and every decided request is
//! recorded.

mod common;

use axum::http::StatusCode;
use common::{
    Api, Reply, bearer, count, ensure_bus, insert_account, insert_device, insert_key,
    insert_ticket, linked_validator, passenger, state, token_for, validate,
};
use contracts::{
    Envelope,
    auth::{DeviceType, Role},
    core_events::TicketValidated,
    validation::JourneyKind,
};
use core_api::{bootstrap::DEV_QR_SIGNING_SECRET, qr};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

const KEY: &str = "validator-key-1";

/// A caller to try: its name, its headers and the status it must get.
type Case = (&'static str, Vec<(&'static str, String)>, StatusCode);

/// An API, a passenger, their ticket and `validator-01` linked to `bus-01`.
async fn setup(pool: &PgPool) -> (Api, common::Ticket) {
    let api = Api::new(state(pool.clone()));
    let (account, _) = passenger(pool, "owner@example.com").await;
    let ticket = insert_ticket(pool, account).await;
    linked_validator(pool, "validator-01", "bus-01", KEY).await;
    (api, ticket)
}

async fn rows(pool: &PgPool) -> i64 {
    count(pool, "SELECT count(*) FROM validations").await
}

fn assert_no_ticket_id(reply: &Reply) {
    assert!(
        reply.json.get("ticket_id").is_none(),
        "an invalid or unknown token echoes no ticket: {}",
        reply.json
    );
}

#[sqlx::test]
async fn a_first_validation_is_accepted_and_recorded(pool: PgPool) {
    let (api, ticket) = setup(&pool).await;
    let reply = validate(&api, KEY, Uuid::new_v4(), &token_for(&ticket)).await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
    assert_eq!(reply.json["result"], "accepted");
    assert_eq!(reply.json["kind"], "first");
    assert_eq!(reply.json["ticket_id"], ticket.id.to_string());
    assert_eq!(reply.json["bus_id"], "bus-01");
    let validated_at: chrono::DateTime<chrono::Utc> =
        serde_json::from_value(reply.json["validated_at"].clone()).unwrap();
    let valid_until: chrono::DateTime<chrono::Utc> =
        serde_json::from_value(reply.json["valid_until"].clone()).unwrap();
    assert_eq!(valid_until - validated_at, chrono::Duration::minutes(60));

    assert_eq!(rows(&pool).await, 1);
    let (id, ticket_id, validator, bus, kind, outcome): (
        i64,
        Option<Uuid>,
        String,
        String,
        String,
        String,
    ) = sqlx::query_as(
        "SELECT id, ticket_id, validator_id, bus_id, kind, outcome FROM validations",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(reply.json["validation_id"], id);
    assert_eq!(ticket_id, Some(ticket.id));
    assert_eq!(
        (validator.as_str(), bus.as_str()),
        ("validator-01", "bus-01")
    );
    assert_eq!((kind.as_str(), outcome.as_str()), ("first", "accepted"));
    let first: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT first_validated_at FROM tickets WHERE id = $1")
            .bind(ticket.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        first,
        Some(validated_at),
        "the window starts at the answer's time"
    );
}

#[sqlx::test]
async fn the_bus_comes_from_the_validators_link_never_from_the_request(pool: PgPool) {
    let (api, ticket) = setup(&pool).await;
    // a request that names another bus is not read: unknown fields are ignored
    let reply = api
        .post(
            "/api/v1/validations",
            &[
                ("x-device-key", KEY),
                ("idempotency-key", &Uuid::new_v4().to_string()),
            ],
            json!({ "token": token_for(&ticket), "bus_id": "bus-99" }),
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json["bus_id"], "bus-01");
}

#[sqlx::test]
async fn an_invalid_token_is_rejected_recorded_without_a_ticket_and_changes_no_ticket(
    pool: PgPool,
) {
    let (api, ticket) = setup(&pool).await;
    let good = token_for(&ticket);
    let mut altered = good.clone();
    altered.replace_range(
        altered.len() - 1..,
        if good.ends_with('A') { "B" } else { "A" },
    );
    let oversize = format!("{good}{}", "A".repeat(300));
    let cases = [
        ("altered signature", altered),
        ("not a token", "not-a-token".to_owned()),
        ("empty", String::new()),
        ("over-long", oversize),
    ];
    for (n, (name, token)) in cases.iter().enumerate() {
        let reply = validate(&api, KEY, Uuid::new_v4(), token).await;
        assert_eq!(reply.status, StatusCode::OK, "{name}");
        assert_eq!(reply.json["result"], "rejected", "{name}");
        assert_eq!(reply.json["reason"], "invalid", "{name}");
        assert_no_ticket_id(&reply);
        assert_eq!(
            rows(&pool).await,
            n as i64 + 1,
            "{name}: the rejection is recorded"
        );
        // the answer says nothing about which part was wrong, and never echoes the token
        let text = reply.json.to_string();
        assert!(token.is_empty() || !text.contains(token.as_str()), "{name}");
    }
    let stored: i64 = count(
        &pool,
        "SELECT count(*) FROM validations WHERE ticket_id IS NULL AND kind = 'rejected'
           AND outcome = 'rejected' AND reason = 'invalid'",
    )
    .await;
    assert_eq!(stored, 4);
    let first: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT first_validated_at FROM tickets WHERE id = $1")
            .bind(ticket.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(first, None, "no rejection changes a ticket");
}

#[sqlx::test]
async fn a_signed_token_for_no_ticket_is_unknown_and_one_with_the_wrong_time_is_invalid(
    pool: PgPool,
) {
    let (api, ticket) = setup(&pool).await;
    let secret = DEV_QR_SIGNING_SECRET.as_bytes();

    let unknown = qr::sign(secret, Uuid::new_v4(), ticket.issued_at);
    let reply = validate(&api, KEY, Uuid::new_v4(), &unknown).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json["reason"], "unknown");
    assert_no_ticket_id(&reply);

    // right ticket, signed with another issue time: the signature is valid, the time is not
    let wrong_time = qr::sign(secret, ticket.id, ticket.issued_at + 1);
    let reply = validate(&api, KEY, Uuid::new_v4(), &wrong_time).await;
    assert_eq!(reply.json["result"], "rejected");
    assert_eq!(reply.json["reason"], "invalid");
    assert_no_ticket_id(&reply);

    // signed under another secret
    let forged = qr::sign(
        b"another-secret-of-at-least-32-bytes!!",
        ticket.id,
        ticket.issued_at,
    );
    let reply = validate(&api, KEY, Uuid::new_v4(), &forged).await;
    assert_eq!(reply.json["reason"], "invalid");

    assert_eq!(rows(&pool).await, 3);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM tickets WHERE first_validated_at IS NOT NULL"
        )
        .await,
        0
    );
}

#[sqlx::test]
async fn a_validator_with_no_linked_bus_is_refused_and_records_nothing(pool: PgPool) {
    let (api, ticket) = setup(&pool).await;
    insert_device(&pool, "validator-02", DeviceType::Validator).await;
    insert_key(&pool, "validator-02", "validator-key-2").await;
    let reply = validate(&api, "validator-key-2", Uuid::new_v4(), &token_for(&ticket)).await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN);
    assert_eq!(reply.json["error"], "validator_not_linked");
    assert_eq!(rows(&pool).await, 0);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM tickets WHERE first_validated_at IS NOT NULL"
        )
        .await,
        0
    );
}

#[sqlx::test]
async fn a_bad_request_is_refused_before_anything_is_decided(pool: PgPool) {
    let (api, ticket) = setup(&pool).await;
    let token = token_for(&ticket);
    let post = |headers: Vec<(&'static str, String)>, body: Value| {
        let api = api.clone();
        async move {
            let headers: Vec<(&str, &str)> =
                headers.iter().map(|(n, v)| (*n, v.as_str())).collect();
            api.post("/api/v1/validations", &headers, body).await
        }
    };
    let key = ("x-device-key", KEY.to_owned());
    let cases = [
        (
            "no idempotency key",
            post(vec![key.clone()], json!({ "token": token })).await,
        ),
        (
            "key not a uuid",
            post(
                vec![key.clone(), ("idempotency-key", "abc".into())],
                json!({ "token": token }),
            )
            .await,
        ),
        (
            "no token field",
            post(
                vec![key.clone(), ("idempotency-key", Uuid::new_v4().to_string())],
                json!({}),
            )
            .await,
        ),
        (
            "token not a string",
            post(
                vec![key.clone(), ("idempotency-key", Uuid::new_v4().to_string())],
                json!({ "token": 5 }),
            )
            .await,
        ),
    ];
    for (name, reply) in cases {
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{name}");
        assert_eq!(reply.json["error"], "invalid_request", "{name}");
    }
    assert_eq!(rows(&pool).await, 0);
}

#[sqlx::test]
async fn only_a_validator_device_may_validate(pool: PgPool) {
    let (api, ticket) = setup(&pool).await;
    let token = token_for(&ticket);
    let (_, passenger_auth) = passenger(&pool, "p2@example.com").await;
    let operator = insert_account(&pool, "op@example.com", Role::Operator, "a long password").await;
    ensure_bus(&pool, "bus-01").await;
    insert_key(&pool, "bus-01", "bus-key-1").await;
    let body = json!({ "token": token });
    let idem = Uuid::new_v4().to_string();
    let cases: Vec<Case> = vec![
        ("anonymous", vec![], StatusCode::UNAUTHORIZED),
        (
            "passenger",
            vec![("authorization", passenger_auth)],
            StatusCode::FORBIDDEN,
        ),
        (
            "operator",
            vec![("authorization", bearer(operator, Role::Operator))],
            StatusCode::FORBIDDEN,
        ),
        (
            "bus device",
            vec![("x-device-key", "bus-key-1".into())],
            StatusCode::FORBIDDEN,
        ),
        (
            "unknown key",
            vec![("x-device-key", "no-such-key".into())],
            StatusCode::UNAUTHORIZED,
        ),
    ];
    for (name, mut headers, expected) in cases {
        headers.push(("idempotency-key", idem.clone()));
        let headers: Vec<(&str, &str)> = headers.iter().map(|(n, v)| (*n, v.as_str())).collect();
        let reply = api
            .post("/api/v1/validations", &headers, body.clone())
            .await;
        assert_eq!(reply.status, expected, "{name}");
    }
    assert_eq!(rows(&pool).await, 0);
}

async fn outbox(
    pool: &PgPool,
) -> Vec<(Uuid, String, Value, Option<chrono::DateTime<chrono::Utc>>)> {
    sqlx::query_as("SELECT id, subject, payload, published_at FROM outbox ORDER BY created_at")
        .fetch_all(pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn an_accepted_journey_records_one_unpublished_event_and_a_rejection_none(pool: PgPool) {
    let (api, ticket) = setup(&pool).await;
    let reply = validate(&api, KEY, Uuid::new_v4(), &token_for(&ticket)).await;
    assert_eq!(reply.json["result"], "accepted");

    let events = outbox(&pool).await;
    assert_eq!(events.len(), 1);
    let (event_id, subject, payload, published) = &events[0];
    assert_eq!(subject, "core.v1.ticket.validated");
    assert!(published.is_none(), "published later by the relay");
    let envelope: Envelope<TicketValidated> = serde_json::from_value(payload.clone()).unwrap();
    assert_eq!(envelope.event_id, *event_id);
    assert_eq!(envelope.data.ticket_id, ticket.id);
    assert_eq!(envelope.data.kind, JourneyKind::First);
    assert_eq!(envelope.data.bus_id, "bus-01");
    assert_eq!(
        envelope.data.validation_id,
        reply.json["validation_id"].as_i64().unwrap()
    );
    let text = payload.to_string();
    assert!(
        !text.contains("account_id") && !text.contains("token"),
        "{text}"
    );

    // a rejection adds no event
    let rejected = validate(&api, KEY, Uuid::new_v4(), "not-a-token").await;
    assert_eq!(rejected.json["result"], "rejected");
    assert_eq!(outbox(&pool).await.len(), 1);
}
