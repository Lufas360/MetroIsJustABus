//! US5 (FR-34, FR-35, NFR-09, NFR-10; PAS-009, PAS-014, SC-006): every decided renewal step is
//! exactly one `core.v1.pass.renewal` event with a deterministic id, recorded in the same
//! transaction as the change it announces. The outbox is only a table here, so these tests run
//! with no NATS server: renewal never needs the stream. Publishing after a stream outage is
//! checked by the Compose scenario, not here.

mod common;

use axum::http::StatusCode;
use chrono::{DateTime, Duration, TimeZone, Utc};
use common::{
    Api, attempts, count, fake_payment::FakePayment, insert_account, pass_snapshot, passenger,
    purchase_state, renewal_events, seed_pass,
};
use contracts::{
    Envelope,
    auth::Role,
    core_events::{PassRenewal, RenewalOutcome, pass_event_id},
    payment::{CARD_APPROVED, CARD_DECLINED, CARD_RESPONSE_LOST, CARD_TIMEOUT},
};
use core_api::passes::{
    job::renew_once,
    period,
    store::{self, Applied, attempt_key},
};
use sqlx::PgPool;
use uuid::Uuid;

fn anchor() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 5, 10, 0, 0).unwrap()
}

fn first_end() -> DateTime<Utc> {
    period::period_end(anchor(), 1)
}

async fn state_with_owner(pool: &PgPool) -> (core_api::AppState, FakePayment, Uuid) {
    let fake = FakePayment::start().await;
    let state = purchase_state(pool.clone(), &fake, |_| {});
    let owner = insert_account(pool, "a@example.com", Role::Passenger, "a long password").await;
    (state, fake, owner)
}

#[sqlx::test]
async fn each_outcome_is_one_unpublished_envelope_with_a_deterministic_id(pool: PgPool) {
    let (state, _, owner) = state_with_owner(&pool).await;
    let ticket = seed_pass(&pool, owner, Some(CARD_DECLINED), anchor()).await;
    let failed_at = first_end() + Duration::seconds(3);
    renew_once(&state, failed_at).await.unwrap();
    sqlx::query("UPDATE pass_renewals SET card_number = $1")
        .bind(CARD_APPROVED)
        .execute(&pool)
        .await
        .unwrap();
    renew_once(&state, failed_at + Duration::hours(24))
        .await
        .unwrap();
    // The new period ends; renewal is switched off and the pass expires.
    sqlx::query("UPDATE pass_renewals SET renewal_enabled = false, card_number = NULL")
        .execute(&pool)
        .await
        .unwrap();
    renew_once(&state, period::period_end(anchor(), 2))
        .await
        .unwrap();

    let rows: Vec<(Uuid, String, serde_json::Value, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT id, subject, payload, published_at FROM outbox
         WHERE subject = 'core.v1.pass.renewal' ORDER BY created_at, id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 3, "retry_scheduled, renewed, expired: one each");
    let expected = [
        (RenewalOutcome::RetryScheduled, 1u8, 1u32, true),
        (RenewalOutcome::Renewed, 2, 1, false),
        (RenewalOutcome::Expired, 0, 2, false),
    ];
    for ((id, subject, payload, published), (outcome, attempt, period_no, has_next)) in
        rows.into_iter().zip(expected)
    {
        assert_eq!(subject, "core.v1.pass.renewal");
        assert!(published.is_none(), "published later by the relay");
        let envelope: Envelope<PassRenewal> = serde_json::from_value(payload.clone()).unwrap();
        assert_eq!(envelope.event_id, id);
        assert_eq!(
            envelope.event_id,
            pass_event_id(ticket, period_no, attempt, outcome)
        );
        assert_eq!(envelope.event_type, "core.pass_renewal");
        assert_eq!(envelope.schema_version, 1);
        assert_eq!(envelope.data.ticket_id, ticket);
        assert_eq!(envelope.data.account_id, owner);
        assert_eq!(envelope.data.outcome, outcome);
        assert_eq!(envelope.data.attempt, attempt);
        assert_eq!(
            envelope.data.next_attempt_at.is_some(),
            has_next,
            "{payload}"
        );
        // Only the documented keys: ids and numbers, no personal or card data.
        let keys: std::collections::BTreeSet<&str> = payload["data"]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        let mut documented = vec!["ticket_id", "account_id", "attempt", "outcome"];
        if has_next {
            documented.push("next_attempt_at");
        }
        assert_eq!(keys, documented.into_iter().collect(), "{payload}");
    }
}

