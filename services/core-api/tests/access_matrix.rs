//! US2: the access table is enforced for all five kinds of caller (SC-002, AUTH-003, 007,
//! 008, 010, 014). The expectation per rule is stated here, independent of the handlers;
//! `access::tests` pins the table itself to the matrix document.

mod common;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use common::{Api, SERVICE_TOKEN, bearer, insert_account, insert_device, insert_key, now, state};
use contracts::auth::{Access, DeviceType, Role};
use core_api::{access::TABLE, bootstrap::DEV_SESSION_SECRET};
use platform::auth::issue_session;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Clone, Copy, Debug)]
enum Caller {
    Anonymous,
    Passenger,
    Operator,
    Admin,
    Bus,
    Validator,
}

const CALLERS: [Caller; 6] = [
    Caller::Anonymous,
    Caller::Passenger,
    Caller::Operator,
    Caller::Admin,
    Caller::Bus,
    Caller::Validator,
];

#[derive(Debug, PartialEq, Eq)]
enum Expect {
    /// The route's own response: anything except 401 and 403.
    Served,
    Unauthenticated,
    Forbidden,
}

fn expected(access: Access, caller: Caller) -> Expect {
    let role = match caller {
        Caller::Passenger => Some(Role::Passenger),
        Caller::Operator => Some(Role::Operator),
        Caller::Admin => Some(Role::Admin),
        _ => None,
    };
    let device = match caller {
        Caller::Bus => Some(DeviceType::Bus),
        Caller::Validator => Some(DeviceType::Validator),
        _ => None,
    };
    match access {
        Access::Public => Expect::Served,
        // The service token is never presented by these callers.
        Access::Service => Expect::Unauthenticated,
        _ if matches!(caller, Caller::Anonymous) => Expect::Unauthenticated,
        Access::Account if role.is_some() => Expect::Served,
        Access::Roles(roles) if role.is_some_and(|r| roles.contains(&r)) => Expect::Served,
        Access::Device(types) if device.is_some_and(|d| types.contains(&d)) => Expect::Served,
        _ => Expect::Forbidden,
    }
}

struct Fixture {
    passenger: String,
    operator: String,
    admin: String,
}

const BUS_KEY: &str = "mk_test-bus-key-0000000000000000000000000000";
const VALIDATOR_KEY: &str = "mk_test-validator-key-00000000000000000000";

async fn fixture(pool: &PgPool) -> Fixture {
    let passenger = insert_account(
        pool,
        "passenger@example.com",
        Role::Passenger,
        "a long password",
    )
    .await;
    let operator = insert_account(
        pool,
        "operator@example.com",
        Role::Operator,
        "a long password",
    )
    .await;
    let admin = insert_account(pool, "admin@example.com", Role::Admin, "a long password").await;
    insert_device(pool, "bus-test", DeviceType::Bus).await;
    insert_key(pool, "bus-test", BUS_KEY).await;
    insert_device(pool, "validator-test", DeviceType::Validator).await;
    insert_key(pool, "validator-test", VALIDATOR_KEY).await;
    Fixture {
        passenger: bearer(passenger, Role::Passenger),
        operator: bearer(operator, Role::Operator),
        admin: bearer(admin, Role::Admin),
    }
}

fn credential(fixture: &Fixture, caller: Caller) -> Option<(&'static str, String)> {
    match caller {
        Caller::Anonymous => None,
        Caller::Passenger => Some(("authorization", fixture.passenger.clone())),
        Caller::Operator => Some(("authorization", fixture.operator.clone())),
        Caller::Admin => Some(("authorization", fixture.admin.clone())),
        Caller::Bus => Some(("x-device-key", BUS_KEY.to_owned())),
        Caller::Validator => Some(("x-device-key", VALIDATOR_KEY.to_owned())),
    }
}

fn concrete(path: &str) -> String {
    path.replace("{id}", "x")
        .replace("{dated_trip_id}", "x")
        .replace("{key_id}", &Uuid::nil().to_string())
}

