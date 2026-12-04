//! 005 T013: reading 004's delay feed through the pending mark (research R2, DIS-006, DIS-007).

use std::time::Duration;

use core_api::disruptions::{Config, store::apply_trip};
use sqlx::PgPool;

use crate::support::*;

#[sqlx::test]
async fn an_insert_marks_its_trip_in_the_same_transaction(pool: PgPool) {
    setup(&pool).await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::query(
        "INSERT INTO trip_delay_log (dated_trip_id, change, delay_seconds) VALUES ($1, 'delay_changed', 120)",
    )
    .bind(S1_TRIP)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(
        mark(&pool, S1_TRIP).await,
        None,
        "a rolled-back insert leaves no mark"
    );

    let at = ago(2);
    let first = delay(&pool, 120, at).await;
    assert_eq!(mark(&pool, S1_TRIP).await, Some((first, at)));
    let second = delay(&pool, 130, ago(1)).await;
    // The mark keeps the oldest unread entry's time and follows the newest seq.
    assert_eq!(mark(&pool, S1_TRIP).await, Some((second, at)));
}

#[sqlx::test]
async fn a_pass_reads_a_trip_to_its_latest_entry_and_clears_the_mark(pool: PgPool) {
    setup(&pool).await;
    let mut last = 0;
    for n in 0..150 {
        // 150 entries: a disruption opens at the first and its delay keeps changing above 300.
        last = delay(
            &pool,
            301 + n,
            ago(60) + chrono::Duration::seconds(n.into()),
        )
        .await;
    }
    let report = pass(&pool).await;
    assert_eq!(report.entries, 150);
    assert_eq!(cursor(&pool, S1_TRIP).await, Some(last));
    assert_eq!(mark(&pool, S1_TRIP).await, None);
    assert_eq!(automatic(&pool, S1_TRIP).await.len(), 1);
    assert_eq!(
        events(&pool).await.len(),
        1,
        "only the net change is published"
    );
    // Nothing new: the next pass reads nothing and publishes nothing.
    assert_eq!(pass(&pool).await.entries, 0);
    assert_eq!(events(&pool).await.len(), 1);
}

/// 005 has read to seq 10 while 004 commits seq 11 before 005 clears the mark: the mark stays.
#[sqlx::test]
async fn an_entry_committed_while_a_trip_is_applied_keeps_the_mark(pool: PgPool) {
    setup(&pool).await;
    let read_to = delay(&pool, 120, ago(3)).await;

    // 004's transaction inserts seq 11 and holds the mark row until it commits.
    let mut telemetry = pool.begin().await.unwrap();
    let late: (i64, chrono::DateTime<chrono::Utc>) = sqlx::query_as(
        "INSERT INTO trip_delay_log (dated_trip_id, change, delay_seconds)
         VALUES ($1, 'delay_changed', 360) RETURNING seq, created_at",
    )
    .bind(S1_TRIP)
    .fetch_one(&mut *telemetry)
    .await
    .unwrap();

    let applying = tokio::spawn({
        let pool = pool.clone();
        async move {
            apply_trip(&pool, S1_TRIP, &Config::default())
                .await
                .unwrap()
        }
    });
    // The pass reads only the committed entry, then waits on the mark row for 004's commit.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(
        !applying.is_finished(),
        "the clear waits for 004's transaction"
    );
    telemetry.commit().await.unwrap();
    let applied = applying.await.unwrap();

    assert_eq!(applied.entries, 1);
    assert_eq!(cursor(&pool, S1_TRIP).await, Some(read_to));
    assert_eq!(mark(&pool, S1_TRIP).await, Some((late.0, late.1)));
    assert!(automatic(&pool, S1_TRIP).await.is_empty());

    // The next pass applies seq 11 (a crossing) and clears the mark.
    pass(&pool).await;
    assert_eq!(cursor(&pool, S1_TRIP).await, Some(late.0));
    assert_eq!(mark(&pool, S1_TRIP).await, None);
    assert_eq!(automatic(&pool, S1_TRIP).await.len(), 1);
}

