//! US5 (QRV-018; FR-46, FR-43, AUTH-009): a passenger lists the validations recorded for a ticket
//! they own and for no other. Journeys are recorded through the real validation call; rejections
//! that need a controlled time are inserted directly, as in `validation_read.rs`.

mod common;

use axum::http::StatusCode;
use chrono::{DateTime, Duration, TimeZone, Utc};
use common::{
    Api, Reply, bearer, insert_account, insert_device, insert_key, insert_ticket, linked_validator,
    passenger, state, token_for, validate,
};
use contracts::{
    auth::{DeviceType, Role},
    validation::{Outcome, OwnValidationPage, RejectionReason, ValidationKind},
};
use sqlx::PgPool;
use uuid::Uuid;

const BUS_ONE_KEY: &str = "validator-key-1";
const BUS_TWO_KEY: &str = "validator-key-2";

struct World {
    api: Api,
    pool: PgPool,
    owner: String,
    other: String,
    ticket: common::Ticket,
    other_ticket: common::Ticket,
}

async fn world(pool: &PgPool) -> World {
    let api = Api::new(state(pool.clone()));
    let (owner_id, owner) = passenger(pool, "owner@example.com").await;
    let (other_id, other) = passenger(pool, "other@example.com").await;
    let ticket = insert_ticket(pool, owner_id).await;
    let other_ticket = insert_ticket(pool, other_id).await;
    linked_validator(pool, "validator-01", "bus-01", BUS_ONE_KEY).await;
    linked_validator(pool, "validator-02", "bus-02", BUS_TWO_KEY).await;
    World {
        api,
        pool: pool.clone(),
        owner,
        other,
        ticket,
        other_ticket,
    }
}

fn at(hour: u32, minute: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 16, hour, minute, 0).unwrap()
}

impl World {
    async fn own(&self, ticket: Uuid, query: &str, auth: &str) -> Reply {
        self.api
            .get(
                &format!("/api/v1/tickets/{ticket}/validations{query}"),
                &[("authorization", auth)],
            )
            .await
    }

    /// Inserts one rejection of `ticket` (expired or used), or of no ticket (invalid, unknown).
    async fn rejection(&self, ticket: Option<Uuid>, reason: &str, occurred_at: DateTime<Utc>) {
        sqlx::query(
            "INSERT INTO validations (idempotency_key, validator_id, bus_id, token_fingerprint,
                                      ticket_id, kind, outcome, reason, occurred_at)
             VALUES ($1, 'validator-01', 'bus-01', $2, $3, 'rejected', 'rejected', $4, $5)",
        )
        .bind(Uuid::new_v4())
        .bind(vec![9u8; 32])
        .bind(ticket)
        .bind(reason)
        .bind(occurred_at)
        .execute(&self.pool)
        .await
        .unwrap();
    }
}

fn page(reply: &Reply) -> OwnValidationPage {
    serde_json::from_value(reply.json.clone()).expect("an OwnValidationPage")
}

#[sqlx::test]
async fn a_passenger_lists_the_validations_of_their_own_ticket_newest_first(pool: PgPool) {
    let w = world(&pool).await;
    let token = token_for(&w.ticket);
    // A first validation on bus-01, then a transfer on bus-02.
    assert_eq!(
        validate(&w.api, BUS_ONE_KEY, Uuid::new_v4(), &token)
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(
        validate(&w.api, BUS_TWO_KEY, Uuid::new_v4(), &token)
            .await
            .status,
        StatusCode::OK
    );

    let reply = w.own(w.ticket.id, "", &w.owner).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
    let items = page(&reply).items;
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].kind, ValidationKind::Transfer);
    assert_eq!(items[0].bus_id, "bus-02");
    assert_eq!(items[1].kind, ValidationKind::First);
    assert_eq!(items[1].bus_id, "bus-01");
    assert!(items.iter().all(|item| item.outcome == Outcome::Accepted));
    assert!(items[0].id > items[1].id, "newest first");
    // The Europe/Lisbon instant of NFR-11 is present next to the UTC one.
    assert!(
        reply.json["items"][0]["occurred_at_local"]
            .as_str()
            .is_some_and(|local| local.contains('T') && !local.is_empty())
    );
}