#[sqlx::test]
async fn every_route_answers_every_caller_exactly_as_the_matrix_says(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    let fixture = fixture(&pool).await;
    let mut checked = 0;
    for entry in TABLE {
        for caller in CALLERS {
            let headers: Vec<(&str, String)> = credential(&fixture, caller).into_iter().collect();
            let headers: Vec<(&str, &str)> =
                headers.iter().map(|(n, v)| (*n, v.as_str())).collect();
            let reply = api
                .call(entry.method, &concrete(entry.path), &headers, None)
                .await;
            let outcome = match reply.status {
                StatusCode::UNAUTHORIZED => Expect::Unauthenticated,
                StatusCode::FORBIDDEN => Expect::Forbidden,
                _ => Expect::Served,
            };
            assert_eq!(
                outcome,
                expected(entry.access, caller),
                "{} {} as {caller:?} answered {}",
                entry.method,
                entry.path,
                reply.status
            );
            checked += 1;
        }
    }
    assert_eq!(checked, TABLE.len() * CALLERS.len());
}

#[sqlx::test]
async fn unimplemented_routes_answer_501_with_a_valid_identity(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    let fixture = fixture(&pool).await;
    // Orders (006) and the ticket QR and validation (007) are implemented; pass renewal
    // (011) and the public disruptions list (005) are still scaffolds.
    let reply = api
        .call(
            "DELETE",
            "/api/v1/tickets/x/renewal",
            &[("authorization", &fixture.passenger)],
            None,
        )
        .await;
    assert_eq!(reply.status, StatusCode::NOT_IMPLEMENTED);
    assert_eq!(reply.json["requirement"], "FR-22");
    let disruptions = api.get("/api/v1/disruptions", &[]).await;
    assert_eq!(disruptions.status, StatusCode::NOT_IMPLEMENTED);
    assert_eq!(disruptions.json["requirement"], "FR-02");
}

#[sqlx::test]
async fn the_service_token_opens_only_service_routes(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    let fixture = fixture(&pool).await;
    let served = api
        .post(
            "/internal/v1/device-keys/verify",
            &[("x-service-token", SERVICE_TOKEN)],
            json!({}),
        )
        .await;
    assert_ne!(served.status, StatusCode::UNAUTHORIZED);
    let account_route = api
        .get("/api/v1/auth/me", &[("x-service-token", SERVICE_TOKEN)])
        .await;
    assert_eq!(account_route.status, StatusCode::UNAUTHORIZED);
    let bearer_on_internal = api
        .post(
            "/internal/v1/device-keys/verify",
            &[("authorization", &fixture.admin)],
            json!({}),
        )
        .await;
    assert_eq!(bearer_on_internal.status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test]
async fn a_route_outside_the_table_is_not_served_to_anyone(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    let fixture = fixture(&pool).await;
    for path in [
        "/api/v1/admin/secret",
        "/api/v2/lines",
        "/internal/v1/other",
        "/",
        "/admin",
    ] {
        for caller in CALLERS {
            let headers: Vec<(&str, String)> = credential(&fixture, caller).into_iter().collect();
            let headers: Vec<(&str, &str)> =
                headers.iter().map(|(n, v)| (*n, v.as_str())).collect();
            let reply = api.get(path, &headers).await;
            assert_eq!(reply.status, StatusCode::NOT_FOUND, "{path} as {caller:?}");
            assert_eq!(reply.json["error"], "not_found");
        }
    }
}

#[sqlx::test]
async fn expired_foreign_and_disabled_tokens_are_unauthenticated(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    let id = insert_account(&pool, "alice@example.com", Role::Admin, "a long password").await;
    let secret = DEV_SESSION_SECRET.as_bytes();
    let expired = issue_session(secret, id, Role::Admin, now() - 7200).unwrap();
    let foreign = issue_session(
        b"another-secret-of-at-least-32-bytes!!",
        id,
        Role::Admin,
        now(),
    )
    .unwrap();
    let unknown_account = issue_session(secret, Uuid::new_v4(), Role::Admin, now()).unwrap();

    for (name, token) in [
        ("expired", expired),
        ("foreign", foreign),
        ("unknown account", unknown_account),
    ] {
        let reply = api
            .get(
                "/api/v1/admin/staff",
                &[("authorization", &format!("Bearer {token}"))],
            )
            .await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{name}");
        assert_eq!(reply.json["error"], "unauthenticated", "{name}");
    }

    // Valid until the account is disabled; the very next request is refused.
    let auth = bearer(id, Role::Admin);
    assert_ne!(
        api.get("/api/v1/admin/staff", &[("authorization", &auth)])
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    sqlx::query("UPDATE accounts SET disabled_at = now() WHERE id = $1")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    let reply = api
        .get("/api/v1/admin/staff", &[("authorization", &auth)])
        .await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test]
async fn a_credential_of_the_wrong_kind_is_forbidden_not_unauthenticated(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    let fixture = fixture(&pool).await;
    let bearer_on_device_route = api
        .post(
            "/api/v1/validations",
            &[("authorization", &fixture.admin)],
            json!({}),
        )
        .await;
    assert_eq!(bearer_on_device_route.status, StatusCode::FORBIDDEN);
    let key_on_passenger_route = api
        .post(
            "/api/v1/orders",
            &[("x-device-key", VALIDATOR_KEY)],
            json!({}),
        )
        .await;
    assert_eq!(key_on_passenger_route.status, StatusCode::FORBIDDEN);
    let bus_on_validator_route = api
        .post(
            "/api/v1/validations",
            &[("x-device-key", BUS_KEY)],
            json!({}),
        )
        .await;
    assert_eq!(bus_on_validator_route.status, StatusCode::FORBIDDEN);
    assert_eq!(bus_on_validator_route.json["error"], "forbidden");
}

#[sqlx::test]
async fn both_credentials_at_once_are_an_invalid_request(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    let fixture = fixture(&pool).await;
    let reply = api
        .get(
            "/api/v1/auth/me",
            &[("authorization", &fixture.admin), ("x-device-key", BUS_KEY)],
        )
        .await;
    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reply.json["error"], "invalid_request");
}

#[sqlx::test]
async fn oversized_and_malformed_input_is_refused_without_crashing(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    let fixture = fixture(&pool).await;

    let huge = format!("Bearer {}", "a".repeat(20_000));
    let reply = api
        .get("/api/v1/auth/me", &[("authorization", &huge)])
        .await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    let reply = api
        .get(
            "/api/v1/validations",
            &[("x-device-key", &"k".repeat(5_000))],
        )
        .await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);

    let request = Request::builder()
        .method(Method::GET)
        .uri("/api/v1/auth/me")
        .header(
            "authorization",
            axum::http::HeaderValue::from_bytes(b"Bearer \xff\xfe").unwrap(),
        )
        .body(Body::empty())
        .unwrap();
    assert_eq!(api.send(request).await.status, StatusCode::UNAUTHORIZED);

    let request = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/auth/password")
        .header("authorization", &fixture.passenger)
        .header("content-type", "application/json")
        .body(Body::from("{not json"))
        .unwrap();
    let reply = api.send(request).await;
    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reply.json["error"], "invalid_request");

    // The service still works afterwards.
    let ok = api
        .get("/api/v1/auth/me", &[("authorization", &fixture.passenger)])
        .await;
    assert_eq!(ok.status, StatusCode::OK);
}

