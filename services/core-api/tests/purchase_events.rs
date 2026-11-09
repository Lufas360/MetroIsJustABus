//! US4 (NFR-09, NFR-10; TP-013, 014, SC-005): one `core.v1.ticket.issued` event per ticket,
//! recorded in the ticket's own transaction, with a deterministic id. The outbox is only a
//! table here, so these tests run with no NATS server: purchase never needs the stream.
//! Publishing after a stream outage is checked by the Compose scenario, not here.

mod common;

use axum::http::StatusCode;
use common::{
    Api, buy, count, fake_payment::FakePayment, insert_account, passenger, purchase_state,
};
use contracts::{Envelope, auth::Role, core_events::TicketIssued, payment::CARD_APPROVED};
use core_api::purchase::{reconcile::reconcile_once, saga};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

async fn outbox(pool: &PgPool) -> Vec<(Uuid, String, Value, bool)> {
    sqlx::query_as::<_, (Uuid, String, Value, Option<chrono::DateTime<chrono::Utc>>)>(
        "SELECT id, subject, payload, published_at FROM outbox ORDER BY created_at",
    )
    .fetch_all(pool)
    .await
    .unwrap()
    .into_iter()
    .map(|(id, subject, payload, published)| (id, subject, payload, published.is_some()))
    .collect()
}

#[sqlx::test]
async fn a_purchase_records_exactly_one_unpublished_ticket_issued_event(pool: PgPool) {
    let fake = FakePayment::start().await;
    let api = Api::new(purchase_state(pool.clone(), &fake, |_| {}));
    let (account, token) = passenger(&pool, "a@example.com").await;

    let reply = buy(&api, &token, Uuid::new_v4(), "single-ride", CARD_APPROVED).await;
    assert_eq!(reply.status, StatusCode::CREATED);

    let rows = outbox(&pool).await;
    assert_eq!(rows.len(), 1);
    let (event_id, subject, payload, published) = &rows[0];
    assert_eq!(subject, "core.v1.ticket.issued");
    assert!(!published, "published later by the relay");
    let envelope: Envelope<TicketIssued> = serde_json::from_value(payload.clone()).unwrap();
    let ticket_id: Uuid = reply.json["ticket_id"].as_str().unwrap().parse().unwrap();
    assert_eq!(envelope.event_id, *event_id);
    assert_eq!(envelope.data.ticket_id, ticket_id);
    assert_eq!(envelope.data.account_id, account);
    assert_eq!(envelope.data.ticket_type, "single-ride");
    assert_eq!(
        envelope.event_id,
        saga::ticket_event_id(ticket_id),
        "deterministic id"
    );
}

#[sqlx::test]
async fn replays_and_reconciliation_add_no_second_event(pool: PgPool) {
    let fake = FakePayment::start().await;
    let state = purchase_state(pool.clone(), &fake, |_| {});
    let api = Api::new(state.clone());
    let (_, token) = passenger(&pool, "a@example.com").await;
    let key = Uuid::new_v4();
    buy(&api, &token, key, "single-ride", CARD_APPROVED).await;

    buy(&api, &token, key, "single-ride", CARD_APPROVED).await;
    reconcile_once(&state).await.unwrap();

    assert_eq!(count(&pool, "SELECT count(*) FROM outbox").await, 1);
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 1);
}

#[sqlx::test]
async fn events_match_tickets_one_to_one_across_many_purchases(pool: PgPool) {
    let fake = FakePayment::start().await;
    let state = purchase_state(pool.clone(), &fake, |_| {});
    let api = Api::new(state.clone());
    let (_, token) = passenger(&pool, "a@example.com").await;
    for _ in 0..4 {
        buy(&api, &token, Uuid::new_v4(), "single-ride", CARD_APPROVED).await;
    }
    // One more through the reconciler.
    let owner = insert_account(&pool, "b@example.com", Role::Passenger, "a long password").await;
    sqlx::query(
        "INSERT INTO orders (id, account_id, ticket_type_id, amount_cents, currency,
                             request_fingerprint, state, charge_id)
         VALUES ($1, $2, 'single-ride', 150, 'EUR', '\\x00', 'paid', $3)",
    )
    .bind(Uuid::new_v4())
    .bind(owner)
    .bind(Uuid::new_v4())
    .execute(&pool)
    .await
    .unwrap();
    reconcile_once(&state).await.unwrap();

    let tickets: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM tickets ORDER BY id")
        .fetch_all(&pool)
        .await
        .unwrap();
    let mut events: Vec<Uuid> = outbox(&pool)
        .await
        .into_iter()
        .map(|(_, _, payload, _)| {
            serde_json::from_value::<Envelope<TicketIssued>>(payload)
                .unwrap()
                .data
                .ticket_id
        })
        .collect();
    events.sort();
    assert_eq!(tickets.len(), 5);
    assert_eq!(
        events, tickets,
        "every ticket has exactly one event and no event lacks a ticket"
    );
}

#[sqlx::test]
async fn a_declined_purchase_emits_no_event(pool: PgPool) {
    let fake = FakePayment::start().await;
    let api = Api::new(purchase_state(pool.clone(), &fake, |_| {}));
    let (_, token) = passenger(&pool, "a@example.com").await;

    let reply = buy(
        &api,
        &token,
        Uuid::new_v4(),
        "single-ride",
        contracts::payment::CARD_DECLINED,
    )
    .await;

    assert_eq!(reply.status, StatusCode::PAYMENT_REQUIRED);
    assert_eq!(count(&pool, "SELECT count(*) FROM outbox").await, 0);
}

#[test]
fn the_event_id_namespace_never_changes() {
    // A change would break deduplication of events already published (research R9).
    assert_eq!(
        saga::TICKET_EVENT_NAMESPACE.to_string(),
        "6d657472-6f69-7361-6275-730000060001"
    );
    let ticket = Uuid::from_u128(1);
    assert_eq!(saga::ticket_event_id(ticket), saga::ticket_event_id(ticket));
    assert_ne!(
        saga::ticket_event_id(ticket),
        saga::ticket_event_id(Uuid::from_u128(2))
    );
}
