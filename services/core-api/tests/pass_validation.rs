//! US6 (FR-04, FR-18; PAS-012, PAS-014): a validator accepts a valid pass for any number of
//! journeys and never consumes it, rejects it as expired at the end of its period, still
//! accepts it during the grace period, and never waits on the payment provider. Validation
//! reads the server clock, so the passes are seeded relative to the real time.

mod common;

use axum::http::StatusCode;
use chrono::{DateTime, Duration, Utc};
use common::{
    Api, count, fake_payment::FakePayment, insert_ticket, linked_validator, pass_snapshot,
    passenger, purchase_state, seed_pass, token_for, validate,
};
use contracts::payment::{CARD_APPROVED, CARD_DECLINED};
use core_api::passes::job::renew_once;
use sqlx::PgPool;
use uuid::Uuid;

const KEY_1: &str = "validator-key-1";
const KEY_2: &str = "validator-key-2";
const KEY_3: &str = "validator-key-3";

struct Setup {
    api: Api,
    state: core_api::AppState,
    fake: FakePayment,
    ticket: common::Ticket,
    id: Uuid,
    account: Uuid,
}

/// A passenger with a monthly pass issued 10 days ago, and three validators on three buses.
async fn setup(pool: &PgPool, card: Option<&str>) -> Setup {
    let fake = FakePayment::start().await;
    let state = purchase_state(pool.clone(), &fake, |_| {});
    let api = Api::new(state.clone());
    let (account, _) = passenger(pool, "owner@example.com").await;
    let id = seed_pass(pool, account, card, Utc::now() - Duration::days(10)).await;
    let issued_at: i64 = sqlx::query_scalar(
        "SELECT floor(extract(epoch FROM issued_at))::bigint FROM tickets WHERE id = $1",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap();
    linked_validator(pool, "validator-01", "bus-01", KEY_1).await;
    linked_validator(pool, "validator-02", "bus-02", KEY_2).await;
    linked_validator(pool, "validator-03", "bus-03", KEY_3).await;
    Setup {
        api,
        state,
        fake,
        ticket: common::Ticket { id, issued_at },
        id,
        account,
    }
}

fn parse(value: &serde_json::Value) -> DateTime<Utc> {
    serde_json::from_value(value.clone()).unwrap()
}

#[sqlx::test]
async fn a_pass_is_accepted_on_several_buses_and_never_consumed(pool: PgPool) {
    let s = setup(&pool, Some(CARD_APPROVED)).await;
    let token = token_for(&s.ticket);
    let ends = pass_snapshot(&pool, s.id).await.valid_until.unwrap();

    let one = validate(&s.api, KEY_1, Uuid::new_v4(), &token).await;
    let two = validate(&s.api, KEY_2, Uuid::new_v4(), &token).await;
    let three = validate(&s.api, KEY_3, Uuid::new_v4(), &token).await;

    for reply in [&one, &two, &three] {
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
        assert_eq!(reply.json["result"], "accepted", "{}", reply.json);
        assert_eq!(
            parse(&reply.json["valid_until"]),
            ends,
            "the pass's own end, not a 60 minute window"
        );
    }
    assert_eq!(one.json["kind"], "first");
    assert_eq!(
        two.json["kind"], "transfer",
        "a later journey on another bus"
    );
    assert_eq!(three.json["kind"], "transfer");
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM validations WHERE kind IN ('first', 'transfer')"
        )
        .await,
        3,
        "each is a journey"
    );

    // Not used up: the same bus scanned again at once is the rescan of its journey.
    let again = validate(&s.api, KEY_2, Uuid::new_v4(), &token).await;
    assert_eq!(again.json["result"], "accepted");
    assert_eq!(again.json["kind"], "rescan");
    assert_eq!(again.json["validation_id"], two.json["validation_id"]);
}

