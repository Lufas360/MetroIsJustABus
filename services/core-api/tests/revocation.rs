//! US4: a revoked key is refused from the next request and revocation leaves no inconsistent
//! state (AUTH-013, AUTH-018, SC-003).

mod common;

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use axum::http::StatusCode;
use common::{Api, SERVICE_TOKEN, bearer, insert_account, insert_device, insert_key, state};
use contracts::auth::{DeviceType, Role};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

const SERVICE: [(&str, &str); 1] = [("x-service-token", SERVICE_TOKEN)];

async fn outcome(api: &Api, key: &str) -> String {
    let reply = api
        .post(
            "/internal/v1/device-keys/verify",
            &SERVICE,
            json!({"key": key}),
        )
        .await;
    assert_eq!(
        reply.status,
        StatusCode::OK,
        "verification must not error: {:?}",
        reply.json
    );
    reply.json["outcome"].as_str().unwrap().to_owned()
}

async fn revoke(api: &Api, auth: &str, key_id: Uuid) -> common::Reply {
    api.post(
        &format!("/api/v1/admin/device-keys/{key_id}/revoke"),
        &[("authorization", auth)],
        json!(null),
    )
    .await
}

/// The status of a validator route for `key`: a working key reaches the handler, which refuses
/// the empty request (422); a key that does not work gets 401 or 403 first.
async fn on_device_route(api: &Api, key: &str) -> StatusCode {
    api.post("/api/v1/validations", &[("x-device-key", key)], json!({}))
        .await
        .status
}

#[sqlx::test]
async fn a_revoked_key_is_refused_while_other_keys_and_devices_are_unaffected(pool: PgPool) {
    let admin = insert_account(&pool, "a@example.com", Role::Admin, "a long password").await;
    let auth = bearer(admin, Role::Admin);
    insert_device(&pool, "validator-01", DeviceType::Validator).await;
    let doomed = insert_key(&pool, "validator-01", "doomed-key").await;
    insert_key(&pool, "validator-01", "sibling-key").await;
    insert_device(&pool, "validator-02", DeviceType::Validator).await;
    insert_key(&pool, "validator-02", "other-device-key").await;
    let api = Api::new(state(pool.clone()));

    assert_eq!(outcome(&api, "doomed-key").await, "valid");
    assert_eq!(
        on_device_route(&api, "doomed-key").await,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    assert_eq!(
        revoke(&api, &auth, doomed).await.status,
        StatusCode::NO_CONTENT
    );

    assert_eq!(outcome(&api, "doomed-key").await, "revoked");
    assert_eq!(
        on_device_route(&api, "doomed-key").await,
        StatusCode::UNAUTHORIZED
    );
    for key in ["sibling-key", "other-device-key"] {
        assert_eq!(outcome(&api, key).await, "valid", "{key}");
        assert_eq!(
            on_device_route(&api, key).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{key}"
        );
    }
}

#[sqlx::test]
async fn a_new_key_after_a_revoke_works_and_the_old_one_stays_refused(pool: PgPool) {
    let admin = insert_account(&pool, "a@example.com", Role::Admin, "a long password").await;
    let auth = bearer(admin, Role::Admin);
    insert_device(&pool, "bus-01", DeviceType::Bus).await;
    let old = insert_key(&pool, "bus-01", "old-key").await;
    let api = Api::new(state(pool.clone()));
    revoke(&api, &auth, old).await;

    let issued = api
        .post(
            "/api/v1/admin/devices/bus-01/keys",
            &[("authorization", &auth)],
            json!(null),
        )
        .await;
    let new_key = issued.json["key"].as_str().unwrap().to_owned();
    assert_eq!(outcome(&api, &new_key).await, "valid");
    assert_eq!(outcome(&api, "old-key").await, "revoked");
}

#[sqlx::test]
async fn revoking_and_disabling_twice_are_both_no_content(pool: PgPool) {
    let admin = insert_account(&pool, "a@example.com", Role::Admin, "a long password").await;
    let auth = bearer(admin, Role::Admin);
    insert_device(&pool, "bus-01", DeviceType::Bus).await;
    let key = insert_key(&pool, "bus-01", "some-key").await;
    let api = Api::new(state(pool.clone()));

    assert_eq!(
        revoke(&api, &auth, key).await.status,
        StatusCode::NO_CONTENT
    );
    let first_revoked_at: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("SELECT revoked_at FROM device_keys")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        revoke(&api, &auth, key).await.status,
        StatusCode::NO_CONTENT
    );
    let again: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("SELECT revoked_at FROM device_keys")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        first_revoked_at, again,
        "a repeat must not move the revocation time"
    );

    for _ in 0..2 {
        let reply = api
            .post(
                "/api/v1/admin/devices/bus-01/disable",
                &[("authorization", &auth)],
                json!(null),
            )
            .await;
        assert_eq!(reply.status, StatusCode::NO_CONTENT);
    }
}

#[sqlx::test]
async fn an_unknown_or_malformed_key_id_is_not_found(pool: PgPool) {
    let admin = insert_account(&pool, "a@example.com", Role::Admin, "a long password").await;
    let auth = bearer(admin, Role::Admin);
    let api = Api::new(state(pool));
    let unknown = revoke(&api, &auth, Uuid::new_v4()).await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    assert_eq!(unknown.json["error"], "not_found");
    let malformed = api
        .post(
            "/api/v1/admin/device-keys/not-a-uuid/revoke",
            &[("authorization", &auth)],
            json!(null),
        )
        .await;
    assert_eq!(malformed.status, StatusCode::NOT_FOUND);
}

/// Verifications run while a revoke executes. Every answer is `valid` or `revoked`, none
/// errors, and no verification that started after the revoke call returned says `valid`.
#[sqlx::test]
async fn concurrent_verifications_never_see_a_valid_key_after_the_revoke_returned(pool: PgPool) {
    let admin = insert_account(&pool, "a@example.com", Role::Admin, "a long password").await;
    let auth = bearer(admin, Role::Admin);
    insert_device(&pool, "bus-01", DeviceType::Bus).await;
    let key_id = insert_key(&pool, "bus-01", "racing-key").await;
    let api = Api::new(state(pool.clone()));
    let revoked = Arc::new(AtomicBool::new(false));

    let mut verifiers = Vec::new();
    for _ in 0..16 {
        let (api, revoked) = (api.clone(), revoked.clone());
        verifiers.push(tokio::spawn(async move {
            let mut seen: Vec<(bool, String)> = Vec::new();
            for _ in 0..40 {
                let started_after_revoke = revoked.load(Ordering::SeqCst);
                seen.push((started_after_revoke, outcome(&api, "racing-key").await));
            }
            seen
        }));
    }
    tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    assert_eq!(
        revoke(&api, &auth, key_id).await.status,
        StatusCode::NO_CONTENT
    );
    revoked.store(true, Ordering::SeqCst);

    let mut total = 0;
    let mut saw_revoked = false;
    for verifier in verifiers {
        for (started_after_revoke, result) in verifier.await.unwrap() {
            assert!(["valid", "revoked"].contains(&result.as_str()), "{result}");
            if started_after_revoke {
                assert_eq!(result, "revoked", "valid after the revoke call returned");
            }
            saw_revoked |= result == "revoked";
            total += 1;
        }
    }
    assert_eq!(total, 16 * 40);
    assert!(saw_revoked);
    assert_eq!(outcome(&api, "racing-key").await, "revoked");
}
