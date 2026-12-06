//! US2 (PAS-016; research R8): a renewal is only started within 24 hours after a period
//! ended. After a longer outage of the job the pass expires and is never charged for a period
//! that long passed.

mod common;

use chrono::{DateTime, Duration, TimeZone, Utc};
use common::{
    fake_payment::FakePayment, insert_account, pass_snapshot, purchase_state, renewal_events,
    seed_pass,
};
use contracts::{auth::Role, payment::CARD_APPROVED};
use core_api::passes::{job::renew_once, period};
use sqlx::PgPool;

fn anchor() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 5, 10, 0, 0).unwrap()
}

fn first_end() -> DateTime<Utc> {
    period::period_end(anchor(), 1)
}

#[sqlx::test]
async fn a_charge_exactly_24_hours_after_the_period_end_is_not_made(pool: PgPool) {
    let fake = FakePayment::start().await;
    let state = purchase_state(pool.clone(), &fake, |_| {});
    let owner = insert_account(&pool, "a@example.com", Role::Passenger, "a long password").await;
    let ticket = seed_pass(&pool, owner, Some(CARD_APPROVED), anchor()).await;

    let report = renew_once(&state, first_end() + Duration::hours(24))
        .await
        .unwrap();

    assert_eq!(report.expired, 1, "{report:?}");
    assert_eq!(
        fake.posts(),
        0,
        "never charged for a period that long passed"
    );
    let pass = pass_snapshot(&pool, ticket).await;
    assert_eq!(pass.status, "expired");
    assert_eq!(pass.card, None);
    assert_eq!(renewal_events(&pool).await.len(), 1);
}

#[sqlx::test]
async fn a_charge_one_second_inside_the_window_is_made(pool: PgPool) {
    let fake = FakePayment::start().await;
    let state = purchase_state(pool.clone(), &fake, |_| {});
    let owner = insert_account(&pool, "a@example.com", Role::Passenger, "a long password").await;
    let ticket = seed_pass(&pool, owner, Some(CARD_APPROVED), anchor()).await;

    let report = renew_once(
        &state,
        first_end() + Duration::hours(24) - Duration::seconds(1),
    )
    .await
    .unwrap();

    assert_eq!(report.renewed, 1, "{report:?}");
    assert_eq!(fake.approved_charges(), 1);
    assert_eq!(pass_snapshot(&pool, ticket).await.period_no, 2);
}

#[sqlx::test]
async fn a_job_that_was_down_for_ten_days_expires_the_pass_without_a_charge(pool: PgPool) {
    let fake = FakePayment::start().await;
    let state = purchase_state(pool.clone(), &fake, |_| {});
    let owner = insert_account(&pool, "a@example.com", Role::Passenger, "a long password").await;
    let ticket = seed_pass(&pool, owner, Some(CARD_APPROVED), anchor()).await;

    let report = renew_once(&state, first_end() + Duration::days(10))
        .await
        .unwrap();

    assert_eq!(report.expired, 1, "{report:?}");
    assert_eq!(fake.posts(), 0);
    assert_eq!(
        pass_snapshot(&pool, ticket).await.period_no,
        1,
        "no period was granted"
    );
    let events = renewal_events(&pool).await;
    assert_eq!(events[0]["data"]["outcome"], "expired");
    assert_eq!(events[0]["data"]["attempt"], 0, "no attempt was made");
}

#[sqlx::test]
async fn a_second_period_is_also_charged_only_inside_its_window(pool: PgPool) {
    let fake = FakePayment::start().await;
    let state = purchase_state(pool.clone(), &fake, |_| {});
    let owner = insert_account(&pool, "a@example.com", Role::Passenger, "a long password").await;
    let ticket = seed_pass(&pool, owner, Some(CARD_APPROVED), anchor()).await;
    renew_once(&state, first_end()).await.unwrap();
    let second_end = period::period_end(anchor(), 2);

    let report = renew_once(&state, second_end + Duration::days(3))
        .await
        .unwrap();

    assert_eq!(report.expired, 1, "{report:?}");
    assert_eq!(
        fake.approved_charges(),
        1,
        "only the first renewal was charged"
    );
    assert_eq!(pass_snapshot(&pool, ticket).await.period_no, 2);
}
