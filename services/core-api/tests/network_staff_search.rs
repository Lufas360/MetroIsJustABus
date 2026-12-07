//! 010c producer acceptance (FR-36, FR-43). Exercises the real registered HTTP routes.
mod common;

use axum::http::StatusCode;
use common::{Api, Reply, bearer, count, insert_account, insert_device, insert_key, now, state};
use contracts::auth::{DeviceType, Role};
use core_api::bootstrap::DEV_SESSION_SECRET;
use platform::auth::issue_session;
use serde_json::json;
use sqlx::PgPool;

const COLLECTIONS: [(&str, &str, &str); 5] = [
    ("lines", "lines", "U3"),
    ("stops", "stops", "u3-a"),
    ("variants", "route_variants", "U3-out"),
    ("timetables", "timetables", "U3.wd.official"),
    ("trips", "planned_trips", "U3-out.wd.1"),
];

async fn search(api: &Api, kind: &str, query: &str, token: &str) -> Reply {
    api.get(
        &format!("/api/v1/admin/{kind}{query}"),
        &[("authorization", token)],
    )
    .await
}

fn assert_error(reply: &Reply, status: StatusCode, code: &str) {
    assert_eq!(reply.status, status, "{}", reply.json);
    assert_eq!(reply.json["error"], code);
    assert!(reply.json.get("items").is_none());
    assert_eq!(reply.headers["cache-control"], "no-store");
}

#[sqlx::test]
async fn role_and_session_checks_precede_query_validation(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    let admin = insert_account(&pool, "admin@example.com", Role::Admin, "long password").await;
    let operator = insert_account(
        &pool,
        "operator@example.com",
        Role::Operator,
        "long password",
    )
    .await;
    let passenger =
        insert_account(&pool, "pass@example.com", Role::Passenger, "long password").await;
    let expired = issue_session(
        DEV_SESSION_SECRET.as_bytes(),
        admin,
        Role::Admin,
        now() - 7200,
    )
    .unwrap();
    let expired = format!("Bearer {expired}");
    let passenger = bearer(passenger, Role::Passenger);
    let admin = bearer(admin, Role::Admin);
    let operator = bearer(operator, Role::Operator);
    insert_device(&pool, "bus", DeviceType::Bus).await;
    insert_device(&pool, "validator", DeviceType::Validator).await;
    let bus = "a-long-bus-device-key-for-staff-search";
    let validator = "a-long-validator-device-key-for-staff-search";
    insert_key(&pool, "bus", bus).await;
    insert_key(&pool, "validator", validator).await;

    for (kind, _, _) in COLLECTIONS {
        let path = format!("/api/v1/admin/{kind}?limit=0");
        for (credentials, status, code) in [
            (vec![], StatusCode::UNAUTHORIZED, "unauthenticated"),
            (
                vec![("authorization", "Bearer invalid")],
                StatusCode::UNAUTHORIZED,
                "unauthenticated",
            ),
            (
                vec![("authorization", expired.as_str())],
                StatusCode::UNAUTHORIZED,
                "unauthenticated",
            ),
            (
                vec![("authorization", passenger.as_str())],
                StatusCode::FORBIDDEN,
                "forbidden",
            ),
            (
                vec![("x-device-key", bus)],
                StatusCode::FORBIDDEN,
                "forbidden",
            ),
            (
                vec![("x-device-key", validator)],
                StatusCode::FORBIDDEN,
                "forbidden",
            ),
            (
                vec![("authorization", admin.as_str())],
                StatusCode::BAD_REQUEST,
                "invalid_query",
            ),
            (
                vec![("authorization", operator.as_str())],
                StatusCode::BAD_REQUEST,
                "invalid_query",
            ),
        ] {
            assert_error(&api.get(&path, &credentials).await, status, code);
        }
        assert_error(
            &search(&api, kind, "", &admin).await,
            StatusCode::SERVICE_UNAVAILABLE,
            "network_not_loaded",
        );
    }
    common::live::load_network(&pool).await;
    for (kind, _, _) in COLLECTIONS {
        assert_eq!(
            search(&api, kind, "", &operator).await.status,
            StatusCode::OK
        );
        assert_eq!(search(&api, kind, "", &admin).await.status, StatusCode::OK);
    }
}

