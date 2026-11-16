//! US1 (QRV-004, 006, 009; FR-04, FR-18, SC-002): the 60 minute window, transfers, voided
//! tickets and the unused ticket. Times are reached by backdating rows in SQL, never by
//! waiting; the exact boundary is a unit test of the decision function.

mod common;

use axum::http::StatusCode;
use common::{Api, count, insert_ticket, linked_validator, passenger, state, token_for, validate};
use sqlx::PgPool;
use uuid::Uuid;

const KEY_1: &str = "validator-key-1";
const KEY_2: &str = "validator-key-2";

async fn setup(pool: &PgPool) -> (Api, common::Ticket) {
    let api = Api::new(state(pool.clone()));
    let (account, _) = passenger(pool, "owner@example.com").await;
    let ticket = insert_ticket(pool, account).await;
    linked_validator(pool, "validator-01", "bus-01", KEY_1).await;
    linked_validator(pool, "validator-02", "bus-02", KEY_2).await;
    (api, ticket)
}

async fn backdate_first_validation(pool: &PgPool, ticket: Uuid, interval: &str) {
    sqlx::query(&format!(
        "UPDATE tickets SET first_validated_at = now() - interval '{interval}' WHERE id = $1"
    ))
    .bind(ticket)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test]
async fn a_scan_a_second_before_the_window_ends_is_accepted_as_a_transfer(pool: PgPool) {
    let (api, ticket) = setup(&pool).await;
    backdate_first_validation(&pool, ticket.id, "59 minutes 59 seconds").await;
    let reply = validate(&api, KEY_1, Uuid::new_v4(), &token_for(&ticket)).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
    assert_eq!(reply.json["result"], "accepted");
    assert_eq!(reply.json["kind"], "transfer");
    // the window did not move: it still ends 60 minutes after the stored first validation
    let ends: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(
        "SELECT first_validated_at + interval '60 minutes' FROM tickets WHERE id = $1",
    )
    .bind(ticket.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let valid_until: chrono::DateTime<chrono::Utc> =
        serde_json::from_value(reply.json["valid_until"].clone()).unwrap();
    assert_eq!(valid_until, ends);
}

#[sqlx::test]
async fn a_scan_a_second_after_the_window_ends_is_expired_and_no_journey(pool: PgPool) {
    let (api, ticket) = setup(&pool).await;
    backdate_first_validation(&pool, ticket.id, "60 minutes 1 second").await;
    let reply = validate(&api, KEY_1, Uuid::new_v4(), &token_for(&ticket)).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json["result"], "rejected");
    assert_eq!(reply.json["reason"], "expired");
    assert_eq!(reply.json["ticket_id"], ticket.id.to_string());
    let (kind, reason, ticket_id): (String, Option<String>, Option<Uuid>) =
        sqlx::query_as("SELECT kind, reason, ticket_id FROM validations")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        (kind.as_str(), reason.as_deref(), ticket_id),
        ("rejected", Some("expired"), Some(ticket.id))
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM outbox").await,
        0,
        "no journey, no event"
    );
}

#[sqlx::test]
async fn a_scan_on_another_bus_inside_the_window_is_a_recorded_transfer(pool: PgPool) {
    let (api, ticket) = setup(&pool).await;
    let first = validate(&api, KEY_1, Uuid::new_v4(), &token_for(&ticket)).await;
    assert_eq!(first.json["kind"], "first");
    let transfer = validate(&api, KEY_2, Uuid::new_v4(), &token_for(&ticket)).await;
    assert_eq!(transfer.status, StatusCode::OK, "{}", transfer.json);
    assert_eq!(transfer.json["result"], "accepted");
    assert_eq!(transfer.json["kind"], "transfer");
    assert_eq!(transfer.json["bus_id"], "bus-02");
    assert_eq!(
        transfer.json["valid_until"], first.json["valid_until"],
        "the window did not move"
    );
    assert_ne!(transfer.json["validation_id"], first.json["validation_id"]);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM validations WHERE kind IN ('first', 'transfer')"
        )
        .await,
        2
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM outbox").await,
        2,
        "one event per journey"
    );
}

#[sqlx::test]
async fn a_voided_ticket_is_used(pool: PgPool) {
    let (api, ticket) = setup(&pool).await;
    sqlx::query("UPDATE tickets SET voided_at = now() WHERE id = $1")
        .bind(ticket.id)
        .execute(&pool)
        .await
        .unwrap();
    let reply = validate(&api, KEY_1, Uuid::new_v4(), &token_for(&ticket)).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json["result"], "rejected");
    assert_eq!(reply.json["reason"], "used");
    assert_eq!(reply.json["ticket_id"], ticket.id.to_string());
    let first: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT first_validated_at FROM tickets WHERE id = $1")
            .bind(ticket.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(first, None, "a voided ticket never starts a window");
}

#[sqlx::test]
async fn an_unused_ticket_does_not_expire_however_old_it_is(pool: PgPool) {
    // The spec's assumption (U1): the requirements give no limit between purchase and first
    // use. The token is fetched after the backdating, as a passenger's client would.
    let (api, ticket) = setup(&pool).await;
    sqlx::query("UPDATE tickets SET issued_at = now() - interval '400 days' WHERE id = $1")
        .bind(ticket.id)
        .execute(&pool)
        .await
        .unwrap();
    let issued_at: i64 = sqlx::query_scalar(
        "SELECT floor(extract(epoch FROM issued_at))::bigint FROM tickets WHERE id = $1",
    )
    .bind(ticket.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let old = common::Ticket {
        id: ticket.id,
        issued_at,
    };
    let reply = validate(&api, KEY_1, Uuid::new_v4(), &token_for(&old)).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
    assert_eq!(reply.json["result"], "accepted");
    assert_eq!(reply.json["kind"], "first");
}
