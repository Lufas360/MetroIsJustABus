//! US2 and US3 (FR-22, FR-34; PAS-005..010, PAS-016): a monthly pass renews itself at the end of
//! its period, a declined charge keeps the pass valid for a grace period with three retries
//! and then the pass expires. The provider is the fake from `common::fake_payment`; time is
//! the instant the test passes to `renew_once`, never the system clock.

mod common;

use chrono::{DateTime, Duration, TimeZone, Utc};
use common::{
    attempts, fake_payment::FakePayment, insert_account, pass_snapshot, purchase_state,
    renewal_events, seed_pass,
};
use contracts::{
    auth::Role,
    core_events::{RenewalOutcome, pass_event_id},
    payment::{CARD_APPROVED, CARD_DECLINED, CARD_TIMEOUT},
};
use core_api::{
    AppState,
    passes::{
        job::renew_once,
        period,
        store::{self, attempt_key},
    },
};
use sqlx::PgPool;
use uuid::Uuid;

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

fn anchor() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 5, 10, 0, 0).unwrap()
}

/// The end of the first period: 2026-12-05 10:00 UTC.
fn first_end() -> DateTime<Utc> {
    period::period_end(anchor(), 1)
}

fn outcomes(events: &[serde_json::Value]) -> Vec<(String, i64)> {
    events
        .iter()
        .map(|e| {
            (
                e["data"]["outcome"].as_str().unwrap().to_owned(),
                e["data"]["attempt"].as_i64().unwrap(),
            )
        })
        .collect()
}

#[sqlx::test]
async fn nothing_is_due_before_the_period_ends(pool: PgPool) {
    let s = setup(&pool).await;
    seed_pass(&pool, s.owner, Some(CARD_APPROVED), anchor()).await;

    let report = renew_once(&s.state, first_end() - Duration::seconds(1))
        .await
        .unwrap();

    assert_eq!(report, Default::default());
    assert_eq!(s.fake.posts(), 0);
    assert!(renewal_events(&pool).await.is_empty());
}

#[sqlx::test]
async fn an_approved_renewal_charges_once_extends_without_a_gap_and_announces(pool: PgPool) {
    let s = setup(&pool).await;
    let ticket = seed_pass(&pool, s.owner, Some(CARD_APPROVED), anchor()).await;
    let now = first_end() + Duration::seconds(5);

    let report = renew_once(&s.state, now).await.unwrap();

    assert_eq!(report.renewed, 1, "{report:?}");
    assert_eq!(s.fake.approved_charges(), 1);
    assert_eq!(s.fake.posts(), 1);
    let end_two = period::period_end(anchor(), 2);
    assert_eq!(end_two, Utc.with_ymd_and_hms(2027, 1, 5, 10, 0, 0).unwrap());
    let pass = pass_snapshot(&pool, ticket).await;
    assert_eq!(pass.status, "active");
    assert_eq!(pass.period_no, 2);
    assert_eq!(
        pass.period_end, end_two,
        "the next period starts where the last ended"
    );
    assert_eq!(pass.valid_until, Some(end_two));
    assert_eq!(pass.next_attempt_at, end_two);
    assert_eq!(pass.attempt, 0);
    assert_eq!(pass.first_failed_at, None);
    assert_eq!(pass.grace_ends_at, None);
    assert_eq!(pass.card.as_deref(), Some(CARD_APPROVED), "renewal goes on");
    assert_eq!(
        attempts(&pool, ticket).await,
        vec![(1, 1, "approved".to_owned())]
    );
    let amount: i32 = sqlx::query_scalar("SELECT amount_cents FROM renewal_attempts")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(amount, 3000);

    let events = renewal_events(&pool).await;
    assert_eq!(outcomes(&events), vec![("renewed".to_owned(), 1)]);
    assert_eq!(
        events[0]["event_id"],
        pass_event_id(ticket, 1, 1, RenewalOutcome::Renewed).to_string()
    );
    assert_eq!(events[0]["data"]["ticket_id"], ticket.to_string());
    assert_eq!(events[0]["data"]["account_id"], s.owner.to_string());
    assert_eq!(events[0]["event_type"], "core.pass_renewal");
    assert!(events[0]["data"].get("next_attempt_at").is_none());

    // Running again changes nothing: the next period is not due.
    let again = renew_once(&s.state, now + Duration::seconds(30))
        .await
        .unwrap();
    assert_eq!(again, Default::default());
    assert_eq!(s.fake.approved_charges(), 1);
    assert_eq!(renewal_events(&pool).await.len(), 1);
}

