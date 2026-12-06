//! US2 (QRV-010, QRV-011; FR-25, FR-26; SC-003): a repeated request, a lost response or an
//! accidental second scan returns the first answer and never records a second journey.
//!
//! `validations` is append-only, so a test that needs old rows turns the guard off for one
//! statement (the table owner can) and on again; no test sleeps.

mod common;

use axum::http::StatusCode;
use common::{Api, count, insert_ticket, linked_validator, passenger, state, token_for, validate};
use serde_json::Value;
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

async fn rows(pool: &PgPool) -> i64 {
    count(pool, "SELECT count(*) FROM validations").await
}

/// Makes every stored validation `seconds` older, through the one statement the guard blocks.
async fn age_validations(pool: &PgPool, seconds: i64) {
    for statement in [
        "ALTER TABLE validations DISABLE TRIGGER validations_no_update_delete",
        &format!("UPDATE validations SET occurred_at = occurred_at - interval '{seconds} seconds'"),
        "ALTER TABLE validations ENABLE TRIGGER validations_no_update_delete",
    ] {
        sqlx::query(statement).execute(pool).await.unwrap();
    }
}

#[sqlx::test]
async fn the_same_key_and_token_repeated_gives_the_same_answer_and_one_row(pool: PgPool) {
    let (api, ticket) = setup(&pool).await;
    let key = Uuid::new_v4();
    let token = token_for(&ticket);
    let original = validate(&api, KEY_1, key, &token).await;
    assert_eq!(original.status, StatusCode::OK);
    assert_eq!(original.json["kind"], "first");
    for _ in 0..20 {
        let again = validate(&api, KEY_1, key, &token).await;
        assert_eq!(again.status, StatusCode::OK);
        assert_eq!(
            again.json, original.json,
            "the stored answer, not a recomputed one"
        );
    }
    assert_eq!(rows(&pool).await, 1);
    assert_eq!(
        count(&pool, "SELECT count(*) FROM outbox").await,
        1,
        "one journey, one event"
    );
}

#[sqlx::test]
async fn a_rejection_is_stored_and_replayed_too(pool: PgPool) {
    let (api, _) = setup(&pool).await;
    let key = Uuid::new_v4();
    let first = validate(&api, KEY_1, key, "not-a-token").await;
    let again = validate(&api, KEY_1, key, "not-a-token").await;
    assert_eq!(first.json["reason"], "invalid");
    assert_eq!(again.json, first.json);
    assert_eq!(rows(&pool).await, 1);
}

