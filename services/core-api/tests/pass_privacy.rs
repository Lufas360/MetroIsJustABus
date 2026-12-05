//! US5 (PAS-015, PAS-017, SC-008): the card kept for renewal never appears in a response, an
//! event, an outbox payload, an attempt row or a log, and is erased when renewal is cancelled,
//! the pass expires or the order fails. It is stored in exactly two columns: the open monthly
//! order and the renewal row of a pass that is still renewing. Runs monthly passes through
//! purchase, renewal, a declined grace period, unknown outcomes, cancellation and expiry
//! while capturing everything `tracing` emits.

mod common;

use std::{
    io::Write,
    sync::{Arc, Mutex, OnceLock},
};

use axum::http::StatusCode;
use chrono::{Duration, Utc};
use common::{
    Api, buy, count, fake_payment::FakePayment, passenger, purchase_state, renewal_events,
    seed_pass,
};
use contracts::payment::{CARD_APPROVED, CARD_DECLINED, CARD_RESPONSE_LOST, CARD_TIMEOUT};
use core_api::{
    passes::{job::renew_once, period},
    purchase::reconcile::reconcile_once,
};
use sqlx::PgPool;
use tracing_subscriber::fmt::MakeWriter;
use uuid::Uuid;

#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Vec<u8>>>);

impl Write for Capture {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for Capture {
    type Writer = Capture;
    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

/// One capture for the whole test binary. A scoped subscriber (`set_default`) only covers its own
/// thread, and the tests of this file run in parallel: another test reaching a log statement first
/// can leave it uncaptured, so the capture is installed once, globally, before any test logs.
fn install_capture() -> Capture {
    static CAPTURE: OnceLock<Capture> = OnceLock::new();
    CAPTURE
        .get_or_init(|| {
            let capture = Capture::default();
            let subscriber = tracing_subscriber::fmt()
                .with_writer(capture.clone())
                .with_max_level(tracing::Level::TRACE)
                .finish();
            tracing::subscriber::set_global_default(subscriber)
                .expect("no other global subscriber in this test binary");
            capture
        })
        .clone()
}

const CARDS: [&str; 4] = [
    CARD_APPROVED,
    CARD_DECLINED,
    CARD_RESPONSE_LOST,
    CARD_TIMEOUT,
];

/// No card number in `text`.
fn assert_no_card_number(text: &str, what: &str) {
    for card in CARDS {
        assert!(!text.contains(card), "a card number reached {what}");
    }
}

/// No card number and no card field in `text`: for responses and events, whose shape is the
/// contract. Logs are only checked for numbers: when a statement is slow, sqlx logs its SQL
/// text, which names the column but carries no value.
fn assert_no_card(text: &str, what: &str) {
    assert_no_card_number(text, what);
    for field in ["card_number", "renewal_card"] {
        assert!(!text.contains(field), "the field {field} reached {what}");
    }
}

#[sqlx::test]
async fn the_renewal_card_never_leaves_its_two_columns_and_is_erased_when_renewal_ends(
    pool: PgPool,
) {
    let capture = install_capture();

    let fake = FakePayment::start().await;
    let state = purchase_state(pool.clone(), &fake, |_| {});
    let api = Api::new(state.clone());
    let (account, token) = passenger(&pool, "a@example.com").await;
    let headers = [("authorization", token.as_str())];
    let mut bodies = Vec::new();

    // Purchases through the API: an approved pass and a monthly order left open by a timeout.
    let approved = buy(&api, &token, Uuid::new_v4(), "monthly-pass", CARD_APPROVED).await;
    assert_eq!(approved.status, StatusCode::CREATED, "{}", approved.json);
    bodies.push(approved.json.to_string());
    let open = buy(&api, &token, Uuid::new_v4(), "monthly-pass", CARD_TIMEOUT).await;
    assert_eq!(open.status, StatusCode::ACCEPTED);
    bodies.push(open.json.to_string());
    let on_orders: Vec<String> =
        sqlx::query_scalar("SELECT renewal_card FROM orders WHERE renewal_card IS NOT NULL")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        on_orders,
        vec![CARD_TIMEOUT.to_owned()],
        "only the open order keeps a card"
    );

