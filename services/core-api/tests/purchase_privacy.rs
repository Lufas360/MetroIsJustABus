//! TP-015, SC-006: the card number, the request body and the `Authorization` header never
//! appear in logs, error bodies or any text column. Runs an approved, a declined and a
//! rejected purchase while capturing everything `tracing` emits.

mod common;

use std::{
    io::Write,
    sync::{Arc, Mutex},
};

use axum::http::StatusCode;
use common::{Api, buy, fake_payment::FakePayment, passenger, purchase_state};
use contracts::payment::{CARD_APPROVED, CARD_DECLINED};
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

#[sqlx::test]
async fn no_card_number_or_credential_is_logged_returned_or_stored(pool: PgPool) {
    let capture = Capture::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(capture.clone())
        .with_max_level(tracing::Level::TRACE)
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);

    let fake = FakePayment::start().await;
    let api = Api::new(purchase_state(pool.clone(), &fake, |_| {}));
    let (_, token) = passenger(&pool, "a@example.com").await;
    let bearer_value = token.trim_start_matches("Bearer ").to_owned();

    let mut bodies = Vec::new();
    for card in [CARD_APPROVED, CARD_DECLINED] {
        let reply = buy(&api, &token, Uuid::new_v4(), "single-ride", card).await;
        bodies.push(reply.json.to_string());
    }
    // A request the provider cannot accept: a 16-digit number that is not a test card.
    let rejected = buy(
        &api,
        &token,
        Uuid::new_v4(),
        "single-ride",
        "5555555555554444",
    )
    .await;
    assert_eq!(rejected.status, StatusCode::INTERNAL_SERVER_ERROR);
    bodies.push(rejected.json.to_string());

    let logs = String::from_utf8(capture.0.lock().unwrap().clone()).unwrap();
    assert!(
        logs.contains("ticket issued"),
        "the capture must see the purchase logs, or this test proves nothing"
    );
    let secrets = [
        CARD_APPROVED,
        CARD_DECLINED,
        "5555555555554444",
        bearer_value.as_str(),
    ];
    for secret in secrets {
        assert!(!logs.contains(secret), "a secret reached the logs");
        for body in &bodies {
            assert!(!body.contains(secret), "a secret reached a response body");
        }
    }

    // No text column of orders or tickets holds a card number.
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT row_to_json(o)::text FROM orders o UNION ALL SELECT row_to_json(t)::text FROM tickets t",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(!rows.is_empty());
    for (row,) in rows {
        for card in [CARD_APPROVED, CARD_DECLINED, "5555555555554444"] {
            assert!(!row.contains(card), "a card number reached the database");
        }
    }
}
