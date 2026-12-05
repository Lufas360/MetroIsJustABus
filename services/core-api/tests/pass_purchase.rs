//! US1 (FR-18, FR-19, FR-21; PAS-001..004, PAS-017): a passenger buys a 3-day or a monthly pass
//! through the 006 saga. The pass gets its validity at issue, a monthly pass gets its renewal
//! row and keeps its card only for renewal. The provider is the fake from
//! `common::fake_payment`, reached through the real HTTP client.

mod common;

use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use common::{
    Api, bearer, buy, count, fake_payment::FakePayment, insert_account, passenger, purchase_state,
};
use contracts::{
    auth::Role,
    payment::{CARD_APPROVED, CARD_DECLINED, CARD_RESPONSE_LOST, CARD_TIMEOUT},
};
use core_api::{passes::period, purchase::reconcile::reconcile_once};
use sqlx::PgPool;
use uuid::Uuid;

async fn setup(pool: &PgPool) -> (Api, FakePayment) {
    let fake = FakePayment::start().await;
    let api = Api::new(purchase_state(pool.clone(), &fake, |_| {}));
    (api, fake)
}

#[derive(sqlx::FromRow)]
struct RenewalRow {
    ticket_id: Uuid,
    account_id: Uuid,
    anchor_at: DateTime<Utc>,
    period_no: i32,
    period_end: DateTime<Utc>,
    status: String,
    renewal_enabled: bool,
    card_number: Option<String>,
    attempt: i32,
    next_attempt_at: DateTime<Utc>,
}

async fn ticket_times(pool: &PgPool) -> (Uuid, DateTime<Utc>, Option<DateTime<Utc>>) {
    sqlx::query_as("SELECT id, issued_at, valid_until FROM tickets")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn an_approved_3_day_pass_is_valid_for_72_hours_and_has_no_renewal(pool: PgPool) {
    let (api, fake) = setup(&pool).await;
    let (account, token) = passenger(&pool, "a@example.com").await;

    let reply = buy(&api, &token, Uuid::new_v4(), "3-day-pass", CARD_APPROVED).await;

    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.json);
    assert_eq!(reply.json["amount_cents"], 600);
    assert_eq!(fake.approved_charges(), 1);
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 1);
    let (_, issued_at, valid_until) = ticket_times(&pool).await;
    assert_eq!(valid_until, Some(period::three_day_end(issued_at)));
    assert_eq!(count(&pool, "SELECT count(*) FROM pass_renewals").await, 0);
    let owner: Uuid = sqlx::query_scalar("SELECT account_id FROM tickets")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(owner, account);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM orders WHERE renewal_card IS NOT NULL"
        )
        .await,
        0
    );
}

#[sqlx::test]
async fn an_approved_monthly_pass_has_one_renewal_row_and_keeps_the_card_only_there(pool: PgPool) {
    let (api, fake) = setup(&pool).await;
    let (account, token) = passenger(&pool, "a@example.com").await;

    let reply = buy(&api, &token, Uuid::new_v4(), "monthly-pass", CARD_APPROVED).await;

    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.json);
    assert_eq!(reply.json["amount_cents"], 3000);
    assert_eq!(fake.approved_charges(), 1);
    let (ticket_id, issued_at, valid_until) = ticket_times(&pool).await;
    let end = period::period_end(issued_at, 1);
    assert_eq!(valid_until, Some(end));
    assert_eq!(count(&pool, "SELECT count(*) FROM pass_renewals").await, 1);
    let row = sqlx::query_as::<_, RenewalRow>(
        "SELECT ticket_id, account_id, anchor_at, period_no, period_end, status,
                renewal_enabled, card_number, attempt, next_attempt_at
         FROM pass_renewals",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row.ticket_id, ticket_id);
    assert_eq!(row.account_id, account);
    assert_eq!(row.anchor_at, issued_at);
    assert_eq!(row.period_no, 1);
    assert_eq!(row.period_end, end);
    assert_eq!(row.status, "active");
    assert!(row.renewal_enabled, "renewal starts on");
    assert_eq!(row.card_number.as_deref(), Some(CARD_APPROVED));
    assert_eq!(row.attempt, 0);
    assert_eq!(
        row.next_attempt_at, end,
        "the first charge is due at the period end"
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM orders WHERE renewal_card IS NOT NULL"
        )
        .await,
        0,
        "the order gives the card up when the ticket is issued"
    );
}

#[sqlx::test]
async fn a_declined_monthly_purchase_stores_no_ticket_no_charge_and_no_card(pool: PgPool) {
    let (api, fake) = setup(&pool).await;
    let (_, token) = passenger(&pool, "a@example.com").await;

    let reply = buy(&api, &token, Uuid::new_v4(), "monthly-pass", CARD_DECLINED).await;

    assert_eq!(reply.status, StatusCode::PAYMENT_REQUIRED, "{}", reply.json);
    assert_eq!(reply.json["failure_reason"], "card_declined");
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 0);
    assert_eq!(count(&pool, "SELECT count(*) FROM pass_renewals").await, 0);
    assert_eq!(fake.approved_charges(), 0);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM orders WHERE renewal_card IS NOT NULL"
        )
        .await,
        0
    );
}