#[sqlx::test]
async fn the_same_key_with_another_token_is_a_conflict_and_changes_nothing(pool: PgPool) {
    let (api, ticket) = setup(&pool).await;
    let (other_account, _) = passenger(&pool, "other@example.com").await;
    let other = insert_ticket(&pool, other_account).await;
    let key = Uuid::new_v4();
    let accepted = validate(&api, KEY_1, key, &token_for(&ticket)).await;
    assert_eq!(accepted.json["result"], "accepted");

    let conflict = validate(&api, KEY_1, key, &token_for(&other)).await;
    assert_eq!(conflict.status, StatusCode::CONFLICT);
    assert_eq!(conflict.json["error"], "idempotency_conflict");
    assert_eq!(rows(&pool).await, 1);
    let untouched: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT first_validated_at FROM tickets WHERE id = $1")
            .bind(other.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(untouched, None, "the conflicting request changed no ticket");
    // and a conflicting garbage token is a conflict too, not a new rejection
    let garbage = validate(&api, KEY_1, key, "not-a-token").await;
    assert_eq!(garbage.status, StatusCode::CONFLICT);
    assert_eq!(rows(&pool).await, 1);
}

#[sqlx::test]
async fn two_validators_may_use_the_same_uuid_without_colliding_or_reading_each_other(
    pool: PgPool,
) {
    let (api, ticket) = setup(&pool).await;
    let (other_account, _) = passenger(&pool, "other@example.com").await;
    let other = insert_ticket(&pool, other_account).await;
    let key = Uuid::new_v4();

    let one = validate(&api, KEY_1, key, &token_for(&ticket)).await;
    let two = validate(&api, KEY_2, key, &token_for(&other)).await;
    assert_eq!(one.json["result"], "accepted");
    assert_eq!(two.json["result"], "accepted");
    assert_eq!(one.json["ticket_id"], ticket.id.to_string());
    assert_eq!(
        two.json["ticket_id"],
        other.id.to_string(),
        "its own answer, not the first validator's"
    );
    assert_eq!(two.json["bus_id"], "bus-02");
    assert_eq!(rows(&pool).await, 2);
}

#[sqlx::test]
async fn a_replay_after_the_application_state_is_rebuilt_returns_the_stored_answer(pool: PgPool) {
    let (api, ticket) = setup(&pool).await;
    let key = Uuid::new_v4();
    let token = token_for(&ticket);
    let original = validate(&api, KEY_1, key, &token).await;

    // a restarted service: a fresh state over the same database
    let restarted = Api::new(state(pool.clone()));
    let again = validate(&restarted, KEY_1, key, &token).await;
    assert_eq!(again.status, StatusCode::OK);
    assert_eq!(again.json, original.json);
    assert_eq!(rows(&pool).await, 1);
}

#[sqlx::test]
async fn a_second_scan_on_the_same_bus_soon_after_is_a_rescan_not_a_new_journey(pool: PgPool) {
    let (api, ticket) = setup(&pool).await;
    let token = token_for(&ticket);
    let first = validate(&api, KEY_1, Uuid::new_v4(), &token).await;
    assert_eq!(first.json["kind"], "first");
    let first_time: Value =
        sqlx::query_scalar("SELECT to_jsonb(first_validated_at) FROM tickets WHERE id = $1")
            .bind(ticket.id)
            .fetch_one(&pool)
            .await
            .unwrap();

    let rescan = validate(&api, KEY_1, Uuid::new_v4(), &token).await;
    assert_eq!(rescan.status, StatusCode::OK, "{}", rescan.json);
    assert_eq!(rescan.json["result"], "accepted");
    assert_eq!(rescan.json["kind"], "rescan");
    assert_eq!(
        rescan.json["validation_id"], first.json["validation_id"],
        "the validation it repeats"
    );
    assert_eq!(rescan.json["validated_at"], first.json["validated_at"]);
    assert_eq!(rescan.json["valid_until"], first.json["valid_until"]);

    let kinds: Vec<(String, Option<i64>)> =
        sqlx::query_as("SELECT kind, of_validation_id FROM validations ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        kinds,
        vec![
            ("first".to_owned(), None),
            ("rescan".to_owned(), first.json["validation_id"].as_i64())
        ]
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM outbox").await,
        1,
        "a rescan is not a journey"
    );
    let still: Value =
        sqlx::query_scalar("SELECT to_jsonb(first_validated_at) FROM tickets WHERE id = $1")
            .bind(ticket.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(still, first_time, "the window did not move");
}

#[sqlx::test]
async fn a_retry_of_a_rescan_after_the_rescan_interval_still_gets_the_first_answer(pool: PgPool) {
    let (api, ticket) = setup(&pool).await;
    let token = token_for(&ticket);
    validate(&api, KEY_1, Uuid::new_v4(), &token).await;
    let rescan_key = Uuid::new_v4();
    let rescan = validate(&api, KEY_1, rescan_key, &token).await;
    assert_eq!(rescan.json["kind"], "rescan");

    // Three minutes later the same retry must not become a transfer. Ageing the rows also moves
    // the stored time of the original validation, so the answer is compared by what it says,
    // not by the repeated timestamp.
    age_validations(&pool, 180).await;
    let retry = validate(&api, KEY_1, rescan_key, &token).await;
    assert_eq!(retry.status, StatusCode::OK);
    assert_eq!(
        retry.json["kind"], "rescan",
        "not recomputed as a transfer: {}",
        retry.json
    );
    assert_eq!(retry.json["validation_id"], rescan.json["validation_id"]);
    assert_eq!(rows(&pool).await, 2, "the retry recorded nothing");
    assert_eq!(count(&pool, "SELECT count(*) FROM outbox").await, 1);
}

#[sqlx::test]
async fn at_the_rescan_interval_a_new_key_is_an_ordinary_transfer(pool: PgPool) {
    let (api, ticket) = setup(&pool).await;
    let token = token_for(&ticket);
    validate(&api, KEY_1, Uuid::new_v4(), &token).await;

    age_validations(&pool, 119).await;
    let inside = validate(&api, KEY_1, Uuid::new_v4(), &token).await;
    assert_eq!(
        inside.json["kind"], "rescan",
        "119 s is inside the interval"
    );

    age_validations(&pool, 2).await; // now 121 s since the journey
    let outside = validate(&api, KEY_1, Uuid::new_v4(), &token).await;
    assert_eq!(outside.json["kind"], "transfer", "{}", outside.json);
    assert_eq!(
        count(&pool, "SELECT count(*) FROM outbox").await,
        2,
        "first and transfer"
    );
}

#[sqlx::test]
async fn a_rescan_shortly_after_a_journey_repeats_the_answer_although_the_window_ended(
    pool: PgPool,
) {
    // Plan decision 3. A transfer on bus-01 was accepted 80 s ago, inside the window; the
    // window ended 50 s ago. The same bus asking again is the same validation, a scan on
    // another bus is expired.
    let (api, ticket) = setup(&pool).await;
    sqlx::query(
        "UPDATE tickets SET first_validated_at = now() - interval '3650 seconds' WHERE id = $1",
    )
    .bind(ticket.id)
    .execute(&pool)
    .await
    .unwrap();
    let journey: i64 = sqlx::query_scalar(
        "INSERT INTO validations (idempotency_key, validator_id, bus_id, token_fingerprint,
                                  ticket_id, kind, outcome, occurred_at, valid_until)
         VALUES ($1, 'validator-01', 'bus-01', $2, $3, 'transfer', 'accepted',
                 now() - interval '80 seconds', now() - interval '50 seconds')
         RETURNING id",
    )
    .bind(Uuid::new_v4())
    .bind(vec![0u8; 32])
    .bind(ticket.id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let token = token_for(&ticket);
    let same_bus = validate(&api, KEY_1, Uuid::new_v4(), &token).await;
    assert_eq!(same_bus.json["result"], "accepted", "{}", same_bus.json);
    assert_eq!(same_bus.json["kind"], "rescan");
    assert_eq!(same_bus.json["validation_id"], journey);

    let other_bus = validate(&api, KEY_2, Uuid::new_v4(), &token).await;
    assert_eq!(other_bus.json["result"], "rejected");
    assert_eq!(other_bus.json["reason"], "expired");
}