#[sqlx::test]
async fn pages_cover_each_stored_id_and_retired_or_unlisted_records(pool: PgPool) {
    common::live::load_network(&pool).await;
    let operator = insert_account(
        &pool,
        "operator@example.com",
        Role::Operator,
        "long password",
    )
    .await;
    let auth = bearer(operator, Role::Operator);
    let api = Api::new(state(pool.clone()));
    // Model retained items including descendants of a retired parent. Search status always
    // describes the listed row. Each fixture keeps its foreign keys and can be opened by ID.
    for (_, table, retired) in COLLECTIONS {
        sqlx::query(&format!(
            "UPDATE {table} SET in_service = false WHERE id = $1"
        ))
        .bind(retired)
        .execute(&pool)
        .await
        .unwrap();
    }
    sqlx::raw_sql(
        "INSERT INTO timetables (id,line_id,day_type,kind,valid_from,source_record_id,origin)
         VALUES ('future-empty','S1','saturday','derived','2035-01-01','netex-metro-mondego','staff'),
                ('inactive-derived','S1','working_day','derived','2026-09-10','netex-metro-mondego','staff');
         INSERT INTO planned_trips (id,timetable_id,variant_id,origin)
         VALUES ('inactive-trip','inactive-derived','S1-out','staff');
         INSERT INTO stop_times (planned_trip_id,position,stop_id,elapsed_seconds)
         SELECT 'inactive-trip',position,stop_id,elapsed_seconds
         FROM stop_times WHERE planned_trip_id = 'S1-out.wd.1';
         UPDATE stops SET name = 'Estação 100%_local' WHERE id = 'hub';",
    )
    .execute(&pool)
    .await
    .unwrap();

    let audit_before = count(&pool, "SELECT count(*) FROM audit_log").await;
    let edits_before = count(&pool, "SELECT count(*) FROM network_edits").await;
    let outbox_before = count(&pool, "SELECT count(*) FROM outbox").await;
    for (kind, table, retired) in COLLECTIONS {
        let expected = sqlx::query_scalar::<_, String>(&format!(
            "SELECT id FROM {table} ORDER BY id COLLATE \"C\""
        ))
        .fetch_all(&pool)
        .await
        .unwrap();
        let mut ids = Vec::new();
        let mut suffix = "?limit=2".to_owned();
        loop {
            let response = search(&api, kind, &suffix, &auth).await;
            assert_eq!(response.status, StatusCode::OK, "{kind}: {}", response.json);
            assert_eq!(response.headers["cache-control"], "no-store");
            let items = response.json["items"].as_array().unwrap();
            assert!(items.len() <= 2);
            let extra_fields: &[&str] = match kind {
                "lines" => &["code", "name"],
                "stops" => &["name"],
                "variants" => &["line_id", "line_code", "line_name", "direction"],
                "timetables" => &[
                    "line_id",
                    "line_code",
                    "line_name",
                    "day_type",
                    "timetable_kind",
                    "valid_from",
                ],
                "trips" => &[
                    "line_id",
                    "line_code",
                    "line_name",
                    "day_type",
                    "timetable_kind",
                    "timetable_id",
                    "variant_id",
                ],
                _ => unreachable!(),
            };
            for item in items {
                assert_eq!(item.as_object().unwrap().len(), extra_fields.len() + 3);
                assert!(extra_fields.iter().all(|field| item[*field].is_string()));
                assert!(item["in_service"].is_boolean() && item["origin"].is_string());
                ids.push(item["id"].as_str().unwrap().to_owned());
            }
            assert!(ids.len() <= expected.len());
            let Some(cursor) = response.json["next_cursor"].as_str() else {
                break;
            };
            suffix = format!("?limit=2&cursor={cursor}");
        }
        assert_eq!(ids, expected);
        let response = search(&api, kind, "?status=retired", &auth).await;
        assert_eq!(response.status, StatusCode::OK);
        let items = response.json["items"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["id"], retired);
        assert_eq!(items[0]["in_service"], false);
        let detail = api
            .get(
                &format!("/api/v1/admin/{kind}/{retired}"),
                &[("authorization", &auth)],
            )
            .await;
        assert_eq!(detail.status, StatusCode::OK, "{kind}: {}", detail.json);
        assert_eq!(detail.json["in_service"], false);
    }

    let response = search(
        &api,
        "timetables",
        "?timetable_kind=derived&day_type=saturday&q=line+s1",
        &auth,
    )
    .await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.json);
    assert_eq!(
        response.json["items"],
        json!([{
            "id":"future-empty","line_id":"S1","line_name":"Line S1","line_code":"S1",
            "day_type":"saturday","timetable_kind":"derived","valid_from":"2035-01-01",
            "in_service":true,"origin":"staff"
        }])
    );
    let response = search(
        &api,
        "trips",
        "?timetable_kind=derived&day_type=working_day&q=s1-out",
        &auth,
    )
    .await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["items"][0]["id"], "inactive-trip");
    let response = search(&api, "trips", "?status=in_service&q=Line+U3", &auth).await;
    assert_eq!(response.status, StatusCode::OK);
    assert!(
        response.json["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["timetable_id"] == "U3.wd.official")
    );
    let response = search(&api, "stops", "?q=++ESTA%C3%87%C3%83O+100%25%5F++", &auth).await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["items"][0]["id"], "hub");
    assert_eq!(
        search(&api, "stops", "?q=estacao", &auth).await.json,
        json!({"items":[],"next_cursor":null})
    );
    assert_eq!(
        search(&api, "stops", "?q=%25absent", &auth).await.json,
        json!({"items":[],"next_cursor":null})
    );

    let public = api.get("/api/v1/lines", &[]).await;
    assert_eq!(public.status, StatusCode::OK);
    assert!(
        !public
            .json
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == "U3")
    );
    let public = api.get("/api/v1/trips?line=S1&date=2026-12-07", &[]).await;
    assert_eq!(public.status, StatusCode::OK);
    assert!(
        public.json["trips"]
            .as_array()
            .unwrap()
            .iter()
            .all(|trip| trip["planned_trip_id"] != "inactive-trip")
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM audit_log").await,
        audit_before
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM network_edits").await,
        edits_before
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM outbox").await,
        outbox_before
    );
}

