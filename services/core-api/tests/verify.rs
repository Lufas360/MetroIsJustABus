//! The internal verify endpoint used by the gateway and other services (AUTH-014, 015;
//! research R5), and device keys on device routes.

mod common;

use axum::http::StatusCode;
use common::{Api, SERVICE_TOKEN, bearer, insert_account, insert_device, insert_key, state};
use contracts::auth::{DeviceType, Role};
use serde_json::{Value, json};
use sqlx::PgPool;

const SERVICE: [(&str, &str); 1] = [("x-service-token", SERVICE_TOKEN)];

async fn verify(api: &Api, key: &str) -> Value {
    let reply = api
        .post(
            "/internal/v1/device-keys/verify",
            &SERVICE,
            json!({"key": key}),
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json);
    reply.json
}

#[sqlx::test]
async fn a_valid_key_returns_the_device_and_its_type(pool: PgPool) {
    insert_device(&pool, "bus-01", DeviceType::Bus).await;
    insert_key(&pool, "bus-01", "dev-key-01").await;
    insert_device(&pool, "validator-01", DeviceType::Validator).await;
    insert_key(&pool, "validator-01", "dev-validator-key-01").await;
    let api = Api::new(state(pool));

    assert_eq!(
        verify(&api, "dev-key-01").await,
        json!({"outcome": "valid", "device_id": "bus-01", "device_type": "bus"})
    );
    assert_eq!(
        verify(&api, "dev-validator-key-01").await,
        json!({"outcome": "valid", "device_id": "validator-01", "device_type": "validator"})
    );
}

#[sqlx::test]
async fn unknown_and_malformed_keys_are_invalid(pool: PgPool) {
    insert_device(&pool, "bus-01", DeviceType::Bus).await;
    insert_key(&pool, "bus-01", "dev-key-01").await;
    let api = Api::new(state(pool));
    for key in [
        "nope",
        "",
        "DEV-KEY-01",
        " dev-key-01",
        &"k".repeat(10_000),
        "mk_\u{0}",
    ] {
        assert_eq!(
            verify(&api, key).await,
            json!({"outcome": "invalid"}),
            "{key:.20}"
        );
    }
}

#[sqlx::test]
async fn a_disabled_device_verifies_as_revoked(pool: PgPool) {
    insert_device(&pool, "bus-01", DeviceType::Bus).await;
    insert_key(&pool, "bus-01", "dev-key-01").await;
    sqlx::query("UPDATE devices SET disabled_at = now()")
        .execute(&pool)
        .await
        .unwrap();
    let api = Api::new(state(pool));
    assert_eq!(
        verify(&api, "dev-key-01").await,
        json!({"outcome": "revoked", "device_id": "bus-01", "device_type": "bus"})
    );
}

#[sqlx::test]
async fn a_missing_or_wrong_service_token_is_unauthenticated(pool: PgPool) {
    let api = Api::new(state(pool));
    let body = json!({"key": "anything"});
    let missing = api
        .post("/internal/v1/device-keys/verify", &[], body.clone())
        .await;
    assert_eq!(missing.status, StatusCode::UNAUTHORIZED);
    assert_eq!(missing.json["error"], "unauthenticated");
    for token in [
        "wrong",
        "",
        "dev-only-service-token ",
        "DEV-ONLY-SERVICE-TOKEN",
    ] {
        let reply = api
            .post(
                "/internal/v1/device-keys/verify",
                &[("x-service-token", token)],
                body.clone(),
            )
            .await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{token:?}");
    }
}

#[sqlx::test]
async fn many_wrong_keys_never_stop_later_valid_verifications(pool: PgPool) {
    insert_device(&pool, "bus-01", DeviceType::Bus).await;
    insert_key(&pool, "bus-01", "dev-key-01").await;
    let api = Api::new(state(pool));
    for n in 0..200 {
        assert_eq!(
            verify(&api, &format!("wrong-{n}")).await["outcome"],
            "invalid"
        );
    }
    assert_eq!(verify(&api, "dev-key-01").await["outcome"], "valid");
}

#[sqlx::test]
async fn a_bad_verify_body_is_an_invalid_request(pool: PgPool) {
    let api = Api::new(state(pool));
    for body in [json!({}), json!({"key": 5}), json!([])] {
        let reply = api
            .post("/internal/v1/device-keys/verify", &SERVICE, body)
            .await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(reply.json["error"], "invalid_request");
    }
}

#[sqlx::test]
async fn a_device_key_works_only_on_the_device_routes_of_its_type(pool: PgPool) {
    insert_device(&pool, "bus-01", DeviceType::Bus).await;
    insert_key(&pool, "bus-01", "dev-key-01").await;
    insert_device(&pool, "validator-01", DeviceType::Validator).await;
    insert_key(&pool, "validator-01", "dev-validator-key-01").await;
    let admin = insert_account(&pool, "a@example.com", Role::Admin, "a long password").await;
    let api = Api::new(state(pool));

    // The validator route accepts the validator key only.
    let validations = |key: &'static str| {
        let api = api.clone();
        async move {
            api.post("/api/v1/validations", &[("x-device-key", key)], json!({}))
                .await
                .status
        }
    };
    assert_eq!(
        validations("dev-validator-key-01").await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(validations("dev-key-01").await, StatusCode::FORBIDDEN);
    assert_eq!(validations("unknown-key").await, StatusCode::UNAUTHORIZED);

    // A bus key on a passenger route and on an admin route is forbidden, and the internal
    // verify endpoint does not accept it as a service token.
    for (method, path) in [
        ("GET", "/api/v1/tickets"),
        ("GET", "/api/v1/admin/devices"),
        ("GET", "/api/v1/auth/me"),
    ] {
        let reply = api
            .call(method, path, &[("x-device-key", "dev-key-01")], None)
            .await;
        assert_eq!(reply.status, StatusCode::FORBIDDEN, "{path}");
    }
    let sneaky = api
        .post(
            "/internal/v1/device-keys/verify",
            &[("x-service-token", "dev-key-01")],
            json!({"key": "x"}),
        )
        .await;
    assert_eq!(sneaky.status, StatusCode::UNAUTHORIZED);

    // An admin session does not unlock the device route either.
    let reply = api
        .post(
            "/api/v1/validations",
            &[("authorization", &bearer(admin, Role::Admin))],
            json!({}),
        )
        .await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN);
}
