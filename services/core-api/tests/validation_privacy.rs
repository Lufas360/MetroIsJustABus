//! QRV-015, SC-004: the signing secret, a submitted token, the device key and the passenger's
//! account id and email never appear in logs, response bodies or any stored column. Runs
//! accepted, repeated, rejected and unknown validations while capturing everything `tracing`
//! emits.

mod common;

use std::{
    io::Write,
    sync::{Arc, Mutex},
};

use common::{Api, insert_ticket, linked_validator, passenger, state, token_for, validate};
use core_api::{bootstrap::DEV_QR_SIGNING_SECRET, qr};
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
async fn no_secret_token_key_or_personal_data_is_logged_returned_or_stored(pool: PgPool) {
    let capture = Capture::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(capture.clone())
        .with_max_level(tracing::Level::TRACE)
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);

    let api = Api::new(state(pool.clone()));
    let (account, _) = passenger(&pool, "private.person@example.com").await;
    let ticket = insert_ticket(&pool, account).await;
    linked_validator(&pool, "validator-01", "bus-01", "validator-key-1").await;
    let key = "validator-key-1";

    let good = token_for(&ticket);
    let unknown = qr::sign(
        DEV_QR_SIGNING_SECRET.as_bytes(),
        Uuid::new_v4(),
        1_700_000_000,
    );
    let mut altered = good.clone();
    altered.replace_range(
        altered.len() - 1..,
        if good.ends_with('A') { "B" } else { "A" },
    );
    let garbage = "not-a-token-but-still-private-text";

    let repeated = Uuid::new_v4();
    let mut bodies = Vec::new();
    for (idempotency, token) in [
        (repeated, good.as_str()),
        (repeated, good.as_str()),
        (Uuid::new_v4(), good.as_str()),
        (Uuid::new_v4(), unknown.as_str()),
        (Uuid::new_v4(), altered.as_str()),
        (Uuid::new_v4(), garbage),
    ] {
        bodies.push(
            validate(&api, key, idempotency, token)
                .await
                .json
                .to_string(),
        );
    }
    // a conflict answer too: the repeated key with another token
    bodies.push(
        validate(&api, key, repeated, garbage)
            .await
            .json
            .to_string(),
    );

    let logs = String::from_utf8(capture.0.lock().unwrap().clone()).unwrap();
    assert!(
        logs.contains("validation decided"),
        "the capture must see the validation logs, or this test proves nothing"
    );
    let signature_of = |token: &str| token.rsplit('.').next().unwrap().to_owned();
    let secrets = [
        DEV_QR_SIGNING_SECRET.to_owned(),
        good.clone(),
        signature_of(&good),
        unknown.clone(),
        altered.clone(),
        garbage.to_owned(),
        key.to_owned(),
        account.to_string(),
        "private.person@example.com".to_owned(),
    ];
    for secret in &secrets {
        assert!(!logs.contains(secret), "`{secret}` reached the logs");
        for body in &bodies {
            assert!(!body.contains(secret), "`{secret}` reached a response body");
        }
    }

    // No column of `validations` holds a token, a secret or personal data.
    let rows: Vec<(String,)> = sqlx::query_as("SELECT row_to_json(v)::text FROM validations v")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert!(rows.len() >= 5, "rows were recorded: {}", rows.len());
    for (row,) in rows {
        for secret in &secrets {
            assert!(
                !row.contains(secret),
                "`{secret}` reached the database: {row}"
            );
        }
    }
}
