//! US1: failed and rate-limited sign-ins store only a keyed fingerprint of the attempted
//! email, and a rate-limited sign-in is recorded once per fingerprint per window
//! (AUD-013, AUD-014).

mod common;

use std::sync::{
    Arc,
    atomic::{AtomicI64, Ordering},
};

use axum::http::StatusCode;
use chrono::{TimeZone, Utc};
use common::{
    Api, FailingSink, Reply, audit_dump, audit_rows, audit_rows_of, insert_account, state,
};
use contracts::auth::Role;
use core_api::{
    AppState,
    audit::{ThrottleGate, email_fingerprint, record_throttled, throttle_bucket},
    bootstrap::DEV_AUDIT_FINGERPRINT_SECRET,
    ratelimit::{DEFAULT_ADDRESS_LIMIT, DEFAULT_EMAIL_LIMIT, DEFAULT_WINDOW_SECONDS, RateLimiter},
};
use futures::future::join_all;
use serde_json::json;
use sqlx::PgPool;

const PASSWORD: &str = "a long staff password";
/// Start of a throttling window: 1_800_000_000 / 900 is a whole number.
const WINDOW_START: i64 = 1_800_000_000;

fn fingerprint(limiter_key: &str) -> String {
    email_fingerprint(DEV_AUDIT_FINGERPRINT_SECRET.as_bytes(), limiter_key)
}

/// State whose rate limiter and throttle gate read the same movable clock.
fn clocked(pool: &PgPool, seconds: &Arc<AtomicI64>) -> AppState {
    let mut app_state = state(pool.clone());
    let for_limiter = Arc::clone(seconds);
    app_state.limiter = Arc::new(RateLimiter::with_options(
        DEFAULT_WINDOW_SECONDS,
        DEFAULT_EMAIL_LIMIT,
        DEFAULT_ADDRESS_LIMIT,
        Box::new(move || for_limiter.load(Ordering::SeqCst) as u64),
    ));
    let for_gate = Arc::clone(seconds);
    app_state.throttle = Arc::new(ThrottleGate::with_clock(Box::new(move || {
        Utc.timestamp_opt(for_gate.load(Ordering::SeqCst), 0)
            .unwrap()
    })));
    app_state
}

async fn login(api: &Api, email: &str, password: &str) -> Reply {
    api.post(
        "/api/v1/auth/login",
        &[("x-forwarded-for", "10.1.1.1")],
        json!({"email": email, "password": password}),
    )
    .await
}

#[sqlx::test]
async fn six_wrong_passwords_give_five_failed_rows_and_one_throttled_row_however_many_follow(
    pool: PgPool,
) {
    let seconds = Arc::new(AtomicI64::new(WINDOW_START + 10));
    let account = insert_account(&pool, "ops@example.com", Role::Operator, PASSWORD).await;
    let api = Api::new(clocked(&pool, &seconds));

    for n in 0..DEFAULT_EMAIL_LIMIT {
        let reply = login(&api, "ops@example.com", "wrong password").await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "attempt {n}");
    }
    assert_eq!(
        login(&api, "ops@example.com", "wrong password")
            .await
            .status,
        StatusCode::TOO_MANY_REQUESTS
    );
    for _ in 0..10 {
        assert_eq!(
            login(&api, "ops@example.com", PASSWORD).await.status,
            StatusCode::TOO_MANY_REQUESTS,
            "even the right password is refused while throttled"
        );
    }

    let failed = audit_rows_of(&pool, "sign_in_failed").await;
    let throttled = audit_rows_of(&pool, "sign_in_throttled").await;
    assert_eq!(failed.len(), 5);
    assert_eq!(throttled.len(), 1, "one entry per fingerprint per window");
    let expected = fingerprint("ops@example.com");
    for row in failed.iter().chain(&throttled) {
        assert_eq!(row.actor_kind, "email_fingerprint");
        assert_eq!(row.actor_id.as_deref(), Some(expected.as_str()));
        assert_eq!(row.address, None);
        assert_eq!(row.before, None);
        assert_eq!(row.after, None);
    }
    for row in &failed {
        assert_eq!(
            row.subject_id,
            Some(account.to_string()),
            "the account is named"
        );
    }
    assert_eq!(
        throttled[0].subject_id, None,
        "the throttled path looks nothing up"
    );
    assert_eq!(
        audit_rows(&pool).await.len(),
        6,
        "nothing else was recorded"
    );
}

