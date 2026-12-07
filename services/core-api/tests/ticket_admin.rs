//! FR-38, FR-41, FR-43 (feature 010f): staff manage ticket types and prices, look tickets up and
//! void them. Who may call each route is covered for every caller by `access_matrix.rs`.

mod common;

use axum::http::StatusCode;
use chrono::{Duration, TimeZone, Utc};
use common::{
    Api, FailingSink, audit_dump, audit_rows, audit_rows_of, bearer, buy, count,
    fake_payment::FakePayment, insert_account, insert_ticket, linked_validator, pass_snapshot,
    passenger, purchase_state, seed_pass, state, token_for, validate,
};
use contracts::{
    auth::Role,
    payment::{CARD_APPROVED, CARD_DECLINED},
};
use core_api::passes::{job::renew_once, period};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

const TYPES: &str = "/api/v1/admin/ticket-types";

async fn operator(pool: &PgPool) -> (Uuid, String) {
    let id = insert_account(pool, "op@example.com", Role::Operator, "a long password").await;
    (id, bearer(id, Role::Operator))
}

async fn put(api: &Api, token: &str, id: &str, body: Value) -> common::Reply {
    let path = format!("{TYPES}/{id}");
    api.call("PUT", &path, &[("authorization", token)], Some(body))
        .await
}

async fn void(api: &Api, token: &str, id: &str) -> common::Reply {
    let path = format!("/api/v1/admin/tickets/{id}/void");
    api.call("POST", &path, &[("authorization", token)], None)
        .await
}

async fn search(api: &Api, token: &str, body: Value) -> common::Reply {
    let headers = [("authorization", token)];
    api.post("/api/v1/admin/tickets/search", &headers, body)
        .await
}

#[sqlx::test]
async fn a_new_type_is_listed_on_sale_and_audited(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    let (id, token) = operator(&pool).await;
    let headers = [("authorization", token.as_str())];
    let body = json!({"id": "7-day-pass", "name": " 7-day pass ", "price_cents": 1200,
                      "kind": "pass_days", "period_days": 7});

    let created = api.post(TYPES, &headers, body.clone()).await;

    assert_eq!(created.status, StatusCode::CREATED, "{}", created.json);
    assert_eq!(
        created.json,
        json!({"id": "7-day-pass", "name": "7-day pass", "price_cents": 1200, "currency": "EUR",
               "kind": "pass_days", "period_days": 7, "active": true})
    );
    let public = api.get("/api/v1/ticket-types", &[]).await;
    assert!(
        public
            .json
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["id"] == "7-day-pass")
    );
    let entries = audit_rows_of(&pool, "ticket_type_created").await;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].actor_id, Some(id.to_string()));
    assert_eq!(entries[0].actor_role.as_deref(), Some("operator"));
    assert_eq!(entries[0].subject_kind.as_deref(), Some("ticket_type"));
    assert_eq!(entries[0].subject_id.as_deref(), Some("7-day-pass"));
    assert_eq!(
        entries[0].after,
        Some(
            json!({"name": "7-day pass", "price_cents": 1200, "kind": "pass_days",
                    "period_days": 7, "active": true})
        )
    );

    let again = api.post(TYPES, &headers, body).await;
    assert_eq!(again.status, StatusCode::CONFLICT);
    assert_eq!(again.json["error"], "ticket_type_exists");
    assert_eq!(audit_rows(&pool).await.len(), 1);
}

#[sqlx::test]
async fn an_invalid_type_is_refused_and_nothing_is_stored(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    let (_, token) = operator(&pool).await;
    let before = count(&pool, "SELECT count(*) FROM ticket_types").await;
    let valid = json!({"id": "day", "name": "Day", "price_cents": 100, "kind": "single_ride"});
    for (field, value) in [
        ("id", json!("Not Valid")),
        ("name", json!("  ")),
        ("price_cents", json!(0)),
        ("price_cents", json!(1.5)),
        ("price_cents", json!(3_000_000_000_i64)),
        ("kind", json!("free")),
        ("kind", json!("pass_days")),
        ("period_days", json!(3)),
    ] {
        let mut body = valid.clone();
        body[field] = value.clone();
        let reply = api.post(TYPES, &[("authorization", &token)], body).await;
        assert_eq!(
            reply.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{field} {value}"
        );
    }
    assert_eq!(
        count(&pool, "SELECT count(*) FROM ticket_types").await,
        before
    );
    assert!(audit_rows(&pool).await.is_empty());
}

