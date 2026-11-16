//! US6: development seeds and the first administrator (AUTH-016; clarification Q4).

mod common;

use axum::http::StatusCode;
use common::{Api, SERVICE_TOKEN, count, state};
use core_api::{
    bootstrap::{self, AuthConfig, BootstrapStatus, DEV_ACCOUNTS, DEV_DEVICES},
    passwords::Passwords,
};
use serde_json::json;
use sqlx::PgPool;

fn config(vars: &'static [(&'static str, &'static str)]) -> AuthConfig {
    AuthConfig::from_lookup(|key| {
        vars.iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| (*value).to_owned())
    })
}

async fn run(pool: &PgPool, config: &AuthConfig) -> BootstrapStatus {
    let status = BootstrapStatus::default();
    bootstrap::run(pool, config, &Passwords::new(), &status)
        .await
        .unwrap();
    status
}

const SEED: &[(&str, &str)] = &[("SEED_DEV_IDENTITIES", "true")];
const INITIAL: &[(&str, &str)] = &[
    ("INITIAL_ADMIN_EMAIL", "First.Admin@Example.com"),
    ("INITIAL_ADMIN_PASSWORD", "a strong initial password"),
];

#[sqlx::test]
async fn the_seed_creates_the_documented_identities_and_they_work(pool: PgPool) {
    let status = run(&pool, &config(SEED)).await;
    assert_eq!(status.check(), Ok(()));
    let api = Api::new(state(pool.clone()));

    for (email, password, role) in DEV_ACCOUNTS {
        let login = api
            .post(
                "/api/v1/auth/login",
                &[("x-forwarded-for", "10.2.2.2")],
                json!({"email": email, "password": password}),
            )
            .await;
        assert_eq!(login.status, StatusCode::OK, "{email}");
        let auth = format!("Bearer {}", login.json["access_token"].as_str().unwrap());
        let me = api
            .get("/api/v1/auth/me", &[("authorization", &auth)])
            .await;
        assert_eq!(
            me.json["role"],
            serde_json::to_value(role).unwrap(),
            "{email}"
        );
    }

    for (id, device_type, key) in DEV_DEVICES {
        let verified = api
            .post(
                "/internal/v1/device-keys/verify",
                &[("x-service-token", SERVICE_TOKEN)],
                json!({"key": key}),
            )
            .await;
        assert_eq!(
            verified.json,
            json!({"outcome": "valid", "device_id": id, "device_type": serde_json::to_value(device_type).unwrap()}),
            "{key}"
        );
    }
}

