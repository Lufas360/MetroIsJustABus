//! US3 (QRV-009, QRV-012; FR-27; SC-003, SC-005): of any number of concurrent first validations
//! of one unused ticket, exactly one is the first validation, and the rest are answered by the
//! ordinary rules, none moving the window. Each race runs many times, because one lucky ordering
//! proves nothing, and across two application states, because the guarantee must not depend on
//! one process.

mod common;

use std::time::Duration;

use axum::http::StatusCode;
use common::{
    Api, Reply, count, insert_ticket, linked_validator, passenger, state, token_for, validate,
};
use sqlx::{PgPool, postgres::PgPoolOptions};
use tokio::task::JoinSet;
use uuid::Uuid;

/// Validator ids, keys and buses: three validators on three different buses.
const VALIDATORS: [(&str, &str, &str); 3] = [
    ("validator-01", "validator-key-1", "bus-01"),
    ("validator-02", "validator-key-2", "bus-02"),
    ("validator-03", "validator-key-3", "bus-03"),
];

const REQUESTS: usize = 24;
const ROUNDS: usize = 10;

async fn fixtures(pool: &PgPool) {
    for (id, key, bus) in VALIDATORS {
        linked_validator(pool, id, bus, key).await;
    }
}

async fn new_ticket(pool: &PgPool, email: &str) -> common::Ticket {
    let (account, _) = passenger(pool, email).await;
    insert_ticket(pool, account).await
}

/// Sends `REQUESTS` validations at once, round-robin over the validators, each with its own
/// key unless `shared_key` is given; `apis` are used in turn (one or two application states).
async fn race(apis: &[Api], ticket: &common::Ticket, shared_key: Option<Uuid>) -> Vec<Reply> {
    let token = token_for(ticket);
    let mut set = JoinSet::new();
    for n in 0..REQUESTS {
        let api = apis[n % apis.len()].clone();
        let (_, key, _) = VALIDATORS[n % VALIDATORS.len()];
        let token = token.clone();
        let idempotency = shared_key.unwrap_or_else(Uuid::new_v4);
        // a shared key must come from one validator, so that it is one validator's request
        let key = if shared_key.is_some() {
            VALIDATORS[0].1
        } else {
            key
        };
        set.spawn(async move { validate(&api, key, idempotency, &token).await });
    }
    let mut replies = Vec::new();
    while let Some(reply) = set.join_next().await {
        replies.push(reply.unwrap());
    }
    replies
}

async fn kinds(pool: &PgPool, ticket: Uuid) -> Vec<(String, i64)> {
    sqlx::query_as(
        "SELECT kind, count(*) FROM validations WHERE ticket_id = $1 GROUP BY kind ORDER BY kind",
    )
    .bind(ticket)
    .fetch_all(pool)
    .await
    .unwrap()
}

/// The rules for a race of `REQUESTS` scans over three buses, all inside two minutes: exactly one
/// `first`, one `transfer` on each of the other two buses, and every other scan a `rescan` of
/// the journey on its own bus.
async fn assert_exactly_one_first(pool: &PgPool, ticket: &common::Ticket, replies: &[Reply]) {
    for reply in replies {
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
        assert_eq!(reply.json["result"], "accepted", "{}", reply.json);
    }
    assert_eq!(
        kinds(pool, ticket.id).await,
        vec![
            ("first".to_owned(), 1),
            ("rescan".to_owned(), REQUESTS as i64 - 3),
            ("transfer".to_owned(), 2),
        ]
    );
    // one journey per bus
    let per_bus: Vec<i64> = sqlx::query_scalar(
        "SELECT count(*) FROM validations
         WHERE ticket_id = $1 AND kind IN ('first', 'transfer') GROUP BY bus_id",
    )
    .bind(ticket.id)
    .fetch_all(pool)
    .await
    .unwrap();
    assert_eq!(per_bus, vec![1, 1, 1]);
    // the window started once and no answer moved it
    let until: Vec<&serde_json::Value> = replies.iter().map(|r| &r.json["valid_until"]).collect();
    assert!(until.windows(2).all(|pair| pair[0] == pair[1]), "{until:?}");
    // one event per journey, none for rescans, each with its own id
    let events: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT id) FROM outbox
         WHERE subject = 'core.v1.ticket.validated' AND payload->'data'->>'ticket_id' = $1",
    )
    .bind(ticket.id.to_string())
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(events, 3);
}

