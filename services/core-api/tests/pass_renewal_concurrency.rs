//! US2 (PAS-010, SC-002): the renewal job is safe to run repeatedly and by several instances
//! at once: at most one charge, one new period and one event per attempt.

mod common;

use chrono::{DateTime, Duration, TimeZone, Utc};
use common::{
    attempts, fake_payment::FakePayment, insert_account, pass_snapshot, purchase_state,
    renewal_events, seed_pass,
};
use contracts::{
    auth::Role,
    payment::{CARD_APPROVED, CARD_DECLINED},
};
use core_api::passes::{job::renew_once, period};
use futures::future::join_all;
use sqlx::PgPool;

fn anchor() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 5, 10, 0, 0).unwrap()
}

#[sqlx::test]
async fn twenty_concurrent_runs_from_two_instances_renew_a_period_once(pool: PgPool) {
    let fake = FakePayment::start().await;
    // Two instances of the service share the database and the provider.
    let one = purchase_state(pool.clone(), &fake, |_| {});
    let two = purchase_state(pool.clone(), &fake, |_| {});
    let owner = insert_account(&pool, "a@example.com", Role::Passenger, "a long password").await;
    let ticket = seed_pass(&pool, owner, Some(CARD_APPROVED), anchor()).await;
    let now = period::period_end(anchor(), 1) + Duration::seconds(2);

    let runs = (0..20).map(|i| {
        let state = if i % 2 == 0 { one.clone() } else { two.clone() };
        async move { renew_once(&state, now).await.unwrap() }
    });
    let reports = join_all(runs).await;

    let renewed: usize = reports.iter().map(|r| r.renewed).sum();
    assert_eq!(renewed, 1, "exactly one run decided the step: {reports:?}");
    assert_eq!(fake.approved_charges(), 1, "one charge");
    assert_eq!(fake.posts(), 1, "one charge request reached the provider");
    let pass = pass_snapshot(&pool, ticket).await;
    assert_eq!(pass.period_no, 2, "one new period");
    assert_eq!(
        attempts(&pool, ticket).await,
        vec![(1, 1, "approved".to_owned())]
    );
    assert_eq!(renewal_events(&pool).await.len(), 1, "one event");
}

#[sqlx::test]
async fn twenty_repeated_runs_for_one_period_charge_once(pool: PgPool) {
    let fake = FakePayment::start().await;
    let state = purchase_state(pool.clone(), &fake, |_| {});
    let owner = insert_account(&pool, "a@example.com", Role::Passenger, "a long password").await;
    let ticket = seed_pass(&pool, owner, Some(CARD_APPROVED), anchor()).await;
    let now = period::period_end(anchor(), 1);

    for _ in 0..20 {
        renew_once(&state, now).await.unwrap();
    }

    assert_eq!(fake.approved_charges(), 1);
    assert_eq!(pass_snapshot(&pool, ticket).await.period_no, 2);
    assert_eq!(renewal_events(&pool).await.len(), 1);
}

#[sqlx::test]
async fn concurrent_runs_decide_one_decline_and_announce_it_once(pool: PgPool) {
    let fake = FakePayment::start().await;
    let one = purchase_state(pool.clone(), &fake, |_| {});
    let two = purchase_state(pool.clone(), &fake, |_| {});
    let owner = insert_account(&pool, "a@example.com", Role::Passenger, "a long password").await;
    let ticket = seed_pass(&pool, owner, Some(CARD_DECLINED), anchor()).await;
    let now = period::period_end(anchor(), 1) + Duration::seconds(2);

    let runs = (0..20).map(|i| {
        let state = if i % 2 == 0 { one.clone() } else { two.clone() };
        async move { renew_once(&state, now).await.unwrap() }
    });
    let reports = join_all(runs).await;

    let retries: usize = reports.iter().map(|r| r.retries).sum();
    assert_eq!(retries, 1, "{reports:?}");
    assert_eq!(fake.declined_charges(), 1, "one charge attempt");
    assert_eq!(attempts(&pool, ticket).await.len(), 1);
    assert_eq!(
        renewal_events(&pool).await.len(),
        1,
        "one retry_scheduled event"
    );
}

#[sqlx::test]
async fn a_held_lease_makes_other_instances_skip_the_pass(pool: PgPool) {
    let fake = FakePayment::start().await;
    let state = purchase_state(pool.clone(), &fake, |_| {});
    let owner = insert_account(&pool, "a@example.com", Role::Passenger, "a long password").await;
    let ticket = seed_pass(&pool, owner, Some(CARD_APPROVED), anchor()).await;
    sqlx::query("UPDATE pass_renewals SET lease_until = now() + interval '1 minute'")
        .execute(&pool)
        .await
        .unwrap();

    let report = renew_once(&state, period::period_end(anchor(), 1))
        .await
        .unwrap();

    assert_eq!(report.busy, 1, "{report:?}");
    assert_eq!(fake.posts(), 0);
    assert_eq!(pass_snapshot(&pool, ticket).await.period_no, 1);
}