#[sqlx::test]
async fn the_next_window_records_a_second_throttled_row(pool: PgPool) {
    let seconds = Arc::new(AtomicI64::new(WINDOW_START + 10));
    let api = Api::new(clocked(&pool, &seconds));
    let fail_and_throttle = || async {
        for _ in 0..DEFAULT_EMAIL_LIMIT {
            login(&api, "nobody@example.com", "wrong password").await;
        }
        let throttled = login(&api, "nobody@example.com", "wrong password").await;
        assert_eq!(throttled.status, StatusCode::TOO_MANY_REQUESTS);
        login(&api, "nobody@example.com", "wrong password").await;
    };
    fail_and_throttle().await;
    assert_eq!(audit_rows_of(&pool, "sign_in_throttled").await.len(), 1);

    // Move past the limiter's window and into the next bucket.
    seconds.fetch_add(1000, Ordering::SeqCst);
    assert_eq!(
        throttle_bucket(
            Utc.timestamp_opt(seconds.load(Ordering::SeqCst), 0)
                .unwrap()
        ),
        throttle_bucket(Utc.timestamp_opt(WINDOW_START, 0).unwrap()) + 1
    );
    fail_and_throttle().await;

    let throttled = audit_rows_of(&pool, "sign_in_throttled").await;
    assert_eq!(throttled.len(), 2);
    assert_eq!(throttled[0].actor_id, throttled[1].actor_id);
    assert_eq!(audit_rows_of(&pool, "sign_in_failed").await.len(), 10);
}

#[sqlx::test]
async fn simultaneous_throttled_requests_in_one_window_give_one_row(pool: PgPool) {
    let seconds = Arc::new(AtomicI64::new(WINDOW_START + 10));
    let api = Api::new(clocked(&pool, &seconds));
    for _ in 0..DEFAULT_EMAIL_LIMIT {
        login(&api, "nobody@example.com", "wrong password").await;
    }
    let replies =
        join_all((0..8).map(|_| login(&api, "nobody@example.com", "wrong password"))).await;
    assert!(
        replies
            .iter()
            .all(|r| r.status == StatusCode::TOO_MANY_REQUESTS)
    );
    assert_eq!(audit_rows_of(&pool, "sign_in_throttled").await.len(), 1);
}

#[sqlx::test]
async fn the_table_not_the_memory_keeps_one_throttled_row_per_window_across_instances_and_restarts(
    pool: PgPool,
) {
    let seconds = Arc::new(AtomicI64::new(WINDOW_START + 10));
    let fp = fingerprint("nobody@example.com");
    // Two instances at once, each with its own gate.
    let (a, b) = (clocked(&pool, &seconds), clocked(&pool, &seconds));
    tokio::join!(
        record_throttled(&a, &fp, None),
        record_throttled(&b, &fp, None)
    );
    assert_eq!(audit_rows_of(&pool, "sign_in_throttled").await.len(), 1);
    // A restart forgets the memory; the table still refuses a second row in the same window.
    let restarted = clocked(&pool, &seconds);
    record_throttled(&restarted, &fp, None).await;
    assert_eq!(audit_rows_of(&pool, "sign_in_throttled").await.len(), 1);
    // The next window is allowed.
    seconds.fetch_add(900, Ordering::SeqCst);
    record_throttled(&restarted, &fp, None).await;
    assert_eq!(audit_rows_of(&pool, "sign_in_throttled").await.len(), 2);
    // Another fingerprint is independent.
    record_throttled(&restarted, &fingerprint("other@example.com"), None).await;
    assert_eq!(audit_rows_of(&pool, "sign_in_throttled").await.len(), 3);
}

#[sqlx::test]
async fn every_spelling_of_an_email_gives_the_same_fingerprint(pool: PgPool) {
    let seconds = Arc::new(AtomicI64::new(WINDOW_START + 10));
    let api = Api::new(clocked(&pool, &seconds));
    login(&api, "A@B.C", "wrong password").await;
    login(&api, " a@b.c ", "wrong password").await;
    login(&api, "a@b.c", "wrong password").await;
    let rows = audit_rows_of(&pool, "sign_in_failed").await;
    assert_eq!(rows.len(), 3);
    assert!(
        rows.iter()
            .all(|r| r.actor_id.as_deref() == Some(fingerprint("a@b.c").as_str()))
    );
}

#[sqlx::test]
async fn a_password_pasted_into_the_email_field_is_never_stored(pool: PgPool) {
    let seconds = Arc::new(AtomicI64::new(WINDOW_START + 10));
    let api = Api::new(clocked(&pool, &seconds));
    let pasted = "Correct Horse Battery Staple";
    let reply = login(&api, pasted, "x").await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    let rows = audit_rows_of(&pool, "sign_in_failed").await;
    assert_eq!(rows.len(), 1);
    assert!(rows[0].actor_id.as_deref().unwrap().starts_with("email#"));
    let dump = audit_dump(&pool).await.to_lowercase();
    for word in ["correct", "horse", "battery", "staple"] {
        assert!(!dump.contains(word), "{word}");
    }
}