#[sqlx::test]
async fn the_charge_uses_the_attempt_key_and_the_monthly_price(pool: PgPool) {
    let s = setup(&pool).await;
    let ticket = seed_pass(&pool, s.owner, Some(CARD_APPROVED), anchor()).await;

    renew_once(&s.state, first_end()).await.unwrap();

    let id: Uuid = sqlx::query_scalar("SELECT id FROM renewal_attempts")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(id, attempt_key(ticket, 1, 1));
}

#[sqlx::test]
async fn a_pass_without_renewal_expires_at_the_period_end_without_a_charge(pool: PgPool) {
    let s = setup(&pool).await;
    let ticket = seed_pass(&pool, s.owner, None, anchor()).await;

    let before = renew_once(&s.state, first_end() - Duration::seconds(1))
        .await
        .unwrap();
    assert_eq!(before, Default::default());
    let report = renew_once(&s.state, first_end()).await.unwrap();

    assert_eq!(report.expired, 1, "{report:?}");
    assert_eq!(s.fake.posts(), 0, "no charge without renewal");
    let pass = pass_snapshot(&pool, ticket).await;
    assert_eq!(pass.status, "expired");
    assert!(!pass.renewal_enabled);
    assert_eq!(
        pass.valid_until,
        Some(first_end()),
        "validity ended with the paid period"
    );
    let events = renewal_events(&pool).await;
    assert_eq!(outcomes(&events), vec![("expired".to_owned(), 0)]);
    assert_eq!(
        events[0]["event_id"],
        pass_event_id(ticket, 1, 0, RenewalOutcome::Expired).to_string()
    );

    let again = renew_once(&s.state, first_end() + Duration::days(40))
        .await
        .unwrap();
    assert_eq!(again, Default::default(), "an expired pass does nothing");
    assert_eq!(renewal_events(&pool).await.len(), 1);
}