#[sqlx::test]
async fn a_new_price_applies_to_later_orders_only(pool: PgPool) {
    let fake = FakePayment::start().await;
    let api = Api::new(purchase_state(pool.clone(), &fake, |_| {}));
    let (_, staff) = operator(&pool).await;
    let (_, rider) = passenger(&pool, "p@example.com").await;
    let first = buy(&api, &rider, Uuid::new_v4(), "single-ride", CARD_APPROVED).await;

    let edited = json!({"name": "Single ride", "price_cents": 180, "active": true});
    let reply = put(&api, &staff, "single-ride", edited.clone()).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
    let second = buy(&api, &rider, Uuid::new_v4(), "single-ride", CARD_APPROVED).await;

    assert_eq!(first.json["amount_cents"], 150);
    assert_eq!(second.json["amount_cents"], 180);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM orders WHERE amount_cents = 150"
        )
        .await,
        1
    );
    let entries = audit_rows_of(&pool, "ticket_type_edited").await;
    assert_eq!(entries[0].before.as_ref().unwrap()["price_cents"], 150);
    assert_eq!(entries[0].after.as_ref().unwrap()["price_cents"], 180);

    // The same values again change nothing and are not audited.
    assert_eq!(
        put(&api, &staff, "single-ride", edited).await.status,
        StatusCode::OK
    );
    assert_eq!(audit_rows_of(&pool, "ticket_type_edited").await.len(), 1);
    let missing = json!({"name": "x", "price_cents": 1, "active": true});
    assert_eq!(
        put(&api, &staff, "nope", missing).await.status,
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test]
async fn a_type_taken_off_sale_is_not_sold_and_stays_visible_to_staff(pool: PgPool) {
    let fake = FakePayment::start().await;
    let api = Api::new(purchase_state(pool.clone(), &fake, |_| {}));
    let (_, staff) = operator(&pool).await;
    let (_, rider) = passenger(&pool, "p@example.com").await;
    let off = json!({"name": "Single ride", "price_cents": 150, "active": false});
    assert_eq!(
        put(&api, &staff, "single-ride", off).await.status,
        StatusCode::OK
    );

    let refused = buy(&api, &rider, Uuid::new_v4(), "single-ride", CARD_APPROVED).await;

    assert!(refused.status.is_client_error(), "{}", refused.status);
    assert_eq!(fake.posts(), 0);
    let public = api.get("/api/v1/ticket-types", &[]).await;
    assert!(
        !public
            .json
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["id"] == "single-ride")
    );
    let listed = api.get(TYPES, &[("authorization", &staff)]).await;
    let listed = listed.json.as_array().unwrap().clone();
    assert!(
        listed
            .iter()
            .any(|t| t["id"] == "single-ride" && t["active"] == false)
    );
}

#[sqlx::test]
async fn tickets_are_found_by_id_or_email_without_private_data(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    let (_, staff) = operator(&pool).await;
    let (account, _) = passenger(&pool, "Rider@example.com").await;
    let (other, _) = passenger(&pool, "other@example.com").await;
    let ticket = insert_ticket(&pool, account).await;
    let pass = seed_pass(&pool, account, Some(CARD_APPROVED), Utc::now()).await;
    insert_ticket(&pool, other).await;

    let by_id = search(&api, &staff, json!({"ticket_id": ticket.id})).await;
    assert_eq!(by_id.status, StatusCode::OK, "{}", by_id.json);
    assert_eq!(by_id.json["items"].as_array().unwrap().len(), 1);
    assert_eq!(by_id.json["items"][0]["voided_at"], Value::Null);
    assert_eq!(by_id.json["items"][0]["renewing"], false);

    let by_email = search(&api, &staff, json!({"email": " rider@EXAMPLE.com "})).await;
    let items = by_email.json["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(by_email.json["more"], false);
    assert!(
        items
            .iter()
            .any(|t| t["ticket_id"] == json!(pass) && t["renewing"] == true)
    );
    let text = by_email.json.to_string().to_lowercase();
    assert!(!text.contains("rider@") && !text.contains(CARD_APPROVED) && !text.contains("token"));

    for body in [
        json!({"ticket_id": Uuid::new_v4()}),
        json!({"email": "none@example.com"}),
    ] {
        let reply = search(&api, &staff, body).await;
        assert_eq!(reply.json, json!({"items": [], "more": false}));
    }
    for body in [
        json!({}),
        json!({"ticket_id": ticket.id, "email": "a@example.com"}),
        json!({"email": "not an email"}),
        json!({"ticket_id": "x"}),
    ] {
        let reply = search(&api, &staff, body.clone()).await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    }
}

#[sqlx::test]
async fn an_account_with_many_tickets_lists_the_newest_and_says_there_are_more(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    let (_, staff) = operator(&pool).await;
    let (account, _) = passenger(&pool, "p@example.com").await;
    let oldest = insert_ticket(&pool, account).await;
    sqlx::query("UPDATE tickets SET issued_at = issued_at - interval '1 day'")
        .execute(&pool)
        .await
        .unwrap();
    for _ in 0..100 {
        insert_ticket(&pool, account).await;
    }
    let reply = search(&api, &staff, json!({"email": "p@example.com"})).await;
    let items = reply.json["items"].as_array().unwrap();
    assert_eq!(items.len(), 100);
    assert_eq!(reply.json["more"], true);
    assert!(!items.iter().any(|t| t["ticket_id"] == json!(oldest.id)));
}

#[sqlx::test]
async fn a_voided_ticket_is_refused_by_the_validator_and_voiding_twice_is_one_change(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    let (_, staff) = operator(&pool).await;
    let (account, _) = passenger(&pool, "p@example.com").await;
    let ticket = insert_ticket(&pool, account).await;
    linked_validator(&pool, "validator-09", "bus-09", "mk_validator").await;
    let accepted = validate(&api, "mk_validator", Uuid::new_v4(), &token_for(&ticket)).await;
    assert_eq!(accepted.json["result"], "accepted");

    let first = void(&api, &staff, &ticket.id.to_string()).await;
    let second = void(&api, &staff, &ticket.id.to_string()).await;

    assert_eq!(first.status, StatusCode::OK, "{}", first.json);
    assert!(first.json["voided_at"].is_string());
    assert_eq!(second.json, first.json);
    let refused = validate(&api, "mk_validator", Uuid::new_v4(), &token_for(&ticket)).await;
    assert_eq!(refused.json["result"], "rejected");
    assert_eq!(refused.json["reason"], "used");
    let entries = audit_rows_of(&pool, "ticket_voided").await;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].subject_kind.as_deref(), Some("ticket"));
    assert_eq!(entries[0].subject_id, Some(ticket.id.to_string()));
    assert!(!audit_dump(&pool).await.contains("p@example.com"));
    for missing in [Uuid::new_v4().to_string(), "x".to_owned()] {
        assert_eq!(
            void(&api, &staff, &missing).await.status,
            StatusCode::NOT_FOUND
        );
    }
}