#[sqlx::test]
async fn an_unknown_email_is_recorded_too_and_the_caller_cannot_tell(pool: PgPool) {
    let seconds = Arc::new(AtomicI64::new(WINDOW_START + 10));
    insert_account(&pool, "ops@example.com", Role::Operator, PASSWORD).await;
    let api = Api::new(clocked(&pool, &seconds));
    let known = login(&api, "ops@example.com", "wrong password").await;
    let unknown = login(&api, "nobody@example.com", "wrong password").await;
    assert_eq!(known.status, unknown.status);
    assert_eq!(known.json, unknown.json);
    assert_eq!(
        known.headers.get("content-type"),
        unknown.headers.get("content-type")
    );

    let rows = audit_rows_of(&pool, "sign_in_failed").await;
    assert_eq!(rows.len(), 2);
    assert!(
        rows[0].subject_id.is_some(),
        "the known email names its account"
    );
    assert!(rows[1].subject_id.is_none(), "the unknown email names none");
}

#[sqlx::test]
async fn a_throttled_request_is_refused_even_when_its_entry_cannot_be_stored(pool: PgPool) {
    let seconds = Arc::new(AtomicI64::new(WINDOW_START + 10));
    let mut app_state = clocked(&pool, &seconds);
    app_state.events = Arc::new(FailingSink);
    let api = Api::new(app_state);
    for _ in 0..DEFAULT_EMAIL_LIMIT {
        // The failure cannot be recorded, so the refusal itself is the unavailable answer.
        let reply = login(&api, "nobody@example.com", "wrong password").await;
        assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    }
    let throttled = login(&api, "nobody@example.com", "wrong password").await;
    assert_eq!(throttled.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(throttled.headers.get("retry-after").is_some());
    assert!(audit_rows(&pool).await.is_empty());
}

#[sqlx::test]
async fn a_failure_to_store_a_throttled_entry_lets_the_next_refusal_try_again(pool: PgPool) {
    let seconds = Arc::new(AtomicI64::new(WINDOW_START + 10));
    let fp = fingerprint("nobody@example.com");
    let mut broken = clocked(&pool, &seconds);
    broken.events = Arc::new(FailingSink);
    record_throttled(&broken, &fp, None).await;
    assert!(audit_rows(&pool).await.is_empty());

    // Same gate, healthy sink now: the first refusal was forgotten, so this one is recorded.
    let mut healed = broken.clone();
    healed.events = Arc::new(core_api::audit::PgAuditSink);
    record_throttled(&healed, &fp, None).await;
    assert_eq!(audit_rows_of(&pool, "sign_in_throttled").await.len(), 1);
}

#[sqlx::test]
async fn changing_a_password_with_the_wrong_current_one_is_throttled_and_recorded_like_a_sign_in(
    pool: PgPool,
) {
    let seconds = Arc::new(AtomicI64::new(WINDOW_START + 10));
    let account = insert_account(&pool, "pat@example.com", Role::Passenger, PASSWORD).await;
    let api = Api::new(clocked(&pool, &seconds));
    let auth = common::bearer(account, Role::Passenger);
    let attempt = || wrong_current_password(&api, &auth);
    for _ in 0..DEFAULT_EMAIL_LIMIT {
        assert_eq!(attempt().await.status, StatusCode::UNAUTHORIZED);
    }
    assert_eq!(attempt().await.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(attempt().await.status, StatusCode::TOO_MANY_REQUESTS);

    assert_eq!(audit_rows_of(&pool, "sign_in_failed").await.len(), 5);
    let throttled = audit_rows_of(&pool, "sign_in_throttled").await;
    assert_eq!(throttled.len(), 1);
    assert_eq!(
        throttled[0].subject_id,
        Some(account.to_string()),
        "the caller is known here"
    );
    assert_eq!(
        throttled[0].actor_id.as_deref(),
        Some(fingerprint("pat@example.com").as_str())
    );
}

async fn wrong_current_password(api: &Api, auth: &str) -> Reply {
    api.post(
        "/api/v1/auth/password",
        &[("authorization", auth), ("x-forwarded-for", "10.1.1.1")],
        json!({"current_password": "wrong password", "new_password": "a brand new password"}),
    )
    .await
}
