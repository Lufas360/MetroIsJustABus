//! US2: the administrator lists entries newest first, filtered and paged, with times in
//! Europe/Lisbon (AUD-007, AUD-009; SC-002).

mod common;

use std::time::{Duration, Instant};

use axum::http::StatusCode;
use chrono::{DateTime, TimeZone, Utc};
use common::{Api, Reply, audit_rows, bearer, insert_account, insert_device, state};
use contracts::auth::{DeviceType, Role, SecurityEvent};
use core_api::{audit::PgAuditSink, security_events::emit_event};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

const PASSWORD: &str = "a long staff password";

fn at(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(y, mo, d, h, mi, s).unwrap()
}

async fn record(pool: &PgPool, event: SecurityEvent) {
    let mut tx = pool.begin().await.unwrap();
    emit_event(&PgAuditSink, &mut tx, event).await.unwrap();
    tx.commit().await.unwrap();
}

struct Setup {
    api: Api,
    auth: String,
}

async fn setup(pool: &PgPool) -> Setup {
    let admin = insert_account(pool, "reader@example.com", Role::Admin, PASSWORD).await;
    Setup {
        api: Api::new(state(pool.clone())),
        auth: bearer(admin, Role::Admin),
    }
}

impl Setup {
    async fn list(&self, query: &str) -> Reply {
        let path = if query.is_empty() {
            "/api/v1/admin/audit".to_owned()
        } else {
            format!("/api/v1/admin/audit?{query}")
        };
        self.api.get(&path, &[("authorization", &self.auth)]).await
    }
}

fn ids(reply: &Reply) -> Vec<i64> {
    reply.json["items"]
        .as_array()
        .unwrap_or_else(|| panic!("no items in {}", reply.json))
        .iter()
        .map(|item| item["id"].as_i64().unwrap())
        .collect()
}

/// Six entries from two administrators, a failed sign-in and a passenger, one per day, oldest
/// first. Returns the ids in that order and the two administrator ids.
async fn six_entries(pool: &PgPool) -> (Vec<i64>, Uuid, Uuid) {
    let (a, b) = (Uuid::from_u128(0xa1), Uuid::from_u128(0xb2));
    let key = Uuid::from_u128(0x4e7);
    let events = [
        SecurityEvent::device_registered(a, "bus-01", DeviceType::Bus, "Bus 01")
            .at(at(2026, 11, 1, 10, 0, 0)),
        SecurityEvent::device_registered(b, "bus-02", DeviceType::Bus, "Bus 02")
            .at(at(2026, 11, 2, 10, 0, 0)),
        SecurityEvent::device_disabled(a, "bus-01").at(at(2026, 11, 3, 10, 0, 0)),
        SecurityEvent::device_key_issued(b, "bus-02", key, "mk_AbCdE")
            .at(at(2026, 11, 4, 10, 0, 0)),
        SecurityEvent::sign_in_failed("email#00112233445566778899aabbccddeeff", None)
            .at(at(2026, 11, 5, 10, 0, 0)),
        SecurityEvent::sign_in(Uuid::from_u128(0xc3), Role::Passenger)
            .at(at(2026, 11, 6, 10, 0, 0)),
    ];
    for event in events {
        record(pool, event).await;
    }
    let ids = audit_rows(pool).await.into_iter().map(|r| r.id).collect();
    (ids, a, b)
}

#[sqlx::test]
async fn the_log_is_listed_newest_first_with_every_part_of_an_entry(pool: PgPool) {
    let s = setup(&pool).await;
    let (all, a, _) = six_entries(&pool).await;
    let reply = s.list("").await;
    assert_eq!(reply.status, StatusCode::OK);
    let expected: Vec<i64> = all.iter().rev().copied().collect();
    assert_eq!(ids(&reply), expected);
    assert!(
        reply.json.get("next_cursor").is_none(),
        "one page holds them all"
    );

    let oldest = &reply.json["items"][5];
    assert_eq!(oldest["kind"], "device_registered");
    assert_eq!(oldest["occurred_at"], "2026-11-01T10:00:00Z");
    assert_eq!(oldest["occurred_at_local"], "2026-11-01T10:00:00+00:00");
    assert_eq!(
        oldest["actor"],
        json!({"kind": "account", "id": a.to_string(), "role": "admin"})
    );
    assert_eq!(oldest["subject"], json!({"kind": "device", "id": "bus-01"}));
    assert_eq!(
        oldest["after"],
        json!({"device_type": "bus", "name": "Bus 01"})
    );
    assert!(oldest.get("before").is_none());
    assert!(oldest.get("address").is_none());
}

