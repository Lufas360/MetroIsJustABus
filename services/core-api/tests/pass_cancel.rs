//! US4 (FR-22, FR-43; PAS-008, PAS-011, PAS-017, SC-007, SC-008): the owner of a monthly pass
//! switches renewal off; the pass stays valid until the end of what was paid and nothing more
//! is charged. Anyone else gets the answer of a missing ticket.

mod common;

use axum::http::StatusCode;
use chrono::{DateTime, Duration, TimeZone, Utc};
use common::{
    Api, bearer, buy, count, fake_payment::FakePayment, insert_account, insert_device, insert_key,
    insert_ticket, pass_snapshot, passenger, purchase_state, renewal_events, seed_pass,
};
use contracts::{
    auth::{DeviceType, Role},
    payment::{CARD_APPROVED, CARD_DECLINED, CARD_TIMEOUT},
};
use core_api::passes::{job::renew_once, period};
use sqlx::PgPool;
use uuid::Uuid;

fn anchor() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 5, 10, 0, 0).unwrap()
}

fn first_end() -> DateTime<Utc> {
    period::period_end(anchor(), 1)
}

async fn setup(pool: &PgPool) -> (Api, FakePayment, core_api::AppState) {
    let fake = FakePayment::start().await;
    let state = purchase_state(pool.clone(), &fake, |_| {});
    (Api::new(state.clone()), fake, state)
}

async fn cancel(api: &Api, ticket: Uuid, headers: &[(&str, &str)]) -> common::Reply {
    api.call(
        "DELETE",
        &format!("/api/v1/tickets/{ticket}/renewal"),
        headers,
        None,
    )
    .await
}

#[sqlx::test]
async fn the_owner_cancels_the_pass_runs_to_its_period_end_and_is_never_charged_again(
    pool: PgPool,
) {
    let (api, fake, state) = setup(&pool).await;
    let (account, token) = passenger(&pool, "a@example.com").await;
    let ticket = seed_pass(&pool, account, Some(CARD_APPROVED), anchor()).await;

    let reply = cancel(&api, ticket, &[("authorization", &token)]).await;

    assert_eq!(reply.status, StatusCode::NO_CONTENT, "{}", reply.json);
    let pass = pass_snapshot(&pool, ticket).await;
    assert!(!pass.renewal_enabled);
    assert_eq!(pass.card, None, "the stored card is erased (PAS-017)");
    assert_eq!(pass.status, "active");
    assert_eq!(
        pass.valid_until,
        Some(first_end()),
        "valid until the paid period ends"
    );
    assert_eq!(pass.next_attempt_at, first_end());

    // Nothing is due before the end; at the end the pass expires with no charge.
    let before = renew_once(&state, first_end() - Duration::seconds(1))
        .await
        .unwrap();
    assert_eq!(before, Default::default());
    let end = renew_once(&state, first_end()).await.unwrap();
    assert_eq!(end.expired, 1, "{end:?}");
    assert_eq!(fake.posts(), 0, "no charge is ever made after cancelling");
    assert_eq!(pass_snapshot(&pool, ticket).await.status, "expired");
    let events = renewal_events(&pool).await;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["data"]["outcome"], "expired");
}

#[sqlx::test]
async fn cancelling_again_changes_nothing(pool: PgPool) {
    let (api, _, _) = setup(&pool).await;
    let (account, token) = passenger(&pool, "a@example.com").await;
    let ticket = seed_pass(&pool, account, Some(CARD_APPROVED), anchor()).await;
    let headers = [("authorization", token.as_str())];

    let first = cancel(&api, ticket, &headers).await;
    let before = pass_snapshot(&pool, ticket).await;
    let second = cancel(&api, ticket, &headers).await;

    assert_eq!(first.status, StatusCode::NO_CONTENT);
    assert_eq!(second.status, StatusCode::NO_CONTENT);
    assert_eq!(pass_snapshot(&pool, ticket).await, before);
}