#[sqlx::test]
async fn a_declined_card_keeps_the_pass_valid_for_the_grace_period_then_expires(pool: PgPool) {
    let s = setup(&pool).await;
    let ticket = seed_pass(&pool, s.owner, Some(CARD_DECLINED), anchor()).await;
    let failed_at = first_end() + Duration::seconds(3);

    // Attempt 1 at the period end: declined, the grace period starts.
    let report = renew_once(&s.state, failed_at).await.unwrap();
    assert_eq!(report.retries, 1, "{report:?}");
    let pass = pass_snapshot(&pool, ticket).await;
    let grace_end = failed_at + Duration::hours(72);
    assert_eq!(pass.status, "grace");
    assert_eq!(pass.attempt, 1);
    assert_eq!(pass.first_failed_at, Some(failed_at));
    assert_eq!(pass.grace_ends_at, Some(grace_end));
    assert_eq!(
        pass.valid_until,
        Some(grace_end),
        "the pass stays valid through the grace"
    );
    assert_eq!(pass.next_attempt_at, failed_at + Duration::hours(24));
    assert_eq!(pass.period_no, 1);
    let events = renewal_events(&pool).await;
    assert_eq!(outcomes(&events), vec![("retry_scheduled".to_owned(), 1)]);
    assert_eq!(
        events[0]["data"]["next_attempt_at"],
        (failed_at + Duration::hours(24)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
    );

    // Retries 2, 3 and 4 at 24, 48 and 71 hours; nothing a second earlier.
    for (hours, attempt, expected_events) in [(24, 2, 2), (48, 3, 3), (71, 4, 3)] {
        let due = failed_at + Duration::hours(hours);
        let early = renew_once(&s.state, due - Duration::seconds(1))
            .await
            .unwrap();
        assert_eq!(
            early,
            Default::default(),
            "retry {attempt} is not due a second early"
        );
        let run = renew_once(&s.state, due).await.unwrap();
        if attempt < 4 {
            assert_eq!(run.retries, 1, "attempt {attempt}: {run:?}");
        } else {
            assert_eq!(run.declined, 1, "the last retry announces nothing: {run:?}");
        }
        assert_eq!(
            renewal_events(&pool).await.len(),
            expected_events,
            "attempt {attempt}"
        );
        // Repeating the same run makes no second attempt.
        let repeat = renew_once(&s.state, due).await.unwrap();
        assert_eq!(repeat, Default::default(), "attempt {attempt} is made once");
    }
    assert_eq!(
        s.fake.declined_charges(),
        4,
        "the first charge and three retries"
    );
    let pass = pass_snapshot(&pool, ticket).await;
    assert_eq!(pass.attempt, 4);
    assert_eq!(pass.next_attempt_at, grace_end, "only the expiry remains");
    assert_eq!(pass.status, "grace");

    // At the grace end the pass expires, the card is erased and `expired` is announced.
    let before = renew_once(&s.state, grace_end - Duration::seconds(1))
        .await
        .unwrap();
    assert_eq!(before, Default::default());
    let end = renew_once(&s.state, grace_end).await.unwrap();
    assert_eq!(end.expired, 1, "{end:?}");
    let pass = pass_snapshot(&pool, ticket).await;
    assert_eq!(pass.status, "expired");
    assert_eq!(pass.card, None);
    assert!(!pass.renewal_enabled);
    assert_eq!(pass.valid_until, Some(grace_end));
    let events = renewal_events(&pool).await;
    assert_eq!(
        outcomes(&events),
        vec![
            ("retry_scheduled".to_owned(), 1),
            ("retry_scheduled".to_owned(), 2),
            ("retry_scheduled".to_owned(), 3),
            ("expired".to_owned(), 4),
        ]
    );
    assert_eq!(
        attempts(&pool, ticket).await,
        vec![
            (1, 1, "declined".to_owned()),
            (1, 2, "declined".to_owned()),
            (1, 3, "declined".to_owned()),
            (1, 4, "declined".to_owned()),
        ]
    );
    let again = renew_once(&s.state, grace_end + Duration::days(10))
        .await
        .unwrap();
    assert_eq!(again, Default::default(), "nothing changes after expiry");
    assert_eq!(s.fake.declined_charges(), 4, "no charge after expiry");
    assert_eq!(renewal_events(&pool).await.len(), 4);
}

#[sqlx::test]
async fn a_card_approved_on_a_retry_renews_without_a_gap(pool: PgPool) {
    let s = setup(&pool).await;
    let ticket = seed_pass(&pool, s.owner, Some(CARD_DECLINED), anchor()).await;
    let failed_at = first_end() + Duration::seconds(3);
    renew_once(&s.state, failed_at).await.unwrap();
    // The passenger's bank now accepts the card: the test swaps it for an approved one.
    sqlx::query("UPDATE pass_renewals SET card_number = $1")
        .bind(CARD_APPROVED)
        .execute(&pool)
        .await
        .unwrap();

    let retry_at = failed_at + Duration::hours(24);
    let run = renew_once(&s.state, retry_at).await.unwrap();

    assert_eq!(run.renewed, 1, "{run:?}");
    let end_two = period::period_end(anchor(), 2);
    let pass = pass_snapshot(&pool, ticket).await;
    assert_eq!(pass.status, "active");
    assert_eq!(pass.period_no, 2);
    assert_eq!(
        pass.period_end, end_two,
        "continues from the old period end, no gap"
    );
    assert_eq!(pass.valid_until, Some(end_two));
    assert_eq!(pass.attempt, 0);
    assert_eq!(pass.first_failed_at, None);
    assert_eq!(pass.grace_ends_at, None);
    let events = renewal_events(&pool).await;
    assert_eq!(
        outcomes(&events),
        vec![("retry_scheduled".to_owned(), 1), ("renewed".to_owned(), 2)]
    );
    assert_eq!(
        events[1]["event_id"],
        pass_event_id(ticket, 1, 2, RenewalOutcome::Renewed).to_string()
    );
    assert_eq!(s.fake.approved_charges(), 1);
    assert_eq!(
        attempts(&pool, ticket).await,
        vec![(1, 1, "declined".to_owned()), (1, 2, "approved".to_owned())]
    );
}

#[sqlx::test]
async fn a_late_job_makes_the_due_retry_once_and_does_not_move_the_others(pool: PgPool) {
    let s = setup(&pool).await;
    let ticket = seed_pass(&pool, s.owner, Some(CARD_DECLINED), anchor()).await;
    let failed_at = first_end() + Duration::seconds(3);
    renew_once(&s.state, failed_at).await.unwrap();

    // The job was down for 30 hours: retry 2 is made once, late.
    let late = failed_at + Duration::hours(30);
    let run = renew_once(&s.state, late).await.unwrap();
    assert_eq!(run.retries, 1, "{run:?}");
    let repeat = renew_once(&s.state, late).await.unwrap();
    assert_eq!(
        repeat,
        Default::default(),
        "one retry at a time, never two at once"
    );
    let pass = pass_snapshot(&pool, ticket).await;
    assert_eq!(pass.attempt, 2);
    assert_eq!(
        pass.next_attempt_at,
        failed_at + Duration::hours(48),
        "the next retry keeps its place relative to the first failure"
    );
}

#[sqlx::test]
async fn a_disabled_account_is_never_charged_and_its_pass_expires_at_the_period_end(pool: PgPool) {
    let s = setup(&pool).await;
    let ticket = seed_pass(&pool, s.owner, Some(CARD_APPROVED), anchor()).await;
    sqlx::query("UPDATE accounts SET disabled_at = now() WHERE id = $1")
        .bind(s.owner)
        .execute(&pool)
        .await
        .unwrap();

    let before = renew_once(&s.state, first_end() - Duration::seconds(1))
        .await
        .unwrap();
    assert_eq!(before, Default::default());
    let report = renew_once(&s.state, first_end()).await.unwrap();

    assert_eq!(report.expired, 1, "{report:?}");
    assert_eq!(s.fake.posts(), 0, "a disabled account is never charged");
    let pass = pass_snapshot(&pool, ticket).await;
    assert_eq!(pass.status, "expired");
    assert_eq!(pass.card, None);
    assert_eq!(pass.valid_until, Some(first_end()));
}

#[sqlx::test]
async fn disabling_the_account_during_grace_stops_the_retries(pool: PgPool) {
    let s = setup(&pool).await;
    let ticket = seed_pass(&pool, s.owner, Some(CARD_DECLINED), anchor()).await;
    let failed_at = first_end() + Duration::seconds(3);
    renew_once(&s.state, failed_at).await.unwrap();
    sqlx::query("UPDATE accounts SET disabled_at = now() WHERE id = $1")
        .bind(s.owner)
        .execute(&pool)
        .await
        .unwrap();

    for hours in [24, 48, 71] {
        let run = renew_once(&s.state, failed_at + Duration::hours(hours))
            .await
            .unwrap();
        assert_eq!(
            run.retries + run.renewed + run.declined,
            0,
            "no retry at {hours} h: {run:?}"
        );
    }
    assert_eq!(
        s.fake.declined_charges(),
        1,
        "only the first charge was made"
    );
    let end = renew_once(&s.state, failed_at + Duration::hours(72))
        .await
        .unwrap();
    assert_eq!(end.expired, 1, "{end:?}");
    assert_eq!(pass_snapshot(&pool, ticket).await.status, "expired");
}

#[sqlx::test]
async fn a_pass_of_a_disabled_account_in_grace_is_not_due_again_until_it_expires(pool: PgPool) {
    let s = setup(&pool).await;
    let ticket = seed_pass(&pool, s.owner, Some(CARD_DECLINED), anchor()).await;
    let failed_at = first_end() + Duration::seconds(3);
    renew_once(&s.state, failed_at).await.unwrap();
    let grace_end = failed_at + Duration::hours(72);
    sqlx::query("UPDATE accounts SET disabled_at = now() WHERE id = $1")
        .bind(s.owner)
        .execute(&pool)
        .await
        .unwrap();

    let tick = failed_at + Duration::hours(25);
    renew_once(&s.state, tick).await.unwrap();

    let pass = pass_snapshot(&pool, ticket).await;
    assert!(!pass.renewal_enabled, "the switch-off is stored");
    assert_eq!(pass.card, None, "the card is erased with it");
    assert_eq!(pass.next_attempt_at, grace_end, "only the expiry remains");
    let due = store::due(&pool, tick + Duration::hours(1), 50)
        .await
        .unwrap();
    assert!(
        due.is_empty(),
        "an idle pass must not be claimed on every tick: {due:?}"
    );
}

#[sqlx::test]
async fn a_charge_found_declined_for_a_disabled_account_announces_no_retry(pool: PgPool) {
    let s = setup(&pool).await;
    let ticket = seed_pass(&pool, s.owner, Some(CARD_TIMEOUT), anchor()).await;
    let t1 = first_end() + Duration::seconds(1);
    renew_once(&s.state, t1).await.unwrap();
    assert_eq!(
        attempts(&pool, ticket).await,
        vec![(1, 1, "pending".to_owned())]
    );
    sqlx::query("UPDATE accounts SET disabled_at = now() WHERE id = $1")
        .bind(s.owner)
        .execute(&pool)
        .await
        .unwrap();
    s.fake.record_declined(attempt_key(ticket, 1, 1));

    let found = t1 + Duration::seconds(30);
    renew_once(&s.state, found).await.unwrap();

    let pass = pass_snapshot(&pool, ticket).await;
    assert_eq!(pass.status, "grace");
    assert_eq!(
        pass.next_attempt_at,
        found + Duration::hours(72),
        "no retry is scheduled, only the expiry"
    );
    assert!(
        renewal_events(&pool).await.is_empty(),
        "no retry_scheduled for a retry that never happens"
    );
    assert_eq!(s.fake.posts(), 1, "no further charge");
}