#[sqlx::test]
async fn the_documented_values_are_exactly_the_contracts(pool: PgPool) {
    run(&pool, &config(SEED)).await;
    let emails: Vec<String> = sqlx::query_scalar("SELECT email FROM accounts ORDER BY email")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(
        emails,
        [
            "admin@metro.test",
            "operator@metro.test",
            "passenger@metro.test"
        ]
    );
    let devices: Vec<(String, String)> =
        sqlx::query_as("SELECT id, device_type FROM devices ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    let expected: Vec<(String, String)> = ["bus-01", "bus-02", "bus-03"]
        .iter()
        .map(|id| ((*id).to_owned(), "bus".to_owned()))
        .chain([("validator-01".to_owned(), "validator".to_owned())])
        .collect();
    assert_eq!(devices, expected);
}

#[sqlx::test]
async fn seeded_secrets_are_stored_hashed_like_production_data(pool: PgPool) {
    run(&pool, &config(SEED)).await;
    let hashes: Vec<String> = sqlx::query_scalar("SELECT password_hash FROM accounts")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(hashes.len(), 3);
    assert!(hashes.iter().all(|h| h.starts_with("$argon2id$")));
    let dump: String = sqlx::query_scalar(
        "SELECT string_agg(a::text, ' ') || string_agg(k::text, ' ') FROM accounts a, device_keys k",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    for (_, password, _) in DEV_ACCOUNTS {
        assert!(
            !dump.contains(password),
            "{password} is stored in plain text"
        );
    }
    for (_, _, key) in DEV_DEVICES {
        assert!(!dump.contains(key), "{key} is stored in plain text");
    }
}

#[sqlx::test]
async fn running_the_seed_twice_changes_nothing(pool: PgPool) {
    run(&pool, &config(SEED)).await;
    let snapshot = || async {
        sqlx::query_as::<_, (String, String)>(
            "SELECT 'a:' || id::text, password_hash FROM accounts
             UNION ALL SELECT 'k:' || id::text, encode(key_hash, 'hex') FROM device_keys
             UNION ALL SELECT 'd:' || id, device_type FROM devices ORDER BY 1",
        )
        .fetch_all(&pool)
        .await
        .unwrap()
    };
    let first = snapshot().await;
    let status = run(&pool, &config(SEED)).await;
    assert_eq!(status.check(), Ok(()));
    assert_eq!(snapshot().await, first);
    assert_eq!(
        (
            first.len(),
            count(&pool, "SELECT count(*) FROM accounts").await
        ),
        (3 + 4 + 4, 3)
    );
}

#[sqlx::test]
async fn the_seed_does_not_overwrite_a_changed_dev_password(pool: PgPool) {
    run(&pool, &config(SEED)).await;
    let api = Api::new(state(pool.clone()));
    let id: uuid::Uuid =
        sqlx::query_scalar("SELECT id FROM accounts WHERE email = 'passenger@metro.test'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let auth = common::bearer(id, contracts::auth::Role::Passenger);
    let changed = api
        .post(
            "/api/v1/auth/password",
            &[("authorization", &auth)],
            json!({"current_password": "dev-passenger-pass", "new_password": "my own new password"}),
        )
        .await;
    assert_eq!(changed.status, StatusCode::NO_CONTENT);
    run(&pool, &config(SEED)).await;
    let login = |password: &'static str| {
        api.post(
            "/api/v1/auth/login",
            &[("x-forwarded-for", "10.3.3.3")],
            json!({"email": "passenger@metro.test", "password": password}),
        )
    };
    assert_eq!(login("my own new password").await.status, StatusCode::OK);
    assert_eq!(
        login("dev-passenger-pass").await.status,
        StatusCode::UNAUTHORIZED
    );
}

#[sqlx::test]
async fn an_empty_database_gets_exactly_one_initial_admin(pool: PgPool) {
    let status = run(&pool, &config(INITIAL)).await;
    assert_eq!(status.check(), Ok(()));
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT email, role FROM accounts")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(
        rows,
        [("First.Admin@Example.com".to_owned(), "admin".to_owned())]
    );

    let api = Api::new(state(pool.clone()));
    let login = api
        .post(
            "/api/v1/auth/login",
            &[("x-forwarded-for", "10.4.4.4")],
            json!({"email": "first.admin@example.com", "password": "a strong initial password"}),
        )
        .await;
    assert_eq!(login.status, StatusCode::OK);
}

#[sqlx::test]
async fn a_second_start_changes_nothing(pool: PgPool) {
    run(&pool, &config(INITIAL)).await;
    let before: String = sqlx::query_scalar("SELECT id::text || password_hash FROM accounts")
        .fetch_one(&pool)
        .await
        .unwrap();
    let status = run(&pool, &config(INITIAL)).await;
    assert_eq!(status.check(), Ok(()));
    let after: String = sqlx::query_scalar("SELECT id::text || password_hash FROM accounts")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(before, after);
    assert_eq!(count(&pool, "SELECT count(*) FROM accounts").await, 1);
}

#[sqlx::test]
async fn two_instances_starting_together_create_one_admin(pool: PgPool) {
    let (a, b) = tokio::join!(
        async {
            let status = BootstrapStatus::default();
            bootstrap::run(&pool, &config(INITIAL), &Passwords::new(), &status)
                .await
                .unwrap();
            status.check()
        },
        async {
            let status = BootstrapStatus::default();
            bootstrap::run(&pool, &config(INITIAL), &Passwords::new(), &status)
                .await
                .unwrap();
            status.check()
        }
    );
    assert_eq!((a, b), (Ok(()), Ok(())));
    assert_eq!(count(&pool, "SELECT count(*) FROM accounts").await, 1);
}

#[sqlx::test]
async fn with_an_admin_already_present_the_secrets_are_ignored(pool: PgPool) {
    common::insert_account(
        &pool,
        "existing@example.com",
        contracts::auth::Role::Admin,
        "a long password",
    )
    .await;
    let status = run(&pool, &config(INITIAL)).await;
    assert_eq!(status.check(), Ok(()));
    assert_eq!(count(&pool, "SELECT count(*) FROM accounts").await, 1);
    let email: String = sqlx::query_scalar("SELECT email FROM accounts")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(email, "existing@example.com");
}

#[sqlx::test]
async fn a_disabled_only_admin_does_not_count_so_the_secrets_apply(pool: PgPool) {
    let old = common::insert_account(
        &pool,
        "old@example.com",
        contracts::auth::Role::Admin,
        "a long password",
    )
    .await;
    sqlx::query("UPDATE accounts SET disabled_at = now() WHERE id = $1")
        .bind(old)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(run(&pool, &config(INITIAL)).await.check(), Ok(()));
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM accounts WHERE disabled_at IS NULL"
        )
        .await,
        1
    );
}

#[sqlx::test]
async fn with_neither_seed_nor_secrets_nothing_is_created_and_not_ready_says_why(pool: PgPool) {
    let status = run(&pool, &config(&[])).await;
    assert_eq!(count(&pool, "SELECT count(*) FROM accounts").await, 0);
    let reason = status.check().unwrap_err();
    assert!(reason.contains("INITIAL_ADMIN_EMAIL"), "{reason}");
    assert!(reason.contains("administrator"), "{reason}");
}