#[sqlx::test]
async fn cancelling_in_grace_stops_the_retries_and_expires_at_the_grace_end(pool: PgPool) {
    let (api, fake, state) = setup(&pool).await;
    let (account, token) = passenger(&pool, "a@example.com").await;
    let ticket = seed_pass(&pool, account, Some(CARD_DECLINED), anchor()).await;
    let failed_at = first_end() + Duration::seconds(3);
    renew_once(&state, failed_at).await.unwrap();
    assert_eq!(fake.declined_charges(), 1);

    let reply = cancel(&api, ticket, &[("authorization", &token)]).await;

    assert_eq!(reply.status, StatusCode::NO_CONTENT);
    let pass = pass_snapshot(&pool, ticket).await;
    let grace_end = failed_at + Duration::hours(72);
    assert_eq!(pass.status, "grace");
    assert!(!pass.renewal_enabled);
    assert_eq!(pass.next_attempt_at, grace_end, "only the expiry remains");
    assert_eq!(
        pass.valid_until,
        Some(grace_end),
        "still valid through the grace period"
    );

    for hours in [24, 48, 71] {
        let run = renew_once(&state, failed_at + Duration::hours(hours))
            .await
            .unwrap();
        assert_eq!(
            run,
            Default::default(),
            "no retry at {hours} h after cancelling"
        );
    }
    assert_eq!(fake.declined_charges(), 1, "not charged again");
    let end = renew_once(&state, grace_end).await.unwrap();
    assert_eq!(end.expired, 1, "{end:?}");
    // The only retry_scheduled was announced before the cancellation.
    let outcomes: Vec<String> = renewal_events(&pool)
        .await
        .iter()
        .map(|e| e["data"]["outcome"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(outcomes, vec!["retry_scheduled", "expired"]);
}

#[sqlx::test]
async fn another_account_a_device_and_a_missing_ticket_all_get_the_same_not_found(pool: PgPool) {
    let (api, _, _) = setup(&pool).await;
    let (owner, _) = passenger(&pool, "owner@example.com").await;
    let (_, other_token) = passenger(&pool, "other@example.com").await;
    let ticket = seed_pass(&pool, owner, Some(CARD_APPROVED), anchor()).await;
    let before = pass_snapshot(&pool, ticket).await;

    let foreign = cancel(&api, ticket, &[("authorization", &other_token)]).await;
    let missing = cancel(&api, Uuid::new_v4(), &[("authorization", &other_token)]).await;
    let malformed = api
        .call(
            "DELETE",
            "/api/v1/tickets/not-a-uuid/renewal",
            &[("authorization", &other_token)],
            None,
        )
        .await;

    assert_eq!(foreign.status, StatusCode::NOT_FOUND);
    assert_eq!(
        foreign.json, missing.json,
        "indistinguishable from a missing ticket"
    );
    assert_eq!(malformed.status, StatusCode::NOT_FOUND);
    assert_eq!(
        pass_snapshot(&pool, ticket).await,
        before,
        "nothing changed"
    );
}

#[sqlx::test]
async fn visitors_devices_and_staff_are_refused_by_the_access_matrix(pool: PgPool) {
    let (api, _, _) = setup(&pool).await;
    let (owner, _) = passenger(&pool, "owner@example.com").await;
    let ticket = seed_pass(&pool, owner, Some(CARD_APPROVED), anchor()).await;
    insert_device(&pool, "validator-1", DeviceType::Validator).await;
    insert_key(&pool, "validator-1", "validator-key-0123456789").await;
    let operator = insert_account(&pool, "op@example.com", Role::Operator, "a long password").await;
    let operator_token = bearer(operator, Role::Operator);

    let anonymous = cancel(&api, ticket, &[]).await;
    let staff = cancel(&api, ticket, &[("authorization", &operator_token)]).await;
    let device = cancel(
        &api,
        ticket,
        &[("x-device-key", "validator-key-0123456789")],
    )
    .await;

    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    assert_eq!(staff.status, StatusCode::FORBIDDEN);
    assert!(
        device.status == StatusCode::FORBIDDEN || device.status == StatusCode::UNAUTHORIZED,
        "{}",
        device.status
    );
    assert!(
        pass_snapshot(&pool, ticket).await.renewal_enabled,
        "nothing changed"
    );
}

#[sqlx::test]
async fn a_single_ride_a_3_day_pass_and_an_expired_pass_cannot_be_cancelled(pool: PgPool) {
    let (api, _, state) = setup(&pool).await;
    let (account, token) = passenger(&pool, "a@example.com").await;
    let headers = [("authorization", token.as_str())];

    let ride = insert_ticket(&pool, account).await;
    let reply = cancel(&api, ride.id, &headers).await;
    assert_eq!(
        reply.status,
        StatusCode::NOT_FOUND,
        "a single ride has no renewal"
    );

    let bought = buy(&api, &token, Uuid::new_v4(), "3-day-pass", CARD_APPROVED).await;
    assert_eq!(bought.status, StatusCode::CREATED, "{}", bought.json);
    let three_day: Uuid =
        sqlx::query_scalar("SELECT id FROM tickets WHERE ticket_type_id = '3-day-pass'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let reply = cancel(&api, three_day, &headers).await;
    assert_eq!(
        reply.status,
        StatusCode::NOT_FOUND,
        "a 3-day pass has no renewal"
    );

    let monthly = seed_pass(&pool, account, None, anchor()).await;
    renew_once(&state, first_end()).await.unwrap();
    assert_eq!(pass_snapshot(&pool, monthly).await.status, "expired");
    let reply = cancel(&api, monthly, &headers).await;
    assert_eq!(
        reply.status,
        StatusCode::NOT_FOUND,
        "an expired pass cannot be cancelled"
    );
    assert_eq!(count(&pool, "SELECT count(*) FROM pass_renewals").await, 1);
}

#[sqlx::test]
async fn the_ticket_list_shows_the_renewal_state_and_never_the_card(pool: PgPool) {
    let (api, _, state) = setup(&pool).await;
    let (account, token) = passenger(&pool, "a@example.com").await;
    let ticket = seed_pass(&pool, account, Some(CARD_DECLINED), anchor()).await;
    let headers = [("authorization", token.as_str())];

    let listed = api.get("/api/v1/tickets", &headers).await;
    assert_eq!(listed.status, StatusCode::OK);
    let item = &listed.json[0];
    assert_eq!(item["ticket_id"], ticket.to_string());
    assert_eq!(item["valid_until"], "2026-12-05T10:00:00Z");
    assert_eq!(item["renewal"]["enabled"], true);
    assert_eq!(item["renewal"]["status"], "active");
    assert_eq!(item["renewal"]["attempt"], 0);
    assert_eq!(item["renewal"]["next_attempt_at"], "2026-12-05T10:00:00Z");
    assert_eq!(item["renewal"]["grace_ends_at"], serde_json::Value::Null);
    assert!(
        item["renewal"].get("last_failure").is_none(),
        "no failure yet"
    );

    renew_once(&state, first_end() + Duration::seconds(3))
        .await
        .unwrap();
    let in_grace = api.get("/api/v1/tickets", &headers).await;
    let item = &in_grace.json[0];
    assert_eq!(item["renewal"]["status"], "grace");
    assert_eq!(item["renewal"]["attempt"], 1);
    assert_eq!(
        item["renewal"]["last_failure"], "declined",
        "a distinct, non-sensitive reason"
    );
    assert_eq!(item["renewal"]["grace_ends_at"], "2026-12-08T10:00:03Z");
    assert_eq!(item["valid_until"], "2026-12-08T10:00:03Z");

    cancel(&api, ticket, &headers).await;
    renew_once(&state, first_end() + Duration::hours(80))
        .await
        .unwrap();
    let expired = api.get("/api/v1/tickets", &headers).await;
    let item = &expired.json[0];
    assert_eq!(item["renewal"]["status"], "expired");
    assert_eq!(item["renewal"]["enabled"], false);
    assert_eq!(item["renewal"]["next_attempt_at"], serde_json::Value::Null);
    assert_eq!(
        item["renewal"]["grace_ends_at"],
        serde_json::Value::Null,
        "the grace end is shown only while the pass is in grace"
    );

    for text in [
        listed.json.to_string(),
        in_grace.json.to_string(),
        expired.json.to_string(),
    ] {
        assert!(
            !text.contains(CARD_DECLINED),
            "no card in the response: {text}"
        );
        assert!(
            !text.contains("card"),
            "no card field in the response: {text}"
        );
    }
}

#[sqlx::test]
async fn a_single_ride_listing_has_no_pass_fields(pool: PgPool) {
    let (api, _, _) = setup(&pool).await;
    let (account, token) = passenger(&pool, "a@example.com").await;
    insert_ticket(&pool, account).await;

    let listed = api
        .get("/api/v1/tickets", &[("authorization", &token)])
        .await;

    let item = listed.json[0].as_object().unwrap();
    assert!(!item.contains_key("valid_until"));
    assert!(!item.contains_key("renewal"));
}

#[sqlx::test]
async fn an_unknown_charge_is_shown_as_unknown_and_nothing_is_granted(pool: PgPool) {
    let (api, _, state) = setup(&pool).await;
    let (account, token) = passenger(&pool, "a@example.com").await;
    seed_pass(&pool, account, Some(CARD_TIMEOUT), anchor()).await;

    renew_once(&state, first_end() + Duration::seconds(1))
        .await
        .unwrap();
    let listed = api
        .get("/api/v1/tickets", &[("authorization", &token)])
        .await;

    let renewal = &listed.json[0]["renewal"];
    assert_eq!(renewal["last_failure"], "unknown", "{renewal}");
    assert_eq!(
        renewal["status"], "active",
        "nothing is granted or failed yet"
    );
    assert_eq!(listed.json[0]["valid_until"], "2026-12-05T10:00:00Z");
}