#[sqlx::test]
async fn entries_committed_days_later_are_applied_and_close_the_disruption(pool: PgPool) {
    setup(&pool).await;
    delay(&pool, 301, ago(3 * 24 * 60)).await;
    pass(&pool).await;
    assert_eq!(automatic(&pool, S1_TRIP).await[0].status, "active");
    // Processing stops; the delay returns and the trip ends by silence two days ago.
    delay(&pool, 200, ago(2 * 24 * 60)).await;
    ended(&pool, "silence", 200, ago(2 * 24 * 60 - 30)).await;
    // Processing restarts: no time window loses them.
    pass(&pool).await;
    let rows = automatic(&pool, S1_TRIP).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].status, "closed");
    assert_eq!(rows[0].close_cause.as_deref(), Some("hold_end"));
    let statuses: Vec<_> = events(&pool).await.iter().map(|e| e.data.status).collect();
    assert_eq!(
        statuses,
        [
            contracts::core_events::DisruptionStatus::Active,
            contracts::core_events::DisruptionStatus::Closed
        ]
    );
}

#[sqlx::test]
async fn two_workers_at_once_apply_each_entry_once(pool: PgPool) {
    setup(&pool).await;
    for n in 0..20 {
        delay(
            &pool,
            290 + n * 3,
            ago(30) + chrono::Duration::seconds(n.into()),
        )
        .await;
    }
    let config = Config::default();
    let (a, b) = tokio::join!(
        core_api::disruptions::worker::pass(&pool, &config),
        core_api::disruptions::worker::pass(&pool, &config)
    );
    assert_eq!(a.unwrap().entries + b.unwrap().entries, 20);
    assert_eq!(automatic(&pool, S1_TRIP).await.len(), 1);
    assert_eq!(events(&pool).await.len(), 1);
    assert_eq!(mark(&pool, S1_TRIP).await, None);
}

#[sqlx::test]
async fn a_failure_before_commit_leaves_cursor_and_mark_and_the_next_pass_applies_once(
    pool: PgPool,
) {
    setup(&pool).await;
    let seq = delay(&pool, 400, ago(5)).await;
    // Make writing the disruption fail inside the trip's transaction.
    sqlx::raw_sql(
        "CREATE FUNCTION fail_insert() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN RAISE EXCEPTION 'injected failure'; END; $$;
         CREATE TRIGGER fail_insert BEFORE INSERT ON disruptions
             FOR EACH ROW EXECUTE FUNCTION fail_insert();",
    )
    .execute(&pool)
    .await
    .unwrap();
    let report = pass(&pool).await;
    assert_eq!(report.failures, 1);
    assert_eq!(
        cursor(&pool, S1_TRIP).await,
        None,
        "the cursor row rolled back too"
    );
    assert_eq!(mark(&pool, S1_TRIP).await.map(|m| m.0), Some(seq));
    assert!(events(&pool).await.is_empty());

    sqlx::raw_sql("DROP TRIGGER fail_insert ON disruptions")
        .execute(&pool)
        .await
        .unwrap();
    pass(&pool).await;
    pass(&pool).await;
    assert_eq!(automatic(&pool, S1_TRIP).await.len(), 1);
    assert_eq!(events(&pool).await.len(), 1);
}

#[sqlx::test]
async fn the_backfill_marks_every_trip_with_unread_entries(pool: PgPool) {
    setup(&pool).await;
    live_trip(&pool, "S1-out.wd.2@2026-11-16", "S1-out.wd.2").await;
    let first_at = ago(30);
    delay(&pool, 100, first_at).await;
    let last = delay(&pool, 200, ago(20)).await;
    let other = log(
        &pool,
        "S1-out.wd.2@2026-11-16",
        "delay_changed",
        Some(50),
        None,
        ago(10),
    )
    .await;
    // A database that already had feed entries when 0009 was applied had no marks.
    sqlx::query("DELETE FROM disruption_feed_pending")
        .execute(&pool)
        .await
        .unwrap();
    let marked: i64 = sqlx::query_scalar("SELECT disruption_feed_backfill()")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(marked, 2);
    assert_eq!(mark(&pool, S1_TRIP).await, Some((last, first_at)));
    assert_eq!(
        mark(&pool, "S1-out.wd.2@2026-11-16").await.map(|m| m.0),
        Some(other)
    );
    // Until the backlog is applied, processing reports behind (DIS-027).
    let mut conn = pool.acquire().await.unwrap();
    let status = core_api::disruptions::store::processing(&mut conn, &Config::default())
        .await
        .unwrap();
    assert!(status.may_be_out_of_date);
}
