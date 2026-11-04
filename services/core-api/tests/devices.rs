//! US3: an administrator registers a device and issues a key that is shown once
//! (AUTH-011, 012).

mod common;

use axum::http::StatusCode;
use common::{Api, Recorder, bearer, count, insert_account, state};
use contracts::auth::{Role, SecurityEventKind};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::sync::Arc;

struct Admin {
    api: Api,
    auth: String,
    recorder: Recorder,
}

async fn admin(pool: &PgPool) -> Admin {
    let id = insert_account(pool, "admin@example.com", Role::Admin, "a long password").await;
    let recorder = Recorder::default();
    let mut app_state = state(pool.clone());
    app_state.events = Arc::new(recorder.clone());
    Admin {
        api: Api::new(app_state),
        auth: bearer(id, Role::Admin),
        recorder,
    }
}

impl Admin {
    async fn register(&self, id: &str, device_type: &str) -> common::Reply {
        self.api
            .post(
                "/api/v1/admin/devices",
                &[("authorization", &self.auth)],
                json!({"id": id, "name": format!("Device {id}"), "device_type": device_type}),
            )
            .await
    }

    async fn issue_key(&self, device_id: &str) -> common::Reply {
        self.api
            .post(
                &format!("/api/v1/admin/devices/{device_id}/keys"),
                &[("authorization", &self.auth)],
                json!(null),
            )
            .await
    }

    async fn list(&self) -> common::Reply {
        self.api
            .get("/api/v1/admin/devices", &[("authorization", &self.auth)])
            .await
    }
}

#[sqlx::test]
async fn register_a_bus_and_list_it(pool: PgPool) {
    let admin = admin(&pool).await;
    let created = admin.register("bus-09", "bus").await;
    assert_eq!(created.status, StatusCode::CREATED);
    assert_eq!(
        created.json,
        json!({"id": "bus-09", "name": "Device bus-09", "device_type": "bus", "disabled": false, "keys": []})
    );

    let listed = admin.list().await;
    assert_eq!(listed.status, StatusCode::OK);
    assert_eq!(listed.json.as_array().unwrap().len(), 1);
    assert_eq!(listed.json[0]["id"], "bus-09");
    assert_eq!(listed.json[0]["disabled"], false);

    let kinds: Vec<_> = admin
        .recorder
        .0
        .lock()
        .unwrap()
        .iter()
        .map(|e| e.kind)
        .collect();
    assert_eq!(kinds, [SecurityEventKind::DeviceRegistered]);
}

