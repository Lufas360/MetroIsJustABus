//! Access to the routes of feature 007 for every kind of caller (QRV-003, QRV-013; FR-43;
//! SC-006), against the 002 access matrix: `GET /api/v1/tickets/{id}/qr` is `Pa`,
//! `POST /api/v1/validations` is `Dv(validator)`, `GET /api/v1/admin/validations` and its
//! `/stats` are `Op`, and `POST /api/v1/admin/devices` (which now takes `bus_id`) is `Ad`.
//!
//! A caller that is allowed must get past the access layer, which is shown by any status other
//! than 401 and 403; a caller that is not allowed gets 401 (nobody signed in) or 403.

mod common;

use axum::http::StatusCode;
use common::{Api, bearer, insert_account, insert_device, insert_key, linked_validator, state};
use contracts::auth::{DeviceType, Role};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq)]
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

struct Fixture {
    api: Api,
    passenger: String,
    operator: String,
    admin: String,
}

async fn fixture(pool: &PgPool) -> Fixture {
    let passenger = insert_account(pool, "p@example.com", Role::Passenger, "a long password").await;
    let operator = insert_account(pool, "o@example.com", Role::Operator, "a long password").await;
    let admin = insert_account(pool, "a@example.com", Role::Admin, "a long password").await;
    insert_device(pool, "bus-01", DeviceType::Bus).await;
    insert_key(pool, "bus-01", "bus-key-1").await;
    linked_validator(pool, "validator-01", "bus-01", "validator-key-1").await;
    Fixture {
        api: Api::new(state(pool.clone())),
        passenger: bearer(passenger, Role::Passenger),
        operator: bearer(operator, Role::Operator),
        admin: bearer(admin, Role::Admin),
    }
}

fn headers(fixture: &Fixture, caller: Caller) -> Vec<(&'static str, String)> {
    match caller {
        Caller::Anonymous => vec![],
        Caller::Passenger => vec![("authorization", fixture.passenger.clone())],
        Caller::Operator => vec![("authorization", fixture.operator.clone())],
        Caller::Admin => vec![("authorization", fixture.admin.clone())],
        Caller::Bus => vec![("x-device-key", "bus-key-1".into())],
        Caller::Validator => vec![("x-device-key", "validator-key-1".into())],
    }
}

async fn call(
    fixture: &Fixture,
    caller: Caller,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> StatusCode {
    let owned = headers(fixture, caller);
    let headers: Vec<(&str, &str)> = owned.iter().map(|(n, v)| (*n, v.as_str())).collect();
    fixture.api.call(method, path, &headers, body).await.status
}

#[sqlx::test]
async fn each_route_is_open_only_to_the_callers_the_matrix_names(pool: PgPool) {
    let fixture = fixture(&pool).await;
    let qr = format!("/api/v1/tickets/{}/qr", Uuid::new_v4());
    let routes: Vec<(&str, String, Option<Value>, &[Caller])> = vec![
        ("GET", qr, None, &[Caller::Passenger]),
        (
            "POST",
            "/api/v1/validations".into(),
            Some(json!({})),
            &[Caller::Validator],
        ),
        (
            "GET",
            "/api/v1/admin/validations".into(),
            None,
            &[Caller::Operator, Caller::Admin],
        ),
        (
            "GET",
            "/api/v1/admin/validations/stats".into(),
            None,
            &[Caller::Operator, Caller::Admin],
        ),
        (
            "POST",
            "/api/v1/admin/devices".into(),
            Some(
                json!({"id": "validator-09", "name": "V", "device_type": "validator", "bus_id": "bus-01"}),
            ),
            &[Caller::Admin],
        ),
    ];
    for (method, path, body, allowed) in routes {
        for caller in CALLERS {
            let status = call(&fixture, caller, method, &path, body.clone()).await;
            if allowed.contains(&caller) {
                assert!(
                    status != StatusCode::UNAUTHORIZED && status != StatusCode::FORBIDDEN,
                    "{method} {path} must admit {caller:?}, got {status}"
                );
            } else if caller == Caller::Anonymous {
                assert_eq!(
                    status,
                    StatusCode::UNAUTHORIZED,
                    "{method} {path} {caller:?}"
                );
            } else {
                assert_eq!(status, StatusCode::FORBIDDEN, "{method} {path} {caller:?}");
            }
        }
    }
}

#[sqlx::test]
async fn a_revoked_key_and_a_disabled_validator_are_refused_on_their_next_call(pool: PgPool) {
    let fixture = fixture(&pool).await;
    let validate = || {
        call(
            &fixture,
            Caller::Validator,
            "POST",
            "/api/v1/validations",
            Some(json!({})),
        )
    };
    // a working key reaches the handler, which refuses the empty request
    assert_eq!(validate().await, StatusCode::UNPROCESSABLE_ENTITY);

    sqlx::query("UPDATE device_keys SET revoked_at = now() WHERE device_id = 'validator-01'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(validate().await, StatusCode::UNAUTHORIZED, "a revoked key");

    sqlx::query("UPDATE device_keys SET revoked_at = NULL WHERE device_id = 'validator-01'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(validate().await, StatusCode::UNPROCESSABLE_ENTITY);
    sqlx::query("UPDATE devices SET disabled_at = now() WHERE id = 'validator-01'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        validate().await,
        StatusCode::UNAUTHORIZED,
        "a disabled validator"
    );
}
