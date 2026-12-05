//! US2 (PAS-006, SC-004): a stop between the charge and the extension of the period is
//! completed once from the recorded attempt, with no second charge. The pass is seeded in
//! the state the stop leaves: an attempt row `pending` and the provider holding the charge.

mod common;

use chrono::{DateTime, Duration, TimeZone, Utc};
use common::{
    attempts, fake_payment::FakePayment, insert_account, pass_snapshot, purchase_state,
    renewal_events, seed_pass,
};
use contracts::{auth::Role, payment::CARD_APPROVED};
use core_api::{
    AppState,
    passes::{job::renew_once, period, store::attempt_key},
};
use sqlx::PgPool;
use uuid::Uuid;

struct Seeded {
    state: AppState,
    fake: FakePayment,
    ticket: Uuid,
}

fn anchor() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 5, 10, 0, 0).unwrap()
}

async fn setup(pool: &PgPool) -> Seeded {
    let fake = FakePayment::start().await;
    let state = purchase_state(pool.clone(), &fake, |_| {});
    let owner = insert_account(pool, "a@example.com", Role::Passenger, "a long password").await;
    let ticket = seed_pass(pool, owner, Some(CARD_APPROVED), anchor()).await;
    Seeded {
        state,
        fake,
        ticket,
    }
}

/// The attempt row a stop after `begin_attempt` leaves.
async fn seed_pending_attempt(pool: &PgPool, ticket: Uuid, created_at: DateTime<Utc>) -> Uuid {
    let key = attempt_key(ticket, 1, 1);
    sqlx::query(
        "INSERT INTO renewal_attempts (id, ticket_id, period_no, attempt, amount_cents, state,
                                       created_at)
         VALUES ($1, $2, 1, 1, 3000, 'pending', $3)",
    )
    .bind(key)
    .bind(ticket)
    .bind(created_at)
    .execute(pool)
    .await
    .unwrap();
    key
}

#[sqlx::test]
async fn a_stop_after_the_provider_approved_is_completed_once_from_the_recorded_charge(
    pool: PgPool,
) {
    let s = setup(&pool).await;
    let created = period::period_end(anchor(), 1) + Duration::seconds(1);
    let key = seed_pending_attempt(&pool, s.ticket, created).await;
    s.fake.record_approved(key);

    let report = renew_once(&s.state, created + Duration::seconds(30))
        .await
        .unwrap();

    assert_eq!(report.renewed, 1, "{report:?}");
    assert_eq!(s.fake.posts(), 0, "recovery never sends a second charge");
    assert_eq!(s.fake.approved_charges(), 1);
    let pass = pass_snapshot(&pool, s.ticket).await;
    assert_eq!(pass.period_no, 2);
    assert_eq!(pass.period_end, period::period_end(anchor(), 2));
    assert_eq!(
        attempts(&pool, s.ticket).await,
        vec![(1, 1, "approved".to_owned())]
    );
    assert_eq!(renewal_events(&pool).await.len(), 1);

    // A second recovery pass finds nothing to do.
    let again = renew_once(&s.state, created + Duration::seconds(60))
        .await
        .unwrap();
    assert_eq!(again, Default::default());
    assert_eq!(renewal_events(&pool).await.len(), 1);
}

#[sqlx::test]
async fn a_stop_before_the_charge_was_sent_ends_as_a_decline_without_moving_money(pool: PgPool) {
    let s = setup(&pool).await;
    let created = period::period_end(anchor(), 1) + Duration::seconds(1);
    seed_pending_attempt(&pool, s.ticket, created).await;

    // Shortly after: the provider has no charge, but the attempt is still young.
    let young = renew_once(&s.state, created + Duration::seconds(30))
        .await
        .unwrap();
    assert_eq!(young.left, 1, "{young:?}");
    assert_eq!(pass_snapshot(&pool, s.ticket).await.status, "active");

    // Past the stuck limit with no charge recorded: the attempt failed and the pass is in
    // grace, never charged twice and never charged at all here.
    let stuck = renew_once(&s.state, created + Duration::seconds(121))
        .await
        .unwrap();
    assert_eq!(stuck.retries, 1, "{stuck:?}");
    assert_eq!(s.fake.posts(), 0);
    assert_eq!(s.fake.approved_charges(), 0);
    assert_eq!(pass_snapshot(&pool, s.ticket).await.status, "grace");
    assert_eq!(
        attempts(&pool, s.ticket).await,
        vec![(1, 1, "failed".to_owned())]
    );
}

#[sqlx::test]
async fn a_failed_step_transaction_leaves_nothing_behind(pool: PgPool) {
    let s = setup(&pool).await;
    let created = period::period_end(anchor(), 1) + Duration::seconds(1);
    let key = seed_pending_attempt(&pool, s.ticket, created).await;
    s.fake.record_approved(key);
    // An outbox that refuses the event makes the step's transaction roll back as a whole.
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

    let report = renew_once(&s.state, created + Duration::seconds(30))
        .await
        .unwrap();

    assert_eq!(report.left, 1, "{report:?}");
    let pass = pass_snapshot(&pool, s.ticket).await;
    assert_eq!(pass.period_no, 1, "no period was granted");
    assert_eq!(
        attempts(&pool, s.ticket).await,
        vec![(1, 1, "pending".to_owned())]
    );
    assert!(
        renewal_events(&pool).await.is_empty(),
        "nothing was announced"
    );

    // Once the outbox works again the same attempt completes, once.
    sqlx::query("DROP TRIGGER refuse_outbox ON outbox")
        .execute(&pool)
        .await
        .unwrap();
    let retry = renew_once(&s.state, created + Duration::seconds(60))
        .await
        .unwrap();
    assert_eq!(retry.renewed, 1);
    assert_eq!(renewal_events(&pool).await.len(), 1);
}