#[sqlx::test]
async fn a_step_that_cannot_announce_changes_nothing_and_publishes_nothing(pool: PgPool) {
    let (state, _, owner) = state_with_owner(&pool).await;
    let ticket = seed_pass(&pool, owner, Some(CARD_DECLINED), anchor()).await;
    sqlx::query(
        "CREATE FUNCTION refuse_outbox() RETURNS trigger LANGUAGE plpgsql AS
         $$ BEGIN RAISE EXCEPTION 'outbox unavailable'; END $$",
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
    let before = pass_snapshot(&pool, ticket).await;

    let report = renew_once(&state, first_end() + Duration::seconds(3))
        .await
        .unwrap();

    assert_eq!(report.left, 1, "{report:?}");
    assert_eq!(
        pass_snapshot(&pool, ticket).await,
        before,
        "the decline was rolled back"
    );
    assert_eq!(
        attempts(&pool, ticket).await,
        vec![(1, 1, "pending".to_owned())]
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM outbox").await,
        0,
        "nothing published"
    );
}

#[sqlx::test]
async fn applying_a_decided_step_twice_announces_it_once(pool: PgPool) {
    let (_, _, owner) = state_with_owner(&pool).await;
    let ticket = seed_pass(&pool, owner, Some(CARD_APPROVED), anchor()).await;
    sqlx::query(
        "INSERT INTO renewal_attempts (id, ticket_id, period_no, attempt, amount_cents, state,
                                       created_at)
         VALUES ($1, $2, 1, 1, 3000, 'pending', $3)",
    )
    .bind(attempt_key(ticket, 1, 1))
    .bind(ticket)
    .bind(first_end())
    .execute(&pool)
    .await
    .unwrap();
    let attempt = store::pending_attempt(&pool, ticket)
        .await
        .unwrap()
        .unwrap();
    let charge = Uuid::new_v4();
    let now = first_end() + Duration::seconds(5);

    let first = store::complete_approved(&pool, &attempt, charge, now)
        .await
        .unwrap();
    let second = store::complete_approved(&pool, &attempt, charge, now)
        .await
        .unwrap();

    assert_eq!(first, Applied::Done);
    assert_eq!(second, Applied::Stale, "another actor decided it first");
    assert_eq!(renewal_events(&pool).await.len(), 1);
    assert_eq!(
        pass_snapshot(&pool, ticket).await.period_no,
        2,
        "one new period"
    );
}

#[sqlx::test]
async fn an_unknown_outcome_and_a_cancellation_announce_nothing(pool: PgPool) {
    // A late approval announces nothing either: pass_renewal_unknown.rs checks it.
    let (state, _, owner) = state_with_owner(&pool).await;
    let api = Api::new(state.clone());
    let (passenger_id, token) = passenger(&pool, "p@example.com").await;
    seed_pass(&pool, owner, Some(CARD_TIMEOUT), anchor()).await;
    let lost = seed_pass(&pool, passenger_id, Some(CARD_RESPONSE_LOST), anchor()).await;

    // Both charges are left with an unknown outcome: no event.
    renew_once(&state, first_end() + Duration::seconds(1))
        .await
        .unwrap();
    assert!(
        renewal_events(&pool).await.is_empty(),
        "an unknown outcome is not an event"
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM renewal_attempts WHERE state = 'pending'"
        )
        .await,
        2
    );

    // Cancelling is not an event either.
    let reply = api
        .call(
            "DELETE",
            &format!("/api/v1/tickets/{lost}/renewal"),
            &[("authorization", &token)],
            None,
        )
        .await;
    assert_eq!(reply.status, StatusCode::NO_CONTENT);
    assert!(
        renewal_events(&pool).await.is_empty(),
        "cancelling is not an event"
    );
}

#[sqlx::test]
async fn renewal_runs_with_no_stream_and_leaves_its_events_for_the_relay(pool: PgPool) {
    let (state, _, owner) = state_with_owner(&pool).await;
    let ticket = seed_pass(&pool, owner, Some(CARD_APPROVED), anchor()).await;

    // No NATS server exists in this test: the relay is not running.
    let report = renew_once(&state, first_end()).await.unwrap();

    assert_eq!(report.renewed, 1, "{report:?}");
    assert_eq!(pass_snapshot(&pool, ticket).await.period_no, 2);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM outbox WHERE subject = 'core.v1.pass.renewal' AND published_at IS NULL"
        )
        .await,
        1,
        "waiting for the relay, to be published once the stream is back"
    );
}