#[sqlx::test]
async fn query_and_cursor_validation_and_store_recovery(pool: PgPool) {
    common::live::load_network(&pool).await;
    let operator = insert_account(
        &pool,
        "operator@example.com",
        Role::Operator,
        "long password",
    )
    .await;
    let auth = bearer(operator, Role::Operator);
    let api = Api::new(state(pool.clone()));
    for query in [
        "?status=invalid",
        "?limit=101",
        "?limit=1&limit=2",
        "?q=",
        "?q=+%20",
        "?q=a&q=b",
        "?unknown=1",
        "?day_type=working_day",
        "?timetable_kind=official",
        "?cursor=bad",
        "?q=%00",
        "?q=%XX",
        "?q=%FF",
    ] {
        assert_error(
            &search(&api, "lines", query, &auth).await,
            StatusCode::BAD_REQUEST,
            "invalid_query",
        );
    }
    for query in [
        format!("?q={}", "x".repeat(101)),
        format!("?cursor={}", "A".repeat(1025)),
    ] {
        assert_error(
            &search(&api, "lines", &query, &auth).await,
            StatusCode::BAD_REQUEST,
            "invalid_query",
        );
    }
    let first = search(&api, "lines", "?q=+Line+&limit=1", &auth).await;
    let cursor = first.json["next_cursor"].as_str().unwrap();
    for (kind, query) in [
        ("lines", format!("?q=Line&status=retired&cursor={cursor}")),
        ("lines", format!("?q=Other&cursor={cursor}")),
        ("stops", format!("?q=Line&cursor={cursor}")),
    ] {
        assert_error(
            &search(&api, kind, &query, &auth).await,
            StatusCode::BAD_REQUEST,
            "invalid_query",
        );
    }
    let normalized = format!("?q=Line&status=all&limit=2&cursor={cursor}");
    assert_eq!(
        search(&api, "lines", &normalized, &auth).await.json["items"][0]["id"],
        "S2"
    );

    sqlx::query("ALTER TABLE lines RENAME TO unavailable_lines")
        .execute(&pool)
        .await
        .unwrap();
    assert_error(
        &search(&api, "lines", &normalized, &auth).await,
        StatusCode::SERVICE_UNAVAILABLE,
        "database_unavailable",
    );
    sqlx::query("ALTER TABLE unavailable_lines RENAME TO lines")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        search(&api, "lines", &normalized, &auth).await.json["items"][0]["id"],
        "S2"
    );
}
