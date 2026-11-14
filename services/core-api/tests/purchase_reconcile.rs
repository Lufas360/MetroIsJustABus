//! US3 (FR-21; TP-009, 010, 011): one reconciliation pass finishes or fails the orders left
//! unfinished, never charges, and is safe to repeat and to run twice at once. Orders are
//! seeded in the state a crash would leave them in.

mod common;

use common::{count, fake_payment::FakePayment, insert_account, purchase_state};
use contracts::auth::Role;
use core_api::{
    AppState,
    purchase::{reconcile::reconcile_once, saga},
};
use sqlx::PgPool;
use uuid::Uuid;

const CARD: &str = "4242424242424242";

struct Seeded {
    state: AppState,
    fake: FakePayment,
    owner: Uuid,
}

async fn setup(pool: &PgPool) -> Seeded {
    let fake = FakePayment::start().await;
    let state = purchase_state(pool.clone(), &fake, |_| {});
    let owner = insert_account(pool, "a@example.com", Role::Passenger, "a long password").await;
    Seeded { state, fake, owner }
}

/// Inserts an order as a crash would leave it, `age_secs` old.
async fn seed(
    pool: &PgPool,
    owner: Uuid,
    state: &str,
    charge: Option<Uuid>,
    age_secs: i64,
    lease_secs: Option<i64>,
) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO orders (id, account_id, ticket_type_id, amount_cents, currency,
                             request_fingerprint, state, charge_id, created_at, updated_at, lease_until)
         VALUES ($1, $2, 'single-ride', 150, 'EUR', $3, $4, $5,
                 now() - $6::bigint * interval '1 second', now() - $6::bigint * interval '1 second',
                 now() + $7::bigint * interval '1 second')",
    )
    .bind(id)
    .bind(owner)
    .bind(common::fingerprint(owner, "single-ride", CARD))
    .bind(state)
    .bind(charge)
    .bind(age_secs)
    .bind(lease_secs.unwrap_or(-60))
    .execute(pool)
    .await
    .unwrap();
    id
}

async fn state_of(pool: &PgPool, id: Uuid) -> (String, Option<String>) {
    sqlx::query_as("SELECT state, failure_reason FROM orders WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn a_paid_order_gets_exactly_one_ticket(pool: PgPool) {
    let s = setup(&pool).await;
    let id = seed(&pool, s.owner, "paid", Some(Uuid::new_v4()), 30, None).await;

    let report = reconcile_once(&s.state).await.unwrap();

    assert_eq!(report.issued, 1);
    assert_eq!(state_of(&pool, id).await.0, "issued");
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 1);
    assert_eq!(s.fake.posts(), 0, "reconciliation never charges");
    assert_eq!(s.fake.lookups(), 0, "a paid order needs no provider lookup");
}

#[sqlx::test]
async fn a_pending_order_the_provider_approved_is_completed(pool: PgPool) {
    let s = setup(&pool).await;
    let id = seed(&pool, s.owner, "pending", None, 5, None).await;
    let charge = s.fake.record_approved(id);

    let report = reconcile_once(&s.state).await.unwrap();

    assert_eq!(report.issued, 1);
    let order = saga::load(&pool, id).await.unwrap().unwrap();
    assert_eq!(order.state, "issued");
    assert_eq!(order.charge_id, Some(charge));
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 1);
    assert_eq!(s.fake.posts(), 0);
}

#[sqlx::test]
async fn a_pending_order_the_provider_declined_fails_as_declined(pool: PgPool) {
    let s = setup(&pool).await;
    let id = seed(&pool, s.owner, "pending", None, 5, None).await;
    s.fake.record_declined(id);

    let report = reconcile_once(&s.state).await.unwrap();

    assert_eq!(report.failed, 1);
    assert_eq!(
        state_of(&pool, id).await,
        ("failed".into(), Some("card_declined".into()))
    );
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 0);
    assert_eq!(s.fake.posts(), 0);
}

#[sqlx::test]
async fn no_charge_recorded_fails_the_order_only_after_the_stuck_age(pool: PgPool) {
    let s = setup(&pool).await;
    let young = seed(&pool, s.owner, "pending", None, 10, None).await;
    let old = seed(&pool, s.owner, "pending", None, 200, None).await;

    let report = reconcile_once(&s.state).await.unwrap();

    assert_eq!(report.failed, 1);
    assert_eq!(report.left, 1);
    assert_eq!(
        state_of(&pool, young).await.0,
        "pending",
        "earlier than 2 minutes it stays pending"
    );
    assert_eq!(
        state_of(&pool, old).await,
        ("failed".into(), Some("payment_not_recorded".into()))
    );
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 0);
    assert_eq!(s.fake.posts(), 0);
}

#[sqlx::test]
async fn an_unreachable_provider_leaves_everything_unchanged(pool: PgPool) {
    let s = setup(&pool).await;
    let pending = seed(&pool, s.owner, "pending", None, 500, None).await;
    s.fake.set_down(true);

    let report = reconcile_once(&s.state).await.unwrap();

    assert_eq!(report.left, 1);
    assert_eq!(
        state_of(&pool, pending).await.0,
        "pending",
        "even an old order: unknown is not 'not recorded'"
    );
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 0);

    s.fake.set_down(false);
    s.fake.record_approved(pending);
    assert_eq!(reconcile_once(&s.state).await.unwrap().issued, 1);
}

#[sqlx::test]
async fn repeated_and_simultaneous_passes_issue_one_ticket_per_order(pool: PgPool) {
    let s = setup(&pool).await;
    let ids: Vec<Uuid> = {
        let mut ids = Vec::new();
        for _ in 0..4 {
            ids.push(seed(&pool, s.owner, "paid", Some(Uuid::new_v4()), 30, None).await);
        }
        ids
    };

    let (one, two) = tokio::join!(reconcile_once(&s.state), reconcile_once(&s.state));
    let (one, two) = (one.unwrap(), two.unwrap());
    assert_eq!(
        one.issued + two.issued,
        4,
        "every order issued exactly once across both passes"
    );
    for _ in 0..3 {
        let again = reconcile_once(&s.state).await.unwrap();
        assert_eq!(again, Default::default(), "nothing left to do");
    }

    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 4);
    for id in ids {
        assert_eq!(state_of(&pool, id).await.0, "issued");
    }
}

#[sqlx::test]
async fn an_order_with_an_unexpired_lease_is_skipped(pool: PgPool) {
    let s = setup(&pool).await;
    let id = seed(&pool, s.owner, "paid", Some(Uuid::new_v4()), 30, Some(60)).await;

    let report = reconcile_once(&s.state).await.unwrap();

    assert_eq!(
        report,
        Default::default(),
        "not even a candidate while the lease holds"
    );
    assert_eq!(state_of(&pool, id).await.0, "paid");
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 0);
}

#[sqlx::test]
async fn a_final_order_is_never_touched(pool: PgPool) {
    let s = setup(&pool).await;
    let issued = seed(&pool, s.owner, "paid", Some(Uuid::new_v4()), 30, None).await;
    reconcile_once(&s.state).await.unwrap();
    let before = saga::load(&pool, issued).await.unwrap().unwrap();

    let report = reconcile_once(&s.state).await.unwrap();

    assert_eq!(report, Default::default());
    let after = saga::load(&pool, issued).await.unwrap().unwrap();
    assert_eq!(before.updated_at, after.updated_at);
    assert_eq!(before.ticket_id, after.ticket_id);
}