#[sqlx::test]
async fn concurrent_first_validations_of_one_ticket_give_exactly_one_winner(pool: PgPool) {
    fixtures(&pool).await;
    let api = Api::new(state(pool.clone()));
    for round in 0..ROUNDS {
        let ticket = new_ticket(&pool, &format!("owner-{round}@example.com")).await;
        let replies = race(std::slice::from_ref(&api), &ticket, None).await;
        assert_eq!(replies.len(), REQUESTS);
        assert_exactly_one_first(&pool, &ticket, &replies).await;
        let firsts = replies.iter().filter(|r| r.json["kind"] == "first").count();
        assert_eq!(firsts, 1, "round {round}: exactly one answer says first");
    }
}

#[sqlx::test]
async fn two_application_states_over_one_database_also_give_exactly_one_winner(pool: PgPool) {
    // Two services with their own connection pools: no in-process lock can be what decides.
    fixtures(&pool).await;
    let second_pool = PgPoolOptions::new()
        .max_connections(8)
        .connect_with((*pool.connect_options()).clone())
        .await
        .unwrap();
    let apis = [
        Api::new(state(pool.clone())),
        Api::new(state(second_pool.clone())),
    ];
    for round in 0..ROUNDS {
        let ticket = new_ticket(&pool, &format!("two-{round}@example.com")).await;
        let replies = race(&apis, &ticket, None).await;
        assert_exactly_one_first(&pool, &ticket, &replies).await;
    }
}

#[sqlx::test]
async fn concurrent_requests_sharing_one_key_give_one_row_and_identical_answers(pool: PgPool) {
    fixtures(&pool).await;
    let api = Api::new(state(pool.clone()));
    for round in 0..ROUNDS {
        let ticket = new_ticket(&pool, &format!("key-{round}@example.com")).await;
        let replies = race(std::slice::from_ref(&api), &ticket, Some(Uuid::new_v4())).await;
        for reply in &replies {
            assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
            assert_eq!(
                reply.json, replies[0].json,
                "round {round}: one answer for one key"
            );
        }
        assert_eq!(replies[0].json["kind"], "first");
        assert_eq!(kinds(&pool, ticket.id).await, vec![("first".to_owned(), 1)]);
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM outbox WHERE subject = 'core.v1.ticket.validated'"
            )
            .await,
            round as i64 + 1,
            "one event per ticket so far"
        );
    }
}

#[sqlx::test]
async fn a_lost_response_is_answered_from_the_stored_one_and_the_window_stays(pool: PgPool) {
    // The service decided and committed, and the response never arrived: the validator retries
    // with the same key, against a restarted service.
    fixtures(&pool).await;
    let ticket = new_ticket(&pool, "lost@example.com").await;
    let key = Uuid::new_v4();
    let token = token_for(&ticket);
    let decided = validate(&Api::new(state(pool.clone())), VALIDATORS[0].1, key, &token).await;
    assert_eq!(decided.json["kind"], "first");
    let window: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT first_validated_at FROM tickets WHERE id = $1")
            .bind(ticket.id)
            .fetch_one(&pool)
            .await
            .unwrap();

    // the response is dropped; a new application state answers the retry
    let retry = validate(&Api::new(state(pool.clone())), VALIDATORS[0].1, key, &token).await;
    assert_eq!(retry.json, decided.json);
    let after: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT first_validated_at FROM tickets WHERE id = $1")
            .bind(ticket.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(after, window, "the window did not move");
    assert_eq!(kinds(&pool, ticket.id).await, vec![("first".to_owned(), 1)]);
}

#[sqlx::test]
async fn a_locked_ticket_blocks_only_its_own_validations(pool: PgPool) {
    // Row-level, not global: while one ticket is locked its validation waits, and a scan of
    // another ticket is answered at once. A bounded wait, not a performance claim.
    fixtures(&pool).await;
    let api = Api::new(state(pool.clone()));
    let blocked = new_ticket(&pool, "blocked@example.com").await;
    let free = new_ticket(&pool, "free@example.com").await;

    let mut lock = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM tickets WHERE id = $1 FOR UPDATE")
        .bind(blocked.id)
        .fetch_one(&mut *lock)
        .await
        .unwrap();

    let waiting = {
        let api = api.clone();
        let token = token_for(&blocked);
        tokio::spawn(async move { validate(&api, VALIDATORS[0].1, Uuid::new_v4(), &token).await })
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!waiting.is_finished(), "the locked ticket's scan waits");

    let started = std::time::Instant::now();
    let other = validate(&api, VALIDATORS[1].1, Uuid::new_v4(), &token_for(&free)).await;
    assert_eq!(other.json["result"], "accepted");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "another ticket is not blocked: {:?}",
        started.elapsed()
    );
    assert!(!waiting.is_finished(), "still waiting");

    lock.commit().await.unwrap();
    let done = tokio::time::timeout(Duration::from_secs(5), waiting)
        .await
        .expect("the waiting scan finishes once the lock is released")
        .unwrap();
    assert_eq!(done.json["kind"], "first");
}