#[sqlx::test]
async fn a_card_is_never_stored_for_a_3_day_pass_or_a_single_ride(pool: PgPool) {
    let (api, _) = setup(&pool).await;
    let (_, token) = passenger(&pool, "a@example.com").await;
    // Open orders keep a card only when they are monthly: use the timeout card so the
    // orders stay pending.
    for type_id in ["3-day-pass", "single-ride", "monthly-pass"] {
        let reply = buy(&api, &token, Uuid::new_v4(), type_id, CARD_TIMEOUT).await;
        assert_eq!(
            reply.status,
            StatusCode::ACCEPTED,
            "{type_id}: {}",
            reply.json
        );
    }
    let kept: Vec<String> =
        sqlx::query_scalar("SELECT ticket_type_id FROM orders WHERE renewal_card IS NOT NULL")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(kept, vec!["monthly-pass".to_owned()]);
}

#[sqlx::test]
async fn a_lost_response_still_ends_with_one_charge_one_ticket_and_one_renewal_row(pool: PgPool) {
    let (api, fake) = setup(&pool).await;
    let (_, token) = passenger(&pool, "a@example.com").await;
    let key = Uuid::new_v4();

    let first = buy(&api, &token, key, "monthly-pass", CARD_RESPONSE_LOST).await;
    assert_eq!(first.status, StatusCode::ACCEPTED, "outcome not yet known");

    let retry = buy(&api, &token, key, "monthly-pass", CARD_RESPONSE_LOST).await;

    assert_eq!(retry.status, StatusCode::OK, "{}", retry.json);
    assert_eq!(retry.json["state"], "issued");
    assert_eq!(fake.approved_charges(), 1, "never a double charge");
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 1);
    assert_eq!(count(&pool, "SELECT count(*) FROM pass_renewals").await, 1);
    let card: Option<String> = sqlx::query_scalar("SELECT card_number FROM pass_renewals")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(card.as_deref(), Some(CARD_RESPONSE_LOST));
}

#[sqlx::test]
async fn a_timeout_leaves_the_order_pending_and_a_stuck_one_fails_and_gives_the_card_up(
    pool: PgPool,
) {
    let (api, fake) = setup(&pool).await;
    let (_, token) = passenger(&pool, "a@example.com").await;
    let key = Uuid::new_v4();
    let state = purchase_state(pool.clone(), &fake, |_| {});

    let reply = buy(&api, &token, key, "monthly-pass", CARD_TIMEOUT).await;
    assert_eq!(reply.status, StatusCode::ACCEPTED);
    assert_eq!(count(&pool, "SELECT count(*) FROM tickets").await, 0);
    assert_eq!(fake.approved_charges(), 0);
    sqlx::query("UPDATE orders SET created_at = now() - interval '10 minutes'")
        .execute(&pool)
        .await
        .unwrap();

    let report = reconcile_once(&state).await.unwrap();

    assert_eq!(report.failed, 1);
    let (order_state, card): (String, Option<String>) =
        sqlx::query_as("SELECT state, renewal_card FROM orders WHERE id = $1")
            .bind(key)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(order_state, "failed");
    assert_eq!(card, None, "a failed order keeps no card");
    assert_eq!(count(&pool, "SELECT count(*) FROM pass_renewals").await, 0);
}

#[sqlx::test]
async fn reconciliation_issues_a_monthly_pass_with_its_renewal_row(pool: PgPool) {
    let (_, fake) = setup(&pool).await;
    let state = purchase_state(pool.clone(), &fake, |_| {});
    let owner = insert_account(&pool, "a@example.com", Role::Passenger, "a long password").await;
    // The order as a crash leaves it: paid, with the card still on the order.
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO orders (id, account_id, ticket_type_id, amount_cents, currency,
                             request_fingerprint, state, charge_id, renewal_card)
         VALUES ($1, $2, 'monthly-pass', 3000, 'EUR', $3, 'paid', $4, $5)",
    )
    .bind(id)
    .bind(owner)
    .bind(common::fingerprint(owner, "monthly-pass", CARD_APPROVED))
    .bind(Uuid::new_v4())
    .bind(CARD_APPROVED)
    .execute(&pool)
    .await
    .unwrap();

    let report = reconcile_once(&state).await.unwrap();

    assert_eq!(report.issued, 1);
    assert_eq!(fake.posts(), 0, "reconciliation never charges");
    let (_, issued_at, valid_until) = ticket_times(&pool).await;
    assert_eq!(valid_until, Some(period::period_end(issued_at, 1)));
    let card: Option<String> = sqlx::query_scalar("SELECT card_number FROM pass_renewals")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(card.as_deref(), Some(CARD_APPROVED));
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM orders WHERE renewal_card IS NOT NULL"
        )
        .await,
        0
    );
}

#[sqlx::test]
async fn a_pass_cannot_be_bought_without_a_passenger_session(pool: PgPool) {
    let (api, fake) = setup(&pool).await;
    let operator = insert_account(&pool, "op@example.com", Role::Operator, "a long password").await;
    let body =
        serde_json::json!({ "ticket_type_id": "monthly-pass", "card_number": CARD_APPROVED });
    let key = Uuid::new_v4().to_string();

    let anonymous = api
        .post("/api/v1/orders", &[("idempotency-key", &key)], body.clone())
        .await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);

    let operator_token = bearer(operator, Role::Operator);
    let forbidden = api
        .post(
            "/api/v1/orders",
            &[
                ("authorization", &operator_token),
                ("idempotency-key", &key),
            ],
            body,
        )
        .await;
    assert_eq!(forbidden.status, StatusCode::FORBIDDEN);
    assert_eq!(count(&pool, "SELECT count(*) FROM orders").await, 0);
    assert_eq!(fake.posts(), 0);
}
