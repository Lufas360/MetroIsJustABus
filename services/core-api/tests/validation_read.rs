//! US4 (QRV-013; FR-39, FR-43): staff list validations and read counts for a period. Rows are
//! inserted directly so each case controls the kind, the reason and the time exactly.

mod common;

use axum::http::StatusCode;
use chrono::{DateTime, Duration, TimeZone, Utc};
use common::{
    Api, Reply, bearer, count, insert_account, insert_ticket, linked_validator, passenger, state,
    token_for, validate,
};
use contracts::{
    auth::Role,
    validation::{ValidationKind, ValidationPage, ValidationStats},
};
use sqlx::PgPool;
use uuid::Uuid;

struct Staff {
    api: Api,
    operator: String,
    admin: String,
    pool: PgPool,
    ticket: common::Ticket,
    other_ticket: common::Ticket,
}

async fn staff(pool: &PgPool) -> Staff {
    let api = Api::new(state(pool.clone()));
    let operator = insert_account(pool, "op@example.com", Role::Operator, "a long password").await;
    let admin = insert_account(pool, "admin@example.com", Role::Admin, "a long password").await;
    let (account, _) = passenger(pool, "owner@example.com").await;
    let ticket = insert_ticket(pool, account).await;
    let other_ticket = insert_ticket(pool, account).await;
    linked_validator(pool, "validator-01", "bus-01", "validator-key-1").await;
    linked_validator(pool, "validator-02", "bus-02", "validator-key-2").await;
    Staff {
        api,
        operator: bearer(operator, Role::Operator),
        admin: bearer(admin, Role::Admin),
        pool: pool.clone(),
        ticket,
        other_ticket,
    }
}

fn at(day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, day, hour, minute, 0)
        .unwrap()
}

impl Staff {
    /// Inserts one validation row. `reason` is set for rejections only.
    async fn row(
        &self,
        kind: &str,
        ticket: Option<Uuid>,
        bus: &str,
        reason: Option<&str>,
        occurred_at: DateTime<Utc>,
        of: Option<i64>,
    ) -> i64 {
        let validator = if bus == "bus-01" {
            "validator-01"
        } else {
            "validator-02"
        };
        let accepted = reason.is_none();
        sqlx::query_scalar(
            "INSERT INTO validations (idempotency_key, validator_id, bus_id, token_fingerprint,
                                      ticket_id, kind, outcome, reason, of_validation_id,
                                      occurred_at, valid_until)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
             RETURNING id",
        )
        .bind(Uuid::new_v4())
        .bind(validator)
        .bind(bus)
        .bind(vec![7u8; 32])
        .bind(ticket)
        .bind(kind)
        .bind(if accepted { "accepted" } else { "rejected" })
        .bind(reason)
        .bind(of)
        .bind(occurred_at)
        .bind(accepted.then(|| occurred_at + Duration::minutes(60)))
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn get(&self, path: &str, auth: &str) -> Reply {
        self.api.get(path, &[("authorization", auth)]).await
    }

    async fn list(&self, query: &str) -> Reply {
        self.get(&format!("/api/v1/admin/validations{query}"), &self.operator)
            .await
    }

    async fn stats(&self, query: &str) -> Reply {
        self.get(
            &format!("/api/v1/admin/validations/stats{query}"),
            &self.operator,
        )
        .await
    }
}

fn ids(reply: &Reply) -> Vec<i64> {
    reply.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_i64().unwrap())
        .collect()
}

/// A day of mixed rows: two journeys, a rescan, an expired and two invalid rejections.
async fn a_day(staff: &Staff) -> Vec<i64> {
    let t = staff.ticket.id;
    let u = staff.other_ticket.id;
    let first = staff
        .row("first", Some(t), "bus-01", None, at(16, 9, 0), None)
        .await;
    let rescan = staff
        .row("rescan", Some(t), "bus-01", None, at(16, 9, 1), Some(first))
        .await;
    let transfer = staff
        .row("transfer", Some(t), "bus-02", None, at(16, 9, 30), None)
        .await;
    let expired = staff
        .row(
            "rejected",
            Some(u),
            "bus-02",
            Some("expired"),
            at(16, 10, 0),
            None,
        )
        .await;
    let invalid_1 = staff
        .row(
            "rejected",
            None,
            "bus-01",
            Some("invalid"),
            at(16, 11, 0),
            None,
        )
        .await;
    let invalid_2 = staff
        .row(
            "rejected",
            None,
            "bus-01",
            Some("invalid"),
            at(16, 12, 0),
            None,
        )
        .await;
    vec![first, rescan, transfer, expired, invalid_1, invalid_2]
}