#[sqlx::test]
async fn an_unusable_initial_password_creates_nothing_and_is_not_ready(pool: PgPool) {
    const WEAK: &[(&str, &str)] = &[
        ("INITIAL_ADMIN_EMAIL", "first@example.com"),
        ("INITIAL_ADMIN_PASSWORD", "short"),
    ];
    let status = run(&pool, &config(WEAK)).await;
    assert_eq!(count(&pool, "SELECT count(*) FROM accounts").await, 0);
    let reason = status.check().unwrap_err();
    assert!(reason.contains("INITIAL_ADMIN_PASSWORD"), "{reason}");
    assert!(
        !reason.contains("short"),
        "the secret must not appear in the reason"
    );
}

#[sqlx::test]
async fn an_unfinished_bootstrap_is_not_ready(pool: PgPool) {
    let _ = pool;
    assert_eq!(
        BootstrapStatus::default().check().unwrap_err(),
        "bootstrap has not finished"
    );
}

// Feature 013 (AUD-002): the first administrator is audited with the system as the actor;
// seeded development identities are fixtures and are not.

#[sqlx::test]
async fn the_first_administrator_is_audited_with_the_system_as_the_actor(pool: PgPool) {
    assert_eq!(run(&pool, &config(INITIAL)).await.check(), Ok(()));
    let account: uuid::Uuid = sqlx::query_scalar("SELECT id FROM accounts")
        .fetch_one(&pool)
        .await
        .unwrap();

    let rows = common::audit_rows(&pool).await;
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(row.kind, "account_created");
    assert_eq!(row.actor_kind, "system");
    assert_eq!(row.actor_id, None);
    assert_eq!(row.actor_role, None);
    assert_eq!(row.subject_kind.as_deref(), Some("account"));
    assert_eq!(row.subject_id, Some(account.to_string()));
    assert_eq!(row.after, Some(json!({"role": "admin"})));
    assert_eq!(row.address, None);
    let dump = common::audit_dump(&pool).await.to_lowercase();
    assert!(
        !dump.contains("first.admin"),
        "the initial email is not stored in the log"
    );
    assert!(!dump.contains("a strong initial password"));
}

#[sqlx::test]
async fn running_the_bootstrap_again_or_with_an_admin_present_records_nothing_more(pool: PgPool) {
    assert_eq!(run(&pool, &config(INITIAL)).await.check(), Ok(()));
    assert_eq!(run(&pool, &config(INITIAL)).await.check(), Ok(()));
    assert_eq!(common::audit_rows(&pool).await.len(), 1);
}

#[sqlx::test]
async fn an_existing_administrator_means_no_entry(pool: PgPool) {
    common::insert_account(
        &pool,
        "existing@example.com",
        contracts::auth::Role::Admin,
        "a long password",
    )
    .await;
    assert_eq!(run(&pool, &config(INITIAL)).await.check(), Ok(()));
    assert!(common::audit_rows(&pool).await.is_empty());
}

#[sqlx::test]
async fn seeded_development_identities_are_not_audited(pool: PgPool) {
    assert_eq!(run(&pool, &config(SEED)).await.check(), Ok(()));
    assert!(count(&pool, "SELECT count(*) FROM accounts").await >= 3);
    assert!(common::audit_rows(&pool).await.is_empty());
}

#[sqlx::test]
async fn two_instances_starting_together_audit_the_one_administrator_once(pool: PgPool) {
    let settings = config(INITIAL);
    let (a, b) = tokio::join!(run(&pool, &settings), run(&pool, &settings));
    assert_eq!((a.check(), b.check()), (Ok(()), Ok(())));
    assert_eq!(count(&pool, "SELECT count(*) FROM accounts").await, 1);
    assert_eq!(common::audit_rows(&pool).await.len(), 1);
}

// Feature 007 (QRV-008): the development validator is linked to a bus.

#[sqlx::test]
async fn the_seed_links_the_development_validator_to_its_bus(pool: PgPool) {
    run(&pool, &config(SEED)).await;
    let link: Option<String> =
        sqlx::query_scalar("SELECT bus_device_id FROM devices WHERE id = 'validator-01'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(link.as_deref(), Some("bus-01"));
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM devices WHERE bus_device_id IS NOT NULL"
        )
        .await,
        1,
        "only the validator is linked"
    );
}

#[sqlx::test]
async fn the_seed_repairs_a_missing_link_but_keeps_one_an_administrator_chose(pool: PgPool) {
    run(&pool, &config(SEED)).await;
    sqlx::query("UPDATE devices SET bus_device_id = NULL WHERE id = 'validator-01'")
        .execute(&pool)
        .await
        .unwrap();
    run(&pool, &config(SEED)).await;
    let repaired: Option<String> =
        sqlx::query_scalar("SELECT bus_device_id FROM devices WHERE id = 'validator-01'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(repaired.as_deref(), Some("bus-01"));

    sqlx::query("UPDATE devices SET bus_device_id = 'bus-02' WHERE id = 'validator-01'")
        .execute(&pool)
        .await
        .unwrap();
    run(&pool, &config(SEED)).await;
    let kept: Option<String> =
        sqlx::query_scalar("SELECT bus_device_id FROM devices WHERE id = 'validator-01'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        kept.as_deref(),
        Some("bus-02"),
        "an administrator's choice stays"
    );
}