#[sqlx::test]
async fn the_answer_names_no_device_no_account_and_no_token(pool: PgPool) {
    let w = world(&pool).await;
    let token = token_for(&w.ticket);
    validate(&w.api, BUS_ONE_KEY, Uuid::new_v4(), &token).await;

    let reply = w.own(w.ticket.id, "", &w.owner).await;
    let text = reply.json.to_string();
    for forbidden in [
        "validator_id",
        "validator-01",
        "ticket_id",
        "account",
        "email",
        "owner@example.com",
        "token",
        "fingerprint",
        "idempotency",
    ] {
        assert!(
            !text.contains(forbidden),
            "the passenger view carries {forbidden}: {text}"
        );
    }
    let object = reply.json["items"][0].as_object().unwrap();
    let mut names: Vec<_> = object.keys().map(String::as_str).collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "bus_id",
            "id",
            "kind",
            "occurred_at",
            "occurred_at_local",
            "outcome"
        ]
    );
}

#[sqlx::test]
async fn two_passengers_each_see_only_their_own_validations(pool: PgPool) {
    let w = world(&pool).await;
    validate(&w.api, BUS_ONE_KEY, Uuid::new_v4(), &token_for(&w.ticket)).await;
    validate(
        &w.api,
        BUS_ONE_KEY,
        Uuid::new_v4(),
        &token_for(&w.other_ticket),
    )
    .await;
    validate(
        &w.api,
        BUS_TWO_KEY,
        Uuid::new_v4(),
        &token_for(&w.other_ticket),
    )
    .await;

    let mine = page(&w.own(w.ticket.id, "", &w.owner).await).items;
    let theirs = page(&w.own(w.other_ticket.id, "", &w.other).await).items;
    assert_eq!(mine.len(), 1);
    assert_eq!(theirs.len(), 2);
    let mine_ids: Vec<_> = mine.iter().map(|item| item.id).collect();
    assert!(theirs.iter().all(|item| !mine_ids.contains(&item.id)));
}

#[sqlx::test]
async fn another_passengers_ticket_a_missing_one_and_a_malformed_id_are_all_not_found(
    pool: PgPool,
) {
    let w = world(&pool).await;
    validate(
        &w.api,
        BUS_ONE_KEY,
        Uuid::new_v4(),
        &token_for(&w.other_ticket),
    )
    .await;

    // The caller's own ticket exists but is not the other passenger's: refused as not found.
    let foreign = w.own(w.other_ticket.id, "", &w.owner).await;
    let missing = w.own(Uuid::new_v4(), "", &w.owner).await;
    let malformed = w
        .api
        .get(
            "/api/v1/tickets/not-a-uuid/validations",
            &[("authorization", &w.owner)],
        )
        .await;
    for reply in [&foreign, &missing, &malformed] {
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{}", reply.json);
    }
    // Nothing tells a foreign ticket from a missing one.
    assert_eq!(foreign.json, missing.json);
    assert_eq!(foreign.json, malformed.json);
}

#[sqlx::test]
async fn an_own_ticket_never_validated_is_an_empty_list_and_not_a_404(pool: PgPool) {
    let w = world(&pool).await;
    let reply = w.own(w.ticket.id, "", &w.owner).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(page(&reply).items.is_empty());
    assert!(reply.json.get("next_cursor").is_none());
}

#[sqlx::test]
async fn a_rejection_of_the_tickets_own_token_is_listed_with_its_reason(pool: PgPool) {
    let w = world(&pool).await;
    w.rejection(Some(w.ticket.id), "expired", at(10, 0)).await;
    w.rejection(Some(w.other_ticket.id), "used", at(10, 1))
        .await;
    // Rows with no ticket (invalid, unknown) belong to nobody and never appear.
    w.rejection(None, "invalid", at(10, 2)).await;
    w.rejection(None, "unknown", at(10, 3)).await;

    let items = page(&w.own(w.ticket.id, "", &w.owner).await).items;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].kind, ValidationKind::Rejected);
    assert_eq!(items[0].outcome, Outcome::Rejected);
    assert_eq!(items[0].reason, Some(RejectionReason::Expired));
    assert_eq!(items[0].occurred_at, at(10, 0));
}