#[sqlx::test]
async fn staff_list_newest_first_with_the_documented_shape(pool: PgPool) {
    let staff = staff(&pool).await;
    let rows = a_day(&staff).await;
    for auth in [&staff.operator, &staff.admin] {
        let reply = staff.get("/api/v1/admin/validations", auth).await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
        let page: ValidationPage = serde_json::from_value(reply.json.clone()).unwrap();
        assert_eq!(
            page.items.iter().map(|i| i.id).collect::<Vec<_>>(),
            rows.iter().rev().copied().collect::<Vec<_>>(),
            "newest first"
        );
        assert!(page.next_cursor.is_none());
    }
    let reply = staff.list("").await;
    let newest = &reply.json["items"][0];
    assert_eq!(newest["kind"], "rejected");
    assert_eq!(newest["outcome"], "rejected");
    assert_eq!(newest["reason"], "invalid");
    assert!(
        newest.get("ticket_id").is_none(),
        "an invalid token has no ticket"
    );
    assert_eq!(newest["validator_id"], "validator-01");
    assert_eq!(newest["bus_id"], "bus-01");
    // Lisbon is UTC+0 in November: same wall time, offset +00:00
    assert_eq!(newest["occurred_at_local"], "2026-11-16T12:00:00+00:00");
}

#[sqlx::test]
async fn the_local_time_follows_the_lisbon_offset_in_summer(pool: PgPool) {
    let staff = staff(&pool).await;
    staff
        .row(
            "rejected",
            None,
            "bus-01",
            Some("invalid"),
            Utc.with_ymd_and_hms(2026, 7, 1, 10, 0, 0).unwrap(),
            None,
        )
        .await;
    let reply = staff.list("").await;
    assert_eq!(
        reply.json["items"][0]["occurred_at_local"],
        "2026-07-01T11:00:00+01:00"
    );
}

#[sqlx::test]
async fn a_rescan_names_what_it_repeats_and_no_item_holds_personal_data(pool: PgPool) {
    let staff = staff(&pool).await;
    let rows = a_day(&staff).await;
    let reply = staff.list("?kind=rescan").await;
    assert_eq!(ids(&reply), vec![rows[1]]);
    assert_eq!(reply.json["items"][0]["of_validation_id"], rows[0]);

    let everything = staff.list("?limit=200").await.json.to_string();
    for forbidden in [
        "owner@example.com",
        "account",
        "token",
        "fingerprint",
        "password",
    ] {
        assert!(
            !everything.contains(forbidden),
            "no `{forbidden}` in the list"
        );
    }
}