#[sqlx::test]
async fn a_duplicate_device_id_is_a_conflict_and_changes_nothing(pool: PgPool) {
    let admin = admin(&pool).await;
    assert_eq!(
        admin.register("bus-09", "bus").await.status,
        StatusCode::CREATED
    );
    let again = admin.register("bus-09", "validator").await;
    assert_eq!(again.status, StatusCode::CONFLICT);
    assert_eq!(again.json["error"], "device_exists");
    let kind: String = sqlx::query_scalar("SELECT device_type FROM devices WHERE id = 'bus-09'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(kind, "bus");
}

#[sqlx::test]
async fn invalid_ids_names_and_types_are_refused(pool: PgPool) {
    let admin = admin(&pool).await;
    for id in ["Bus-09", "-bus", "b", "bus_09", "bus 09", "a/../b"] {
        let reply = admin.register(id, "bus").await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{id}");
        assert_eq!(reply.json["error"], "invalid_request");
    }
    let long = format!("a{}", "b".repeat(63));
    assert_eq!(
        admin.register(&long, "bus").await.status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    for kind in ["gateway", "BUS", "device", ""] {
        let reply = admin.register("bus-10", kind).await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{kind}");
        assert_eq!(reply.json["error"], "invalid_request");
    }
    let blank_name = admin
        .api
        .post(
            "/api/v1/admin/devices",
            &[("authorization", &admin.auth)],
            json!({"id": "bus-10", "name": "   ", "device_type": "bus"}),
        )
        .await;
    assert_eq!(blank_name.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(count(&pool, "SELECT count(*) FROM devices").await, 0);
}

#[sqlx::test]
async fn operators_and_passengers_cannot_manage_devices(pool: PgPool) {
    let admin = admin(&pool).await;
    admin.register("bus-09", "bus").await;
    let passenger =
        insert_account(&pool, "p@example.com", Role::Passenger, "a long password").await;
    let operator = insert_account(&pool, "o@example.com", Role::Operator, "a long password").await;
    for (name, auth) in [
        ("passenger", bearer(passenger, Role::Passenger)),
        ("operator", bearer(operator, Role::Operator)),
    ] {
        let headers = [("authorization", auth.as_str())];
        let register = admin
            .api
            .post(
                "/api/v1/admin/devices",
                &headers,
                json!({"id": "bus-10", "name": "x", "device_type": "bus"}),
            )
            .await;
        assert_eq!(register.status, StatusCode::FORBIDDEN, "{name}");
        assert_eq!(
            admin
                .api
                .get("/api/v1/admin/devices", &headers)
                .await
                .status,
            StatusCode::FORBIDDEN,
            "{name}"
        );
        let issue = admin
            .api
            .post("/api/v1/admin/devices/bus-09/keys", &headers, json!(null))
            .await;
        assert_eq!(issue.status, StatusCode::FORBIDDEN, "{name}");
    }
    assert_eq!(count(&pool, "SELECT count(*) FROM device_keys").await, 0);
}

#[sqlx::test]
async fn an_issued_key_is_shown_once_and_only_its_hash_is_stored(pool: PgPool) {
    let admin = admin(&pool).await;
    admin.register("bus-09", "bus").await;

    let issued = admin.issue_key("bus-09").await;
    assert_eq!(issued.status, StatusCode::CREATED);
    assert_eq!(issued.headers["cache-control"], "no-store");
    let key = issued.json["key"].as_str().unwrap().to_owned();
    let key_id = issued.json["key_id"].as_str().unwrap().to_owned();
    let body = key.strip_prefix("mk_").expect("mk_ prefix");
    assert_eq!(body.len(), 43, "{key}");
    assert!(
        body.bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
    );
    assert_eq!(issued.json["key_hint"], key[..8]);

    // The list shows hints and states only, never the key.
    let listed = admin.list().await;
    assert!(!listed.json.to_string().contains(&key));
    let item = &listed.json[0]["keys"][0];
    assert_eq!(item["key_id"], key_id);
    assert_eq!(item["key_hint"], key[..8]);
    assert_eq!(item["revoked_at"], json!(null));

    // The database holds the SHA-256 of the key and the key nowhere.
    let stored: Vec<u8> = sqlx::query_scalar("SELECT key_hash FROM device_keys")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, Sha256::digest(key.as_bytes()).to_vec());
    let dump: String = sqlx::query_scalar("SELECT string_agg(t::text, ' ') FROM device_keys t")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(!dump.contains(&key));

    // The key is not in any emitted event.
    assert!(!format!("{:?}", admin.recorder.0.lock().unwrap()).contains(&key));
}

#[sqlx::test]
async fn two_issues_create_two_active_keys_and_unknown_devices_are_not_found(pool: PgPool) {
    let admin = admin(&pool).await;
    admin.register("bus-09", "bus").await;
    let first = admin.issue_key("bus-09").await;
    let second = admin.issue_key("bus-09").await;
    assert_ne!(first.json["key"], second.json["key"]);
    assert_ne!(first.json["key_id"], second.json["key_id"]);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM device_keys WHERE revoked_at IS NULL"
        )
        .await,
        2
    );
    let missing = admin.issue_key("bus-99").await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.json["error"], "not_found");
}

#[sqlx::test]
async fn disabling_a_device_is_idempotent_and_unknown_ids_are_not_found(pool: PgPool) {
    let admin = admin(&pool).await;
    admin.register("bus-09", "bus").await;
    let disable = || async {
        admin
            .api
            .post(
                "/api/v1/admin/devices/bus-09/disable",
                &[("authorization", &admin.auth)],
                json!(null),
            )
            .await
    };
    assert_eq!(disable().await.status, StatusCode::NO_CONTENT);
    assert_eq!(disable().await.status, StatusCode::NO_CONTENT);
    assert_eq!(admin.list().await.json[0]["disabled"], true);
    let unknown = admin
        .api
        .post(
            "/api/v1/admin/devices/nope/disable",
            &[("authorization", &admin.auth)],
            json!(null),
        )
        .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    let disabled_events = admin
        .recorder
        .0
        .lock()
        .unwrap()
        .iter()
        .filter(|e| e.kind == SecurityEventKind::DeviceDisabled)
        .count();
    assert_eq!(disabled_events, 1, "the repeat is not a second event");
}
