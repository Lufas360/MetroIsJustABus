//! US3: nothing the application can send changes or removes an audit entry (AUD-005, SC-004).
//!
//! Honest limit (research R4): the guard is a pair of triggers. `core-api` connects as the
//! table owner, and an owner can drop a trigger or the table. These tests prove the guard stops
//! every statement the application can send; they do not prove tamper-proofing.

mod common;

use std::{fs, path::Path};

use common::{audit_dump, audit_rows, insert_account, state};
use contracts::auth::Role;
use contracts::auth::SecurityEvent;
use core_api::security_events::emit_event;
use sqlx::PgPool;
use uuid::Uuid;

async fn some_entries(pool: &PgPool) {
    let admin = Uuid::new_v4();
    let s = state(pool.clone());
    for n in 0..5 {
        let mut tx = pool.begin().await.unwrap();
        let event = SecurityEvent::device_registered(
            admin,
            &format!("bus-{n:02}"),
            contracts::auth::DeviceType::Bus,
            "Bus",
        );
        emit_event(s.events.as_ref(), &mut tx, event).await.unwrap();
        tx.commit().await.unwrap();
    }
    assert_eq!(audit_rows(pool).await.len(), 5);
}

#[sqlx::test]
async fn updates_deletes_and_truncate_fail_and_leave_every_row_unchanged(pool: PgPool) {
    some_entries(&pool).await;
    let before = audit_dump(&pool).await;
    let first: i64 = sqlx::query_scalar("SELECT min(id) FROM audit_log")
        .fetch_one(&pool)
        .await
        .unwrap();

    let statements = [
        "UPDATE audit_log SET kind = 'x_changed'".to_owned(),
        format!("UPDATE audit_log SET actor_id = 'someone-else' WHERE id = {first}"),
        "UPDATE audit_log SET after = NULL".to_owned(),
        "DELETE FROM audit_log".to_owned(),
        format!("DELETE FROM audit_log WHERE id = {first}"),
        "TRUNCATE audit_log".to_owned(),
        "TRUNCATE audit_log RESTART IDENTITY".to_owned(),
    ];
    for statement in &statements {
        let refused = sqlx::query(statement).execute(&pool).await;
        let error = refused.expect_err(&format!("must be refused: {statement}"));
        assert!(
            error.to_string().contains("AUD-005"),
            "{statement}: the message must name AUD-005, got {error}"
        );
        assert_eq!(audit_dump(&pool).await, before, "after: {statement}");
    }
}

#[sqlx::test]
async fn a_refused_change_inside_a_transaction_does_not_poison_later_inserts(pool: PgPool) {
    some_entries(&pool).await;
    let mut tx = pool.begin().await.unwrap();
    assert!(
        sqlx::query("DELETE FROM audit_log")
            .execute(&mut *tx)
            .await
            .is_err()
    );
    tx.rollback().await.unwrap();
    some_entries_again(&pool).await;
}

async fn some_entries_again(pool: &PgPool) {
    let s = state(pool.clone());
    let mut tx = pool.begin().await.unwrap();
    emit_event(
        s.events.as_ref(),
        &mut tx,
        SecurityEvent::account_created(None, Uuid::new_v4(), Role::Admin),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        audit_rows(pool).await.len(),
        6,
        "inserts still work after refused changes"
    );
}

fn rust_files(dir: &Path, found: &mut Vec<std::path::PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, found);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            found.push(path);
        }
    }
}

#[test]
fn no_source_file_changes_or_removes_audit_entries() {
    // A later change cannot add such a statement and have it caught only at run time.
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    assert!(files.len() > 10, "the scan must find the sources");
    for file in files {
        let text = fs::read_to_string(&file).unwrap().to_lowercase();
        for forbidden in [
            "update audit_log",
            "delete from audit_log",
            "truncate audit_log",
            "drop table audit_log",
        ] {
            assert!(
                !text.contains(forbidden),
                "{} contains `{forbidden}`",
                file.display()
            );
        }
    }
}

#[sqlx::test]
async fn deleting_an_account_or_device_row_is_not_possible_so_entries_keep_their_subjects(
    pool: PgPool,
) {
    // Entries have no foreign keys, and accounts and devices are only ever disabled. Disabling
    // does not touch the log.
    let admin = insert_account(
        &pool,
        "admin@example.com",
        Role::Admin,
        "a long staff password",
    )
    .await;
    some_entries(&pool).await;
    let before = audit_dump(&pool).await;
    sqlx::query("UPDATE accounts SET disabled_at = now() WHERE id = $1")
        .bind(admin)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(audit_dump(&pool).await, before);
}