#[sqlx::test]
async fn every_filter_narrows_and_they_combine(pool: PgPool) {
    let staff = staff(&pool).await;
    let r = a_day(&staff).await;
    let (first, rescan, transfer, expired, invalid_1, invalid_2) =
        (r[0], r[1], r[2], r[3], r[4], r[5]);
    let ticket = staff.ticket.id;

    assert_eq!(
        ids(&staff.list("?outcome=accepted").await),
        vec![transfer, rescan, first]
    );
    assert_eq!(
        ids(&staff.list("?outcome=rejected").await),
        vec![invalid_2, invalid_1, expired]
    );
    assert_eq!(
        ids(&staff.list("?reason=invalid").await),
        vec![invalid_2, invalid_1]
    );
    assert_eq!(ids(&staff.list("?reason=expired").await), vec![expired]);
    assert_eq!(ids(&staff.list("?kind=transfer").await), vec![transfer]);
    assert_eq!(
        ids(&staff.list(&format!("?ticket_id={ticket}")).await),
        vec![transfer, rescan, first]
    );
    assert_eq!(
        ids(&staff.list("?bus_id=bus-02").await),
        vec![expired, transfer]
    );
    // from is inclusive and to is exclusive
    assert_eq!(
        ids(&staff
            .list("?from=2026-11-16T09:01:00Z&to=2026-11-16T11:00:00Z")
            .await),
        vec![expired, transfer, rescan]
    );
    assert_eq!(
        ids(&staff
            .list("?from=2026-11-16T09:30:00Z&to=2026-11-16T10:00:00Z")
            .await),
        vec![transfer],
        "to is exclusive: 10:00 is out"
    );
    // combined
    assert_eq!(
        ids(&staff
            .list("?outcome=rejected&bus_id=bus-01&from=2026-11-16T11:30:00Z")
            .await),
        vec![invalid_2]
    );
    // a filter that matches nothing is an empty page, not an error
    let none = staff.list("?reason=used").await;
    assert_eq!(none.status, StatusCode::OK);
    assert_eq!(none.json["items"].as_array().unwrap().len(), 0);
    // a `+` in a query string decodes to a space; it is read as the plus of the offset it was
    let local = staff
        .list("?from=2026-11-16T10:00:00+01:00&to=2026-11-16T12:00:00+01:00")
        .await;
    assert_eq!(local.status, StatusCode::OK, "{}", local.json);
    // 10:00+01:00 to 12:00+01:00 is 09:00Z to 11:00Z; read as UTC it would be a different set
    assert_eq!(ids(&local), vec![expired, transfer, rescan, first]);
}

#[sqlx::test]
async fn paging_is_bounded_and_a_cursor_stays_correct_while_rows_are_inserted(pool: PgPool) {
    let staff = staff(&pool).await;
    let mut inserted = Vec::new();
    for n in 0..60 {
        inserted.push(
            staff
                .row(
                    "rejected",
                    None,
                    "bus-01",
                    Some("invalid"),
                    at(16, 8, 0) + Duration::minutes(n),
                    None,
                )
                .await,
        );
    }
    let default = staff.list("").await;
    assert_eq!(ids(&default).len(), 50, "the default page is 50");
    assert!(default.json["next_cursor"].is_string());

    let first = staff.list("?limit=10").await;
    assert_eq!(
        ids(&first),
        inserted.iter().rev().take(10).copied().collect::<Vec<_>>()
    );
    let cursor = first.json["next_cursor"].as_str().unwrap().to_owned();
    // rows arrive between the pages; the second page is still the next older rows
    for _ in 0..5 {
        staff
            .row(
                "rejected",
                None,
                "bus-01",
                Some("invalid"),
                at(17, 8, 0),
                None,
            )
            .await;
    }
    let second = staff.list(&format!("?limit=10&cursor={cursor}")).await;
    assert_eq!(
        ids(&second),
        inserted
            .iter()
            .rev()
            .skip(10)
            .take(10)
            .copied()
            .collect::<Vec<_>>(),
        "no skipped and no repeated row"
    );
    // walking to the end visits every row exactly once and the last page has no cursor
    let mut seen = ids(&first);
    let mut next = Some(cursor);
    while let Some(cursor) = next {
        let page = staff.list(&format!("?limit=25&cursor={cursor}")).await;
        seen.extend(ids(&page));
        next = page.json["next_cursor"].as_str().map(str::to_owned);
    }
    let mut sorted = seen.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), seen.len(), "no row twice");
    assert_eq!(seen.len(), 60);
}