#[sqlx::test]
async fn each_filter_alone_and_together_returns_exactly_the_expected_entries(pool: PgPool) {
    let s = setup(&pool).await;
    let (all, a, b) = six_entries(&pool).await;
    let newest_first =
        |picks: &[usize]| -> Vec<i64> { picks.iter().rev().map(|i| all[*i]).collect() };

    let by_actor = s.list(&format!("actor={a}")).await;
    assert_eq!(ids(&by_actor), newest_first(&[0, 2]));
    let by_subject = s.list("subject=bus-02").await;
    assert_eq!(ids(&by_subject), newest_first(&[1]));
    let by_kind = s.list("kind=device_registered").await;
    assert_eq!(ids(&by_kind), newest_first(&[0, 1]));
    let by_fingerprint = s
        .list("actor=email%2300112233445566778899aabbccddeeff")
        .await;
    assert_eq!(ids(&by_fingerprint), newest_first(&[4]));

    // `from` is inclusive and `to` is exclusive.
    let range = s
        .list("from=2026-11-02T10:00:00Z&to=2026-11-04T10:00:00Z")
        .await;
    assert_eq!(ids(&range), newest_first(&[1, 2]));
    let from_only = s.list("from=2026-11-05T10:00:00Z").await;
    assert_eq!(ids(&from_only), newest_first(&[4, 5]));
    let to_only = s.list("to=2026-11-02T10:00:00Z").await;
    assert_eq!(ids(&to_only), newest_first(&[0]));
    // An offset gives the same instants (the `+` is percent-encoded here and bare below).
    let with_offset = s
        .list("from=2026-11-02T11:00:00%2B01:00&to=2026-11-04T11:00:00%2B01:00")
        .await;
    assert_eq!(ids(&with_offset), newest_first(&[1, 2]));
    let bare_plus = s
        .list("from=2026-11-02T11:00:00+01:00&to=2026-11-04T11:00:00+01:00")
        .await;
    assert_eq!(ids(&bare_plus), newest_first(&[1, 2]));

    let together = s
        .list(&format!(
            "actor={b}&kind=device_key_issued&from=2026-11-04T00:00:00Z"
        ))
        .await;
    assert_eq!(ids(&together), newest_first(&[3]));
    let everything = s
        .list(&format!("actor={a}&subject=bus-01&kind=device_disabled&from=2026-11-03T00:00:00Z&to=2026-11-04T00:00:00Z"))
        .await;
    assert_eq!(ids(&everything), newest_first(&[2]));
    let contradictory = s.list(&format!("actor={b}&kind=device_disabled")).await;
    assert_eq!(contradictory.status, StatusCode::OK);
    assert!(ids(&contradictory).is_empty());
    assert!(contradictory.json.get("next_cursor").is_none());
}

#[sqlx::test]
async fn a_filter_that_matches_nothing_is_an_empty_page_not_an_error(pool: PgPool) {
    let s = setup(&pool).await;
    let empty = s.list("").await;
    assert_eq!(empty.status, StatusCode::OK);
    assert_eq!(empty.json, json!({"items": []}));
    six_entries(&pool).await;
    let none = s.list("subject=no-such-thing").await;
    assert_eq!(none.status, StatusCode::OK);
    assert_eq!(none.json, json!({"items": []}));
}

#[sqlx::test]
async fn invalid_filters_are_refused_naming_the_parameter(pool: PgPool) {
    let s = setup(&pool).await;
    six_entries(&pool).await;
    for (query, name) in [
        ("kind=made_up", "kind"),
        ("from=yesterday", "from"),
        ("to=2026-11-12", "to"),
        ("from=2026-11-04T00:00:00Z&to=2026-11-03T00:00:00Z", "to"),
        ("limit=0", "limit"),
        ("limit=201", "limit"),
        ("limit=many", "limit"),
        ("cursor=not-issued-here", "cursor"),
        ("actor=", "actor"),
        ("colour=red", "colour"),
        ("kind=sign_in&kind=sign_in_failed", "kind"),
    ] {
        let reply = s.list(query).await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{query}");
        assert_eq!(reply.json["error"], "invalid_request", "{query}");
        assert!(
            reply.json["message"].as_str().unwrap().contains(name),
            "{query}: {}",
            reply.json
        );
    }
}