#[sqlx::test]
async fn device_keys_stop_working_when_the_key_or_the_device_is_disabled(pool: PgPool) {
    let api = Api::new(state(pool.clone()));
    fixture(&pool).await;
    // A working key reaches the handler, which refuses the request for its missing
    // `Idempotency-Key` (422); a key that does not work never gets that far (401).
    let call = || {
        api.post(
            "/api/v1/validations",
            &[("x-device-key", VALIDATOR_KEY)],
            json!({}),
        )
    };
    assert_eq!(call().await.status, StatusCode::UNPROCESSABLE_ENTITY);

    sqlx::query("UPDATE devices SET disabled_at = now() WHERE id = 'validator-test'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(call().await.status, StatusCode::UNAUTHORIZED);

    sqlx::query("UPDATE devices SET disabled_at = NULL WHERE id = 'validator-test'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(call().await.status, StatusCode::UNPROCESSABLE_ENTITY);
    sqlx::query("UPDATE device_keys SET revoked_at = now() WHERE device_id = 'validator-test'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(call().await.status, StatusCode::UNAUTHORIZED);
}

/// 005 T032 (SC-006): the 20 network editing routes refuse passengers, devices and anonymous
/// callers with real bodies, and a refused call changes nothing; the scaffold
/// `POST /api/v1/admin/schedules` is gone for everyone (research R13).
#[sqlx::test(migrator = "core_api::MIGRATOR")]
async fn network_editing_is_staff_only_and_a_refused_call_changes_nothing(pool: PgPool) {
    core_api::network::load::load(
        &pool,
        &common::network::bytes(&common::network::mini_snapshot()),
    )
    .await
    .unwrap();
    let api = Api::new(state(pool.clone()));
    let fixture = fixture(&pool).await;
    let bodies = [
        (
            "lines",
            "S1",
            json!({ "id": "L6", "code": "L6", "name": "Linha 6", "color": "#123456" }),
        ),
        (
            "stops",
            "s1-a",
            json!({ "id": "new-stop", "name": "New", "lat": 40.12, "lon": -8.42 }),
        ),
        (
            "variants",
            "S1-out",
            json!({
                "id": "S1-new", "line_id": "S1", "direction": "outbound",
                "stops": [
                    { "stop_id": "s1-a", "lat": 40.10, "lon": -8.42 },
                    { "stop_id": "s1-b", "lat": 40.20, "lon": -8.42 }
                ],
                "shape": [[-8.42, 40.10], [-8.42, 40.20]]
            }),
        ),
        (
            "timetables",
            "S1.wd.official",
            json!({ "id": "S1.wd.derived", "line_id": "S1", "day_type": "working_day", "kind": "derived", "valid_from": "2026-09-10" }),
        ),
        (
            "trips",
            "S1-out.wd.1",
            json!({
                "id": "S1-out.wd.9", "timetable_id": "S1.wd.official", "variant_id": "S1-out",
                "stop_times": [
                    { "position": 1, "departure_local_time": "12:00:00", "arrival_local_time": null },
                    { "position": 2, "departure_local_time": "12:05:00", "arrival_local_time": null },
                    { "position": 3, "departure_local_time": "12:10:00", "arrival_local_time": null }
                ]
            }),
        ),
    ];
    let digest = |pool: PgPool| async move {
        let mut values = Vec::new();
        for sql in [
            "SELECT count(*) FROM lines WHERE in_service",
            "SELECT count(*) FROM stops WHERE in_service",
            "SELECT count(*) FROM route_variants WHERE in_service",
            "SELECT count(*) FROM timetables WHERE in_service",
            "SELECT count(*) FROM planned_trips WHERE in_service",
            "SELECT coalesce(sum(version), 0) FROM planned_trips",
            "SELECT count(*) FROM network_edits",
            "SELECT count(*) FROM audit_log",
        ] {
            values.push(common::count(&pool, sql).await);
        }
        values
    };
    let before = digest(pool.clone()).await;
    let mut checked = 0;
    for caller in [
        Caller::Anonymous,
        Caller::Passenger,
        Caller::Bus,
        Caller::Validator,
    ] {
        let headers: Vec<(&str, String)> = credential(&fixture, caller).into_iter().collect();
        let headers: Vec<(&str, &str)> = headers.iter().map(|(n, v)| (*n, v.as_str())).collect();
        for (kind, id, body) in &bodies {
            let mut edit = body.clone();
            edit.as_object_mut().unwrap().remove("id");
            edit["expected_version"] = json!(1);
            for (method, path, body) in [
                ("POST", format!("/api/v1/admin/{kind}"), Some(body.clone())),
                ("GET", format!("/api/v1/admin/{kind}/{id}"), None),
                ("PUT", format!("/api/v1/admin/{kind}/{id}"), Some(edit)),
                (
                    "POST",
                    format!("/api/v1/admin/{kind}/{id}/retire"),
                    Some(json!({ "expected_version": 1 })),
                ),
            ] {
                let reply = api.call(method, &path, &headers, body).await;
                let expected = if matches!(caller, Caller::Anonymous) {
                    StatusCode::UNAUTHORIZED
                } else {
                    StatusCode::FORBIDDEN
                };
                assert_eq!(reply.status, expected, "{method} {path} as {caller:?}");
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 4 * 5 * 4);
    assert_eq!(digest(pool.clone()).await, before);
    for caller in CALLERS {
        let headers: Vec<(&str, String)> = credential(&fixture, caller).into_iter().collect();
        let headers: Vec<(&str, &str)> = headers.iter().map(|(n, v)| (*n, v.as_str())).collect();
        let reply = api
            .post("/api/v1/admin/schedules", &headers, json!({}))
            .await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{caller:?}");
    }
    // An operator is served by every one of them.
    let operator = [("authorization", fixture.operator.as_str())];
    for (kind, id, _) in &bodies {
        let reply = api
            .get(&format!("/api/v1/admin/{kind}/{id}"), &operator)
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{kind} {id}: {}", reply.json);
    }
}