#[sqlx::test]
async fn every_bad_parameter_is_refused_naming_it(pool: PgPool) {
    let staff = staff(&pool).await;
    a_day(&staff).await;
    let cases = [
        ("limit=0", "limit"),
        ("limit=201", "limit"),
        ("limit=abc", "limit"),
        ("limit=10&limit=20", "limit"),
        ("outcome=maybe", "outcome"),
        ("reason=late", "reason"),
        ("kind=journey", "kind"),
        ("ticket_id=nope", "ticket_id"),
        ("bus_id=", "bus_id"),
        ("from=yesterday", "from"),
        ("to=2026-11-16", "to"),
        ("from=2026-11-16T12:00:00Z&to=2026-11-16T12:00:00Z", "to"),
        ("from=2026-11-16T12:00:00Z&to=2026-11-16T11:00:00Z", "to"),
        ("cursor=bogus", "cursor"),
        ("colour=red", "colour"),
    ];
    for (query, named) in cases {
        let reply = staff.list(&format!("?{query}")).await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{query}");
        assert_eq!(reply.json["error"], "invalid_request", "{query}");
        assert!(
            reply.json["message"].as_str().unwrap().contains(named),
            "{query}: {}",
            reply.json
        );
    }
    let longest = "b".repeat(65);
    assert_eq!(
        staff.list(&format!("?bus_id={longest}")).await.status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
}

#[sqlx::test]
async fn the_statistics_count_journeys_rescans_and_each_rejection_reason(pool: PgPool) {
    let staff = staff(&pool).await;
    a_day(&staff).await;
    staff
        .row(
            "rejected",
            Some(staff.other_ticket.id),
            "bus-01",
            Some("used"),
            at(16, 13, 0),
            None,
        )
        .await;
    // outside the period: the day before and the day after
    staff
        .row(
            "first",
            Some(staff.ticket.id),
            "bus-01",
            None,
            at(15, 23, 59),
            None,
        )
        .await;
    staff
        .row(
            "rejected",
            None,
            "bus-01",
            Some("unknown"),
            at(17, 0, 0),
            None,
        )
        .await;

    let reply = staff
        .stats("?from=2026-11-16T00:00:00Z&to=2026-11-17T00:00:00Z")
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
    let stats: ValidationStats = serde_json::from_value(reply.json.clone()).unwrap();
    assert_eq!((stats.first, stats.transfer, stats.rescan), (1, 1, 1));
    assert_eq!(
        stats.journeys, 2,
        "journeys are first plus transfer; the rescan is not one"
    );
    assert_eq!(
        (
            stats.rejected.expired,
            stats.rejected.used,
            stats.rejected.invalid,
            stats.rejected.unknown
        ),
        (1, 1, 2, 0),
        "the unknown row is after the period (to is exclusive)"
    );
    assert_eq!(stats.from, at(16, 0, 0));
    assert_eq!(
        stats.to,
        Utc.with_ymd_and_hms(2026, 11, 17, 0, 0, 0).unwrap()
    );
}

#[sqlx::test]
async fn the_statistics_period_is_required_ordered_and_at_most_31_days(pool: PgPool) {
    let staff = staff(&pool).await;
    for query in [
        "",
        "?from=2026-11-16T00:00:00Z",
        "?to=2026-11-17T00:00:00Z",
        "?from=2026-11-17T00:00:00Z&to=2026-11-16T00:00:00Z",
        "?from=2026-11-01T00:00:00Z&to=2026-12-02T00:00:01Z",
        "?from=2026-11-16T00:00:00Z&to=2026-11-17T00:00:00Z&limit=5",
    ] {
        let reply = staff.stats(query).await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{query:?}");
        assert_eq!(reply.json["error"], "invalid_request", "{query:?}");
    }
    // exactly 31 days is allowed
    let ok = staff
        .stats("?from=2026-11-01T00:00:00Z&to=2026-12-02T00:00:00Z")
        .await;
    assert_eq!(ok.status, StatusCode::OK, "{}", ok.json);
    assert_eq!(ok.json["journeys"], 0);
}

#[sqlx::test]
async fn real_validations_show_up_in_the_history(pool: PgPool) {
    let staff = staff(&pool).await;
    let accepted = validate(
        &staff.api,
        "validator-key-1",
        Uuid::new_v4(),
        &token_for(&staff.ticket),
    )
    .await;
    let rejected = validate(&staff.api, "validator-key-1", Uuid::new_v4(), "not-a-token").await;
    let reply = staff.list("").await;
    assert_eq!(
        ids(&reply),
        vec![
            rejected.json["validation_id"].as_i64().unwrap(),
            accepted.json["validation_id"].as_i64().unwrap()
        ]
    );
    let page: ValidationPage = serde_json::from_value(reply.json).unwrap();
    assert_eq!(page.items[1].kind, ValidationKind::First);
    assert_eq!(count(&pool, "SELECT count(*) FROM validations").await, 2);
}