    // Passes already due, one for each way a renewal can go.
    let anchor = Utc::now() - Duration::days(40);
    let first_end = period::period_end(anchor, 1);
    for card in [CARD_DECLINED, CARD_RESPONSE_LOST, CARD_TIMEOUT] {
        seed_pass(&pool, account, Some(card), anchor).await;
    }
    for step in [
        5,
        35,
        3600 * 24 + 10,
        3600 * 48 + 10,
        3600 * 71 + 10,
        3600 * 73,
        3600 * 80,
    ] {
        renew_once(&state, first_end + Duration::seconds(step))
            .await
            .unwrap();
    }
    bodies.push(api.get("/api/v1/tickets", &headers).await.json.to_string());

    // The purchase reconciler fails the stuck timeout order, which gives its card up.
    sqlx::query("UPDATE orders SET created_at = now() - interval '10 minutes'")
        .execute(&pool)
        .await
        .unwrap();
    reconcile_once(&state).await.unwrap();

    // Cancel whatever still renews and read the list again.
    let tickets: Vec<Uuid> = sqlx::query_scalar("SELECT ticket_id FROM pass_renewals")
        .fetch_all(&pool)
        .await
        .unwrap();
    for ticket in &tickets {
        let reply = api
            .call(
                "DELETE",
                &format!("/api/v1/tickets/{ticket}/renewal"),
                &headers,
                None,
            )
            .await;
        bodies.push(reply.json.to_string());
    }
    bodies.push(api.get("/api/v1/tickets", &headers).await.json.to_string());

    // Nothing the system emitted carries a card.
    let logs = String::from_utf8(capture.0.lock().unwrap().clone()).unwrap();
    assert!(
        logs.contains("ticket issued"),
        "the capture must see the purchase logs, or this test proves nothing"
    );
    assert_no_card_number(&logs, "the logs");
    for body in &bodies {
        assert_no_card(body, "a response body");
    }
    let events = renewal_events(&pool).await;
    assert!(!events.is_empty(), "the run produced renewal events");
    for event in events {
        assert_no_card(&event.to_string(), "a renewal event");
    }
    let outbox: Vec<String> = sqlx::query_scalar("SELECT payload::text FROM outbox")
        .fetch_all(&pool)
        .await
        .unwrap();
    for payload in &outbox {
        assert_no_card(payload, "an outbox payload");
    }
    // The attempt rows have no card column; no other table holds a card number.
    for table in ["renewal_attempts", "tickets", "validations", "outbox"] {
        let rows: Vec<String> =
            sqlx::query_scalar(&format!("SELECT row_to_json(t)::text FROM {table} t"))
                .fetch_all(&pool)
                .await
                .unwrap();
        for row in rows {
            for card in CARDS {
                assert!(!row.contains(card), "a card number reached {table}");
            }
        }
    }
    // Every pass was cancelled or expired and every open order failed: no card is kept.
    assert!(
        count(&pool, "SELECT count(*) FROM pass_renewals").await >= 4,
        "the run had passes to renew"
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM pass_renewals WHERE card_number IS NOT NULL"
        )
        .await,
        0,
        "every renewal row gave its card up"
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM orders WHERE renewal_card IS NOT NULL"
        )
        .await,
        0,
        "every open order gave its card up"
    );
}

#[sqlx::test]
async fn a_declined_purchase_and_a_cancelled_pass_keep_no_card_anywhere(pool: PgPool) {
    install_capture();
    let fake = FakePayment::start().await;
    let state = purchase_state(pool.clone(), &fake, |_| {});
    let api = Api::new(state);
    let (_, token) = passenger(&pool, "a@example.com").await;

    let declined = buy(&api, &token, Uuid::new_v4(), "monthly-pass", CARD_DECLINED).await;
    assert_eq!(declined.status, StatusCode::PAYMENT_REQUIRED);
    let approved = buy(&api, &token, Uuid::new_v4(), "monthly-pass", CARD_APPROVED).await;
    let ticket = approved.json["ticket_id"].as_str().unwrap().to_owned();
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM pass_renewals WHERE card_number IS NOT NULL"
        )
        .await,
        1
    );

    let cancelled = api
        .call(
            "DELETE",
            &format!("/api/v1/tickets/{ticket}/renewal"),
            &[("authorization", &token)],
            None,
        )
        .await;

    assert_eq!(cancelled.status, StatusCode::NO_CONTENT);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM pass_renewals WHERE card_number IS NOT NULL"
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM orders WHERE renewal_card IS NOT NULL"
        )
        .await,
        0
    );
}