#[sqlx::test]
async fn paging_returns_each_entry_once_while_others_are_being_added(pool: PgPool) {
    let s = setup(&pool).await;
    for n in 0..95 {
        record(
            &pool,
            SecurityEvent::device_disabled(Uuid::from_u128(1), &format!("bus-{n}")),
        )
        .await;
    }
    let committed_before: Vec<i64> = audit_rows(&pool).await.into_iter().map(|r| r.id).collect();
    assert_eq!(committed_before.len(), 95);

    // New entries keep arriving while the pages are read.
    let writer = {
        let pool = pool.clone();
        tokio::spawn(async move {
            for n in 0..40 {
                record(
                    &pool,
                    SecurityEvent::device_disabled(Uuid::from_u128(2), &format!("new-{n}")),
                )
                .await;
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
    };
    let mut seen: Vec<i64> = Vec::new();
    let mut cursor: Option<String> = None;
    let mut pages = 0;
    loop {
        let query = match &cursor {
            Some(cursor) => format!("limit=20&cursor={cursor}"),
            None => "limit=20".to_owned(),
        };
        let reply = s.list(&query).await;
        assert_eq!(reply.status, StatusCode::OK);
        seen.extend(ids(&reply));
        pages += 1;
        assert!(ids(&reply).len() <= 20);
        match reply.json.get("next_cursor").and_then(Value::as_str) {
            Some(next) => cursor = Some(next.to_owned()),
            None => break,
        }
        assert!(pages < 20, "the traversal must end");
        tokio::task::yield_now().await;
    }
    writer.await.unwrap();

    let mut sorted = seen.clone();
    sorted.sort_unstable_by(|x, y| y.cmp(x));
    assert_eq!(seen, sorted, "strictly newest first across pages");
    let mut unique = seen.clone();
    unique.dedup();
    assert_eq!(unique.len(), seen.len(), "no entry is repeated");
    for id in &committed_before {
        assert!(
            seen.contains(id),
            "entry {id} committed before the traversal was skipped"
        );
    }
    assert!(pages >= 5);
}

#[sqlx::test]
async fn labels_show_staff_emails_and_device_names_and_never_a_passengers_email(pool: PgPool) {
    let s = setup(&pool).await;
    let staff = insert_account(&pool, "staff.member@example.com", Role::Operator, PASSWORD).await;
    let passenger = insert_account(&pool, "pat@example.com", Role::Passenger, PASSWORD).await;
    insert_device(&pool, "bus-01", DeviceType::Bus).await;
    record(&pool, SecurityEvent::sign_in(staff, Role::Operator)).await;
    record(&pool, SecurityEvent::sign_in(passenger, Role::Passenger)).await;
    record(
        &pool,
        SecurityEvent::account_disabled(Uuid::from_u128(9), staff),
    )
    .await;
    record(&pool, SecurityEvent::device_disabled(staff, "bus-01")).await;
    record(
        &pool,
        SecurityEvent::sign_in_failed("email#abc", Some(passenger)),
    )
    .await;
    record(
        &pool,
        SecurityEvent::account_created(None, staff, Role::Operator),
    )
    .await;

    let reply = s.list("").await;
    let items = reply.json["items"].as_array().unwrap();
    let by_kind = |kind: &str| {
        items
            .iter()
            .filter(|i| i["kind"] == kind)
            .collect::<Vec<_>>()
    };

    let staff_sign_in = by_kind("sign_in")
        .into_iter()
        .find(|i| i["actor"]["id"] == staff.to_string())
        .unwrap();
    assert_eq!(staff_sign_in["actor"]["label"], "staff.member@example.com");
    assert_eq!(
        staff_sign_in["subject"]["label"],
        "staff.member@example.com"
    );
    let passenger_sign_in = by_kind("sign_in")
        .into_iter()
        .find(|i| i["actor"]["id"] == passenger.to_string())
        .unwrap();
    assert!(passenger_sign_in["actor"].get("label").is_none());
    assert!(passenger_sign_in["subject"].get("label").is_none());
    assert_eq!(by_kind("device_disabled")[0]["subject"]["label"], "bus-01");
    assert_eq!(
        by_kind("account_disabled")[0]["subject"]["label"],
        "staff.member@example.com"
    );
    assert!(
        by_kind("account_disabled")[0]["actor"]
            .get("label")
            .is_none(),
        "an account that does not exist has no label"
    );

    let failed = by_kind("sign_in_failed")[0];
    assert_eq!(
        failed["actor"],
        json!({"kind": "email_fingerprint", "id": "email#abc"})
    );
    assert!(
        failed["subject"].get("label").is_none(),
        "a passenger's email is never a label"
    );

    let system = by_kind("account_created")[0];
    assert_eq!(system["actor"], json!({"kind": "system"}));
    assert!(!reply.json.to_string().contains("pat@example.com"));

    // Disabling the account or the device does not remove what the entries show.
    sqlx::query("UPDATE accounts SET disabled_at = now() WHERE id = $1")
        .bind(staff)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE devices SET disabled_at = now()")
        .execute(&pool)
        .await
        .unwrap();
    let after = s.list("").await;
    assert_eq!(after.json, reply.json);
}

#[sqlx::test]
async fn local_times_follow_the_lisbon_clock_on_both_sides_of_each_change(pool: PgPool) {
    let s = setup(&pool).await;
    let admin = Uuid::from_u128(1);
    let instants = [
        (at(2026, 3, 29, 0, 59, 59), "2026-03-29T00:59:59+00:00"),
        (at(2026, 3, 29, 1, 0, 0), "2026-03-29T02:00:00+01:00"),
        (at(2026, 10, 25, 0, 59, 59), "2026-10-25T01:59:59+01:00"),
        (at(2026, 10, 25, 1, 0, 0), "2026-10-25T01:00:00+00:00"),
        (at(2026, 12, 25, 12, 0, 0), "2026-12-25T12:00:00+00:00"),
        (at(2026, 7, 14, 12, 0, 0), "2026-07-14T13:00:00+01:00"),
    ];
    for (instant, _) in &instants {
        record(
            &pool,
            SecurityEvent::device_disabled(admin, "bus-01").at(*instant),
        )
        .await;
    }
    let reply = s.list("").await;
    for (instant, local) in instants {
        let found = reply.json["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| {
                i["occurred_at"] == instant.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
            })
            .unwrap_or_else(|| panic!("no entry at {instant}"));
        assert_eq!(found["occurred_at_local"], local);
    }

    // A filter taken in Lisbon time lands on the same instants: 02:00+01:00 is 01:00Z.
    let around = s
        .list("from=2026-03-29T02:00:00%2B01:00&to=2026-03-29T02:00:01%2B01:00")
        .await;
    assert_eq!(around.json["items"].as_array().unwrap().len(), 1);
    assert_eq!(
        around.json["items"][0]["occurred_at_local"],
        "2026-03-29T02:00:00+01:00"
    );
}

#[sqlx::test]
async fn the_first_page_is_fast_with_a_hundred_thousand_entries(pool: PgPool) {
    let s = setup(&pool).await;
    // 100,000 entries from 50 actors and four kinds over about two years.
    sqlx::query(
        "INSERT INTO audit_log (occurred_at, kind, actor_kind, actor_id, actor_role, subject_kind, subject_id, after)
         SELECT timestamptz '2025-01-01 00:00:00+00' + n * interval '10 minutes',
                (ARRAY['device_registered', 'device_disabled', 'account_disabled', 'sign_in'])[1 + n % 4],
                'account', (md5('actor-' || (n % 50)))::uuid::text, 'admin', 'device', 'bus-' || (n % 200),
                jsonb_build_object('n', n)
         FROM generate_series(1, 100000) AS n",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("ANALYZE audit_log")
        .execute(&pool)
        .await
        .unwrap();
    let actor_seven: String = sqlx::query_scalar("SELECT 'actor=' || (md5('actor-7'))::uuid::text")
        .fetch_one(&pool)
        .await
        .unwrap();

    let mut timings: Vec<(&str, Duration)> = Vec::new();
    for (name, query) in [
        ("unfiltered", ""),
        ("by actor", actor_seven.as_str()),
        ("by subject", "subject=bus-9"),
        ("by kind", "kind=sign_in"),
        (
            "by time",
            "from=2026-06-01T00:00:00Z&to=2026-06-02T00:00:00Z",
        ),
    ] {
        let mut samples: Vec<Duration> = Vec::new();
        for _ in 0..200 {
            let started = Instant::now();
            let reply = s.list(query).await;
            samples.push(started.elapsed());
            assert_eq!(reply.status, StatusCode::OK);
            assert!(!ids(&reply).is_empty(), "{name}");
        }
        samples.sort();
        let p95 = samples[(samples.len() * 95) / 100 - 1];
        timings.push((name, p95));
    }
    for (name, p95) in &timings {
        eprintln!("SC-002 first page, 100,000 entries, {name}: p95 = {p95:?} over 200 requests");
        assert!(*p95 < Duration::from_millis(500), "{name}: p95 = {p95:?}");
    }
}
