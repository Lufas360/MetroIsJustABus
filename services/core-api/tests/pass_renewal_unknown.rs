//! US2 and US3 (PAS-006, PAS-007, PAS-014, PAS-018; research R9): an unknown payment outcome
//! (timeout, lost response, provider down) grants nothing and is resolved later by looking
//! the charge up by its key. A pending attempt blocks the next one; an outcome still unknown
//! when the grace period ends expires the pass, and an approval found after that is only
//! recorded.

mod common;

use chrono::{DateTime, Duration, TimeZone, Utc};
use common::{
    attempts, fake_payment::FakePayment, insert_account, pass_snapshot, purchase_state,
    renewal_events, seed_pass,
};
use contracts::{
    auth::Role,
    payment::{CARD_APPROVED, CARD_DECLINED, CARD_RESPONSE_LOST, CARD_TIMEOUT},
};
use core_api::{
    AppState,
    passes::{job::renew_once, period, store::attempt_key},
};
use sqlx::PgPool;
use uuid::Uuid;

struct Seeded {
    state: AppState,
    fake: FakePayment,
    owner: Uuid,
}

fn anchor() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 5, 10, 0, 0).unwrap()
}

fn first_end() -> DateTime<Utc> {
    period::period_end(anchor(), 1)
}

async fn setup(pool: &PgPool) -> Seeded {
    let fake = FakePayment::start().await;
    let state = purchase_state(pool.clone(), &fake, |_| {});
    let owner = insert_account(pool, "a@example.com", Role::Passenger, "a long password").await;
    Seeded { state, fake, owner }
}

#[sqlx::test]
async fn a_timeout_grants_nothing_never_charges_twice_and_ends_as_a_decline(pool: PgPool) {
    let s = setup(&pool).await;
    let ticket = seed_pass(&pool, s.owner, Some(CARD_TIMEOUT), anchor()).await;
    let t1 = first_end() + Duration::seconds(1);

    let first = renew_once(&s.state, t1).await.unwrap();
    assert_eq!(first.left, 1, "{first:?}");
    assert_eq!(s.fake.posts(), 1);
    let pass = pass_snapshot(&pool, ticket).await;
    assert_eq!(pass.status, "active", "nothing is granted or failed yet");
    assert_eq!(pass.period_no, 1);
    assert_eq!(
        attempts(&pool, ticket).await,
        vec![(1, 1, "pending".to_owned())]
    );
    assert!(renewal_events(&pool).await.is_empty());

    // The pending attempt blocks a new one: the next run looks it up, not charges.
    let second = renew_once(&s.state, t1 + Duration::seconds(30))
        .await
        .unwrap();
    assert_eq!(second.left, 1, "{second:?}");
    assert_eq!(s.fake.posts(), 1, "no second charge request");
    assert_eq!(s.fake.lookups(), 1);

    // Still no charge recorded after the stuck limit: the attempt failed, the pass is in grace.
    let third = renew_once(&s.state, t1 + Duration::seconds(121))
        .await
        .unwrap();
    assert_eq!(third.retries, 1, "{third:?}");
    assert_eq!(s.fake.posts(), 1);
    assert_eq!(s.fake.approved_charges(), 0);
    assert_eq!(pass_snapshot(&pool, ticket).await.status, "grace");
    assert_eq!(
        attempts(&pool, ticket).await,
        vec![(1, 1, "failed".to_owned())]
    );
    assert_eq!(renewal_events(&pool).await.len(), 1);
}

#[sqlx::test]
async fn a_lost_response_is_completed_once_from_the_recorded_approval(pool: PgPool) {
    let s = setup(&pool).await;
    let ticket = seed_pass(&pool, s.owner, Some(CARD_RESPONSE_LOST), anchor()).await;
    let t1 = first_end() + Duration::seconds(1);

    let first = renew_once(&s.state, t1).await.unwrap();
    assert_eq!(first.left, 1, "the outcome is not known yet: {first:?}");
    assert_eq!(pass_snapshot(&pool, ticket).await.period_no, 1);

    let second = renew_once(&s.state, t1 + Duration::seconds(30))
        .await
        .unwrap();

    assert_eq!(second.renewed, 1, "{second:?}");
    assert_eq!(s.fake.approved_charges(), 1);
    assert_eq!(s.fake.posts(), 1, "one request in all");
    let pass = pass_snapshot(&pool, ticket).await;
    assert_eq!(pass.period_no, 2);
    assert_eq!(pass.period_end, period::period_end(anchor(), 2));
    assert_eq!(
        attempts(&pool, ticket).await,
        vec![(1, 1, "approved".to_owned())]
    );
    assert_eq!(renewal_events(&pool).await.len(), 1);
}