#[sqlx::test]
async fn the_journey_event_carries_the_passs_own_end(pool: PgPool) {
    let s = setup(&pool, Some(CARD_APPROVED)).await;
    let ends = pass_snapshot(&pool, s.id).await.valid_until.unwrap();

    validate(&s.api, KEY_1, Uuid::new_v4(), &token_for(&s.ticket)).await;

    let payload: serde_json::Value =
        sqlx::query_scalar("SELECT payload FROM outbox WHERE subject = 'core.v1.ticket.validated'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(parse(&payload["data"]["valid_until"]), ends);
}

#[sqlx::test]
async fn a_pass_is_rejected_as_expired_once_its_period_has_ended(pool: PgPool) {
    let s = setup(&pool, Some(CARD_APPROVED)).await;
    let token = token_for(&s.ticket);
    let before = validate(&s.api, KEY_1, Uuid::new_v4(), &token).await;
    assert_eq!(before.json["result"], "accepted");

    sqlx::query("UPDATE tickets SET valid_until = now() - interval '1 second' WHERE id = $1")
        .bind(s.id)
        .execute(&pool)
        .await
        .unwrap();
    let after = validate(&s.api, KEY_2, Uuid::new_v4(), &token).await;

    assert_eq!(after.status, StatusCode::OK, "{}", after.json);
    assert_eq!(after.json["result"], "rejected");
    assert_eq!(after.json["reason"], "expired");
}

#[sqlx::test]
async fn a_pass_in_its_grace_period_is_still_accepted_and_then_expires(pool: PgPool) {
    let s = setup(&pool, Some(CARD_DECLINED)).await;
    let token = token_for(&s.ticket);
    // The period ended a moment ago and the renewal charge was declined: the grace period.
    sqlx::query(
        "UPDATE pass_renewals SET period_end = now() - interval '5 seconds',
                next_attempt_at = now() - interval '5 seconds'",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE tickets SET valid_until = now() - interval '5 seconds' WHERE id = $1")
        .bind(s.id)
        .execute(&pool)
        .await
        .unwrap();
    let expired = validate(&s.api, KEY_1, Uuid::new_v4(), &token).await;
    assert_eq!(
        expired.json["reason"], "expired",
        "no grace before the charge was declined"
    );

    let now = Utc::now();
    let report = renew_once(&s.state, now).await.unwrap();
    assert_eq!(report.retries, 1, "{report:?}");
    let pass = pass_snapshot(&pool, s.id).await;
    assert_eq!(pass.status, "grace");

    let during = validate(&s.api, KEY_2, Uuid::new_v4(), &token).await;
    assert_eq!(during.json["result"], "accepted", "{}", during.json);
    assert_eq!(
        parse(&during.json["valid_until"]),
        pass.grace_ends_at.unwrap()
    );

    // At the grace end the pass stops being valid.
    sqlx::query("UPDATE tickets SET valid_until = now() - interval '1 second' WHERE id = $1")
        .bind(s.id)
        .execute(&pool)
        .await
        .unwrap();
    let after = validate(&s.api, KEY_3, Uuid::new_v4(), &token).await;
    assert_eq!(after.json["reason"], "expired");
}

#[sqlx::test]
async fn validation_does_not_wait_on_the_payment_provider(pool: PgPool) {
    let s = setup(&pool, Some(CARD_DECLINED)).await;
    let token = token_for(&s.ticket);
    sqlx::query(
        "UPDATE pass_renewals SET period_end = now() - interval '5 seconds',
                next_attempt_at = now() - interval '5 seconds'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let failed_at = Utc::now();
    renew_once(&s.state, failed_at).await.unwrap();
    assert_eq!(pass_snapshot(&pool, s.id).await.status, "grace");
    // Retry 2 is charged while the provider is down: its outcome stays pending.
    s.fake.set_down(true);
    renew_once(&s.state, failed_at + Duration::hours(24))
        .await
        .unwrap();
    let pending: i64 = count(
        &pool,
        "SELECT count(*) FROM renewal_attempts WHERE state = 'pending'",
    )
    .await;
    assert_eq!(pending, 1);
    let lookups = s.fake.lookups();

    let started = std::time::Instant::now();
    let reply = validate(&s.api, KEY_1, Uuid::new_v4(), &token).await;

    assert_eq!(reply.json["result"], "accepted", "{}", reply.json);
    assert!(
        started.elapsed() < std::time::Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(s.fake.lookups(), lookups, "validation made no payment call");
}

#[sqlx::test]
async fn a_single_ride_keeps_its_sixty_minute_window(pool: PgPool) {
    let s = setup(&pool, Some(CARD_APPROVED)).await;
    let ride = insert_ticket(&pool, s.account).await;

    let reply = validate(&s.api, KEY_1, Uuid::new_v4(), &token_for(&ride)).await;

    assert_eq!(reply.json["result"], "accepted");
    assert_eq!(
        parse(&reply.json["valid_until"]) - parse(&reply.json["validated_at"]),
        Duration::minutes(60)
    );
}
