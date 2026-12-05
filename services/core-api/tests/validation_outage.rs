//! US2 (QRV-007, QRV-014; FR-25, NFR-10; SC-005): when the database cannot decide, nothing is
//! recorded and no result is implied; the event stream is not needed to validate.
//!
//! The outbox is only a table here, so these tests run with no NATS server: validation never
//! needs the stream. Publishing after a stream outage is checked by the Compose scenario, not
//! here (research R12, quickstart scenario 7).

mod common;

use axum::http::StatusCode;
use common::{Api, count, insert_ticket, linked_validator, passenger, state, token_for, validate};
use sqlx::{PgPool, postgres::PgPoolOptions};
use uuid::Uuid;

const KEY: &str = "validator-key-1";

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

#[sqlx::test]
async fn with_the_database_down_nothing_is_decided_or_recorded_and_the_same_key_works_after(
    pool: PgPool,
) {
    let (api, ticket) = setup(&pool).await;
    // a second connection pool survives the outage so the test can look at the database
    let observer = PgPoolOptions::new()
        .max_connections(2)
        .connect_with((*pool.connect_options()).clone())
        .await
        .unwrap();
    let down = Api::new(state({
        let broken = PgPoolOptions::new()
            .max_connections(1)
            .connect_with((*pool.connect_options()).clone())
            .await
            .unwrap();
        broken.close().await;
        broken
    }));

    let key = Uuid::new_v4();
    let token = token_for(&ticket);
    let during = validate(&down, KEY, key, &token).await;
    assert_eq!(
        during.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{}",
        during.json
    );
    assert!(during.json.get("result").is_none(), "no result is implied");
    assert_eq!(rows(&observer).await, 0);

    // the validator retries with the same key once the database is back
    let after = validate(&api, KEY, key, &token).await;
    assert_eq!(after.status, StatusCode::OK);
    assert_eq!(after.json["result"], "accepted");
    assert_eq!(rows(&observer).await, 1);
    let again = validate(&api, KEY, key, &token).await;
    assert_eq!(again.json, after.json);
    assert_eq!(rows(&observer).await, 1);
}

#[sqlx::test]
async fn a_failure_after_the_decision_rolls_everything_back_and_a_retry_succeeds(pool: PgPool) {
    let (api, ticket) = setup(&pool).await;
    // The ticket update and the validation row succeed; the outbox insert, last in the
    // transaction, is refused. Everything must roll back together.
    sqlx::query(
        "CREATE FUNCTION refuse_outbox() RETURNS trigger LANGUAGE plpgsql AS
         $$ BEGIN RAISE EXCEPTION 'outbox refused'; END $$",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "CREATE TRIGGER refuse_outbox BEFORE INSERT ON outbox
         FOR EACH ROW EXECUTE FUNCTION refuse_outbox()",
    )
    .execute(&pool)
    .await
    .unwrap();

    let key = Uuid::new_v4();
    let token = token_for(&ticket);
    let failed = validate(&api, KEY, key, &token).await;
    assert_eq!(
        failed.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{}",
        failed.json
    );
    assert_eq!(failed.json["error"], "database_unavailable");
    assert_eq!(rows(&pool).await, 0, "no validation row");
    assert_eq!(
        count(&pool, "SELECT count(*) FROM outbox").await,
        0,
        "no event"
    );
    let first: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT first_validated_at FROM tickets WHERE id = $1")
            .bind(ticket.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(first, None, "the window did not start");

    sqlx::query("DROP TRIGGER refuse_outbox ON outbox")
        .execute(&pool)
        .await
        .unwrap();
    let retry = validate(&api, KEY, key, &token).await;
    assert_eq!(retry.status, StatusCode::OK);
    assert_eq!(retry.json["kind"], "first");
    assert_eq!(rows(&pool).await, 1);
    assert_eq!(count(&pool, "SELECT count(*) FROM outbox").await, 1);
}

#[sqlx::test]
async fn validation_does_not_need_the_event_stream(pool: PgPool) {
    // No relay and no NATS run in these tests, which is the stream being down: the answer
    // does not depend on it and the event waits, unpublished, in the outbox (NFR-10).
    let (api, ticket) = setup(&pool).await;
    let reply = validate(&api, KEY, Uuid::new_v4(), &token_for(&ticket)).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json["result"], "accepted");
    let unpublished = count(
        &pool,
        "SELECT count(*) FROM outbox WHERE published_at IS NULL AND subject = 'core.v1.ticket.validated'",
    )
    .await;
    assert_eq!(unpublished, 1);
}