#[sqlx::test]
async fn concurrent_voids_write_one_entry(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    let (_, staff) = operator(&pool).await;
    let (account, _) = passenger(&pool, "p@example.com").await;
    let pass = seed_pass(&pool, account, Some(CARD_APPROVED), Utc::now()).await;
    let id = pass.to_string();

    let replies = futures::future::join_all((0..8).map(|_| void(&api, &staff, &id))).await;

    assert!(replies.iter().all(|r| r.status == StatusCode::OK));
    assert!(replies.iter().all(|r| r.json == replies[0].json));
    assert_eq!(audit_rows_of(&pool, "ticket_voided").await.len(), 1);
}

#[sqlx::test]
async fn a_voided_monthly_pass_is_never_charged_again(pool: PgPool) {
    for card in [CARD_APPROVED, CARD_DECLINED] {
        let fake = FakePayment::start().await;
        let state = purchase_state(pool.clone(), &fake, |_| {});
        let api = Api::new(state.clone());
        let staff_id = insert_account(
            &pool,
            &format!("{card}@op.example"),
            Role::Operator,
            "a long password",
        )
        .await;
        let (account, _) = passenger(&pool, &format!("{card}@example.com")).await;
        let anchor = Utc.with_ymd_and_hms(2026, 11, 5, 10, 0, 0).unwrap();
        let end = period::period_end(anchor, 1);
        let pass = seed_pass(&pool, account, Some(card), anchor).await;
        let mut charges = 0;
        if card == CARD_DECLINED {
            // Voided while the pass is already in its retry period.
            renew_once(&state, end).await.unwrap();
            charges = fake.posts();
            assert_eq!(charges, 1);
        }

        let reply = void(&api, &bearer(staff_id, Role::Operator), &pass.to_string()).await;

        assert_eq!(reply.status, StatusCode::OK);
        assert_eq!(reply.json["renewing"], false);
        assert_eq!(
            pass_snapshot(&pool, pass).await.card,
            None,
            "the card is erased"
        );
        for day in 0..5 {
            renew_once(&state, end + Duration::days(day)).await.unwrap();
        }
        assert_eq!(fake.posts(), charges, "no charge after voiding");
    }
}

#[sqlx::test]
async fn a_change_whose_audit_entry_cannot_be_stored_does_not_happen(pool: PgPool) {
    let mut broken = state(pool.clone());
    broken.events = Arc::new(FailingSink);
    let api = Api::new(broken);
    let (_, staff) = operator(&pool).await;
    let (account, _) = passenger(&pool, "p@example.com").await;
    let pass = seed_pass(&pool, account, Some(CARD_APPROVED), Utc::now()).await;
    let new = json!({"id": "day", "name": "Day", "price_cents": 1, "kind": "single_ride"});
    let edit = json!({"name": "Single ride", "price_cents": 999, "active": true});

    let replies = [
        api.post(TYPES, &[("authorization", &staff)], new).await,
        put(&api, &staff, "single-ride", edit).await,
        void(&api, &staff, &pass.to_string()).await,
    ];

    for reply in replies {
        assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    }
    let changed = "SELECT (SELECT count(*) FROM ticket_types WHERE id = 'day' OR price_cents = 999)
                        + (SELECT count(*) FROM tickets WHERE voided_at IS NOT NULL)";
    assert_eq!(count(&pool, changed).await, 0);
    let pass = pass_snapshot(&pool, pass).await;
    assert!(pass.renewal_enabled && pass.card.is_some());
}