#[sqlx::test]
async fn a_provider_outage_grants_nothing_and_charges_nothing(pool: PgPool) {
    let s = setup(&pool).await;
    let ticket = seed_pass(&pool, s.owner, Some(CARD_APPROVED), anchor()).await;
    s.fake.set_down(true);
    let t1 = first_end() + Duration::seconds(1);

    let first = renew_once(&s.state, t1).await.unwrap();
    assert_eq!(first.left, 1, "{first:?}");
    let during = renew_once(&s.state, t1 + Duration::seconds(30))
        .await
        .unwrap();
    assert_eq!(during.left, 1, "{during:?}");

    let pass = pass_snapshot(&pool, ticket).await;
    assert_eq!(pass.status, "active");
    assert_eq!(
        pass.period_no, 1,
        "nothing granted while the provider is down"
    );
    assert_eq!(s.fake.approved_charges(), 0);
    assert!(renewal_events(&pool).await.is_empty());
    assert_eq!(
        attempts(&pool, ticket).await,
        vec![(1, 1, "pending".to_owned())]
    );

    // The provider is back with an approval recorded under the key: it completes once.
    s.fake.set_down(false);
    s.fake.record_approved(attempt_key(ticket, 1, 1));
    let after = renew_once(&s.state, t1 + Duration::seconds(60))
        .await
        .unwrap();
    assert_eq!(after.renewed, 1, "{after:?}");
    assert_eq!(pass_snapshot(&pool, ticket).await.period_no, 2);
}

#[sqlx::test]
async fn cancelling_while_a_charge_is_unresolved_still_grants_the_paid_period(pool: PgPool) {
    let s = setup(&pool).await;
    let ticket = seed_pass(&pool, s.owner, Some(CARD_RESPONSE_LOST), anchor()).await;
    let t1 = first_end() + Duration::seconds(1);
    renew_once(&s.state, t1).await.unwrap();
    // The passenger cancels while the outcome is unknown (what the cancel route stores).
    sqlx::query(
        "UPDATE pass_renewals SET renewal_enabled = false, card_number = NULL,
                next_attempt_at = period_end",
    )
    .execute(&pool)
    .await
    .unwrap();

    let run = renew_once(&s.state, t1 + Duration::seconds(30))
        .await
        .unwrap();

    assert_eq!(
        run.renewed, 1,
        "they paid, so the period is granted: {run:?}"
    );
    let pass = pass_snapshot(&pool, ticket).await;
    assert_eq!(pass.period_no, 2);
    assert!(!pass.renewal_enabled, "and renewal stays off");
    assert_eq!(pass.card, None);
    assert_eq!(s.fake.approved_charges(), 1);

    // Nothing is charged again: at the end of the paid period the pass simply expires.
    let end_two = period::period_end(anchor(), 2);
    let end = renew_once(&s.state, end_two).await.unwrap();
    assert_eq!(end.expired, 1, "{end:?}");
    assert_eq!(s.fake.posts(), 1, "no further charge request");
    assert_eq!(s.fake.approved_charges(), 1);
}

#[sqlx::test]
async fn an_outcome_unknown_at_the_grace_end_expires_the_pass_and_a_late_approval_extends_nothing(
    pool: PgPool,
) {
    let s = setup(&pool).await;
    let ticket = seed_pass(&pool, s.owner, Some(CARD_DECLINED), anchor()).await;
    let failed_at = first_end() + Duration::seconds(3);
    renew_once(&s.state, failed_at).await.unwrap();
    let grace_end = failed_at + Duration::hours(72);

    // Retry 2 is charged while the provider is down: its outcome stays unknown.
    s.fake.set_down(true);
    let retry_at = failed_at + Duration::hours(24);
    renew_once(&s.state, retry_at).await.unwrap();
    assert_eq!(
        attempts(&pool, ticket).await,
        vec![(1, 1, "declined".to_owned()), (1, 2, "pending".to_owned())]
    );
    // A pending attempt blocks retries 3 and 4.
    renew_once(&s.state, failed_at + Duration::hours(48))
        .await
        .unwrap();
    renew_once(&s.state, failed_at + Duration::hours(71))
        .await
        .unwrap();
    assert_eq!(
        attempts(&pool, ticket).await.len(),
        2,
        "no further attempt while unknown"
    );

    // The grace period ends with the outcome still unknown: the pass expires.
    let end = renew_once(&s.state, grace_end).await.unwrap();
    assert_eq!(end.expired, 1, "{end:?}");
    let pass = pass_snapshot(&pool, ticket).await;
    assert_eq!(pass.status, "expired");
    assert_eq!(pass.valid_until, Some(grace_end));
    let before_events = renewal_events(&pool).await;
    assert_eq!(before_events.len(), 2, "retry_scheduled and expired");

    // The provider comes back and reports that the charge had been approved after all.
    s.fake.set_down(false);
    s.fake.record_approved(attempt_key(ticket, 1, 2));
    let late = renew_once(&s.state, grace_end + Duration::hours(1))
        .await
        .unwrap();

    assert_eq!(late.late, 1, "{late:?}");
    let pass = pass_snapshot(&pool, ticket).await;
    assert_eq!(
        pass.status, "expired",
        "an approval after expiry never extends the pass"
    );
    assert_eq!(pass.period_no, 1);
    assert_eq!(pass.valid_until, Some(grace_end));
    assert_eq!(
        attempts(&pool, ticket).await,
        vec![
            (1, 1, "declined".to_owned()),
            (1, 2, "late_approved".to_owned())
        ]
    );
    assert_eq!(
        renewal_events(&pool).await.len(),
        2,
        "no event for a late approval"
    );
    let again = renew_once(&s.state, grace_end + Duration::hours(2))
        .await
        .unwrap();
    assert_eq!(again, Default::default());
}
