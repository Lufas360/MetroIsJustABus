//! Integration tests for expand/contract migration rollback tolerance (ADR 0004, NFR-05/07).

use std::borrow::Cow;
use std::sync::LazyLock;
use std::time::Duration;

use sqlx::PgPool;
use sqlx::migrate::{MigrateError, Migration, MigrationType, Migrator};

fn make_migrator(migrations: Vec<Migration>) -> Migrator {
    Migrator {
        migrations: Cow::Owned(migrations),
        ignore_missing: false,
        locking: true,
        no_tx: false,
    }
}

fn v1_migration() -> Migration {
    Migration::new(
        1,
        Cow::Borrowed("create_base_table"),
        MigrationType::Simple,
        Cow::Borrowed("CREATE TABLE migration_test_v1 (id INT PRIMARY KEY);"),
        false,
    )
}

fn v1_modified_migration() -> Migration {
    Migration::new(
        1,
        Cow::Borrowed("create_base_table"),
        MigrationType::Simple,
        Cow::Borrowed("CREATE TABLE migration_test_v1 (id BIGINT PRIMARY KEY);"),
        false,
    )
}

fn v2_migration() -> Migration {
    Migration::new(
        2,
        Cow::Borrowed("create_expand_table"),
        MigrationType::Simple,
        Cow::Borrowed("CREATE TABLE migration_test_v2 (id INT PRIMARY KEY);"),
        false,
    )
}

static OLDER_V1_MIGRATOR: LazyLock<Migrator> =
    LazyLock::new(|| make_migrator(vec![v1_migration()]));
static NEWER_V1_V2_MIGRATOR: LazyLock<Migrator> =
    LazyLock::new(|| make_migrator(vec![v1_migration(), v2_migration()]));
static ONLY_V2_MIGRATOR: LazyLock<Migrator> = LazyLock::new(|| make_migrator(vec![v2_migration()]));
static MODIFIED_V1_MIGRATOR: LazyLock<Migrator> =
    LazyLock::new(|| make_migrator(vec![v1_modified_migration()]));

#[sqlx::test]
async fn older_migrator_tolerates_newer_applied_migration(pool: PgPool) {
    NEWER_V1_V2_MIGRATOR.run(&pool).await.unwrap();

    let raw_error = OLDER_V1_MIGRATOR
        .run(&pool)
        .await
        .expect_err("raw sqlx::migrate::Migrator::run should reject unknown applied migrations");
    assert!(
        matches!(raw_error, MigrateError::VersionMissing(2)),
        "expected VersionMissing(2), got {raw_error:?}"
    );

    platform::run_migrations(&pool, &OLDER_V1_MIGRATOR)
        .await
        .expect("tolerant migration runner should accept newer applied migrations");
}

#[sqlx::test]
async fn older_migrator_still_applies_pending_known_migration_with_newer_applied(pool: PgPool) {
    ONLY_V2_MIGRATOR.run(&pool).await.unwrap();

    platform::run_migrations(&pool, &OLDER_V1_MIGRATOR)
        .await
        .expect("tolerant migration runner should still apply pending known migrations");

    let v1_table_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM information_schema.tables WHERE table_name = 'migration_test_v1')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(v1_table_exists, "pending migration v1 should be applied");
}

#[sqlx::test]
async fn known_migration_checksum_mismatch_still_fails(pool: PgPool) {
    OLDER_V1_MIGRATOR.run(&pool).await.unwrap();

    let error = platform::run_migrations(&pool, &MODIFIED_V1_MIGRATOR)
        .await
        .expect_err("checksum mismatch on a known migration must still fail");
    assert!(
        matches!(error, MigrateError::VersionMismatch(1)),
        "expected VersionMismatch(1), got {error:?}"
    );
}

#[sqlx::test]
async fn migrate_with_retry_completes_when_newer_migration_is_already_applied(pool: PgPool) {
    NEWER_V1_V2_MIGRATOR.run(&pool).await.unwrap();

    tokio::time::timeout(
        Duration::from_secs(5),
        platform::migrate_with_retry(pool.clone(), &OLDER_V1_MIGRATOR),
    )
    .await
    .expect("migrate_with_retry should complete promptly instead of looping on VersionMissing");
}