#[sqlx::test]
async fn a_long_history_is_read_in_pages_without_gaps_or_repeats(pool: PgPool) {
    let w = world(&pool).await;
    for minute in 0..5 {
        w.rejection(Some(w.ticket.id), "expired", at(9, minute))
            .await;
    }
    let mut seen = Vec::new();
    let mut cursor = String::new();
    loop {
        let query = if cursor.is_empty() {
            "?limit=2".to_owned()
        } else {
            format!("?limit=2&cursor={cursor}")
        };
        let reply = w.own(w.ticket.id, &query, &w.owner).await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
        let body = page(&reply);
        assert!(body.items.len() <= 2);
        seen.extend(body.items.iter().map(|item| item.id));
        match body.next_cursor {
            Some(next) => cursor = next,
            None => break,
        }
    }
    assert_eq!(seen.len(), 5);
    let mut sorted = seen.clone();
    sorted.sort_unstable_by(|a, b| b.cmp(a));
    assert_eq!(seen, sorted, "newest first across pages");
    sorted.dedup();
    assert_eq!(sorted.len(), 5, "no repeats");
}

#[sqlx::test]
async fn a_cursor_only_moves_within_the_callers_own_ticket(pool: PgPool) {
    let w = world(&pool).await;
    for minute in 0..3 {
        w.rejection(Some(w.other_ticket.id), "expired", at(9, minute))
            .await;
    }
    // A cursor taken from the other passenger's history gives the owner nothing of it.
    let theirs = w.own(w.other_ticket.id, "?limit=1", &w.other).await;
    let cursor = theirs.json["next_cursor"].as_str().unwrap().to_owned();
    let reply = w
        .own(w.ticket.id, &format!("?cursor={cursor}"), &w.owner)
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(page(&reply).items.is_empty());
}

#[sqlx::test]
async fn bad_parameters_are_refused_naming_the_parameter(pool: PgPool) {
    let w = world(&pool).await;
    for (query, names) in [
        ("?limit=0", "limit"),
        ("?limit=201", "limit"),
        ("?limit=abc", "limit"),
        ("?cursor=%%%", "cursor"),
        ("?limit=1&limit=2", "limit"),
        ("?outcome=rejected", "outcome"),
        ("?ticket_id=x", "ticket_id"),
    ] {
        let reply = w.own(w.ticket.id, query, &w.owner).await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{query}");
        assert!(
            reply.json["message"]
                .as_str()
                .is_some_and(|message| message.contains(names)),
            "{query}: {}",
            reply.json
        );
    }
}

#[sqlx::test]
async fn only_a_passenger_reaches_the_route(pool: PgPool) {
    let w = world(&pool).await;
    let operator = insert_account(&pool, "op@example.com", Role::Operator, "a long password").await;
    let admin = insert_account(&pool, "admin@example.com", Role::Admin, "a long password").await;
    insert_device(&pool, "bus-test", DeviceType::Bus).await;
    insert_key(
        &pool,
        "bus-test",
        "mk_test-bus-key-0000000000000000000000000000",
    )
    .await;
    let path = format!("/api/v1/tickets/{}/validations", w.ticket.id);

    let anonymous = w.api.get(&path, &[]).await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    for (name, value) in [
        ("authorization", bearer(operator, Role::Operator)),
        ("authorization", bearer(admin, Role::Admin)),
        (
            "x-device-key",
            "mk_test-bus-key-0000000000000000000000000000".to_owned(),
        ),
        ("x-device-key", BUS_ONE_KEY.to_owned()),
    ] {
        let reply = w.api.get(&path, &[(name, value.as_str())]).await;
        assert_eq!(reply.status, StatusCode::FORBIDDEN, "{name}");
    }
}

#[sqlx::test]
async fn a_ticket_stays_listed_after_a_long_time(pool: PgPool) {
    // A-05, AUD-011: history is never deleted, so an old journey is still there.
    let w = world(&pool).await;
    w.rejection(
        Some(w.ticket.id),
        "expired",
        Utc::now() - Duration::days(400),
    )
    .await;
    let items = page(&w.own(w.ticket.id, "", &w.owner).await).items;
    assert_eq!(items.len(), 1);
}
