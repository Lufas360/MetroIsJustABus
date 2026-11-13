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
    // `POST /api/v1/orders` is implemented by feature 006; the ticket QR is still a scaffold.
    let reply = api
        .get(
            "/api/v1/tickets/x/qr",
            &[("authorization", &fixture.passenger)],
        )
        .await;
    assert_eq!(reply.status, StatusCode::NOT_IMPLEMENTED);
    assert_eq!(reply.json["requirement"], "FR-23");
    let validation = api
        .post(
            "/api/v1/validations",
            &[("x-device-key", VALIDATOR_KEY)],
            json!({}),
        )
        .await;
    assert_eq!(validation.status, StatusCode::NOT_IMPLEMENTED);
    assert_eq!(validation.json["requirement"], "FR-04");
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
    let call = || {
        api.post(
            "/api/v1/validations",
            &[("x-device-key", VALIDATOR_KEY)],
            json!({}),
        )
    };
    assert_eq!(call().await.status, StatusCode::NOT_IMPLEMENTED);

    sqlx::query("UPDATE devices SET disabled_at = now() WHERE id = 'validator-test'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(call().await.status, StatusCode::UNAUTHORIZED);

    sqlx::query("UPDATE devices SET disabled_at = NULL WHERE id = 'validator-test'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(call().await.status, StatusCode::NOT_IMPLEMENTED);
    sqlx::query("UPDATE device_keys SET revoked_at = now() WHERE device_id = 'validator-test'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(call().await.status, StatusCode::UNAUTHORIZED);
}
