//! 005 T014: automatic disruptions end to end through worker passes (Story 1; DIS-001 to DIS-007,
//! DIS-015 to DIS-017, DIS-026; SC-001, SC-004, SC-005, SC-010).

use contracts::{
    core_events::{DisruptionKind, DisruptionScope, DisruptionSource, DisruptionStatus},
    disruptions::AUTOMATIC_DESCRIPTION,
};
use sqlx::PgPool;

use crate::support::*;

fn statuses(
    events: &[contracts::Envelope<contracts::core_events::DisruptionChanged>],
) -> Vec<DisruptionStatus> {
    events.iter().map(|e| e.data.status).collect()
}

#[sqlx::test]
async fn a_delay_over_5_minutes_opens_one_disruption_and_publishes_it(pool: PgPool) {
    setup(&pool).await;
    delay(&pool, 240, ago(4)).await;
    pass(&pool).await;
    assert!(automatic(&pool, S1_TRIP).await.is_empty());
    let opened_at = ago(3);
    delay(&pool, 301, opened_at).await;
    pass(&pool).await;

    let rows = automatic(&pool, S1_TRIP).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].status, "active");
    let events = events(&pool).await;
    assert_eq!(events.len(), 1);
    let event = &events[0];
    assert_eq!(event.schema_version, 1);
    assert_eq!(event.data.disruption_id, rows[0].id);
    assert_eq!(
        event.data.scopes,
        [DisruptionScope::Trip(S1_PLANNED.into())]
    );
    assert_eq!(event.data.kind, DisruptionKind::Delay);
    assert_eq!(event.data.status, DisruptionStatus::Active);
    assert_eq!(event.data.source, DisruptionSource::Telemetry);
    assert_eq!(event.data.description, AUTOMATIC_DESCRIPTION);
    assert_eq!(
        event.data.delay_minutes,
        Some(6),
        "301 seconds rounds up to 6 minutes"
    );
    assert_eq!(event.data.starts_at, Some(opened_at));
    assert_eq!(event.data.ends_at, None);
}

#[sqlx::test]
async fn exactly_300_seconds_unknown_and_negative_delays_open_nothing(pool: PgPool) {
    setup(&pool).await;
    activated(&pool, None, ago(5)).await;
    delay(&pool, -600, ago(4)).await;
    delay(&pool, 299, ago(3)).await;
    delay(&pool, 300, ago(2)).await;
    pass(&pool).await;
    assert!(automatic(&pool, S1_TRIP).await.is_empty());
    assert!(events(&pool).await.is_empty());
}

#[sqlx::test]
async fn twenty_changes_above_5_minutes_publish_nothing_after_the_first(pool: PgPool) {
    setup(&pool).await;
    delay(&pool, 301, ago(40)).await;
    pass(&pool).await;
    for n in 0..20 {
        delay(&pool, 310 + n * 7, ago(39 - i64::from(n))).await;
        pass(&pool).await;
    }
    assert_eq!(events(&pool).await.len(), 1, "SC-005");
    let rows = automatic(&pool, S1_TRIP).await;
    assert_eq!(rows[0].delay_seconds, Some(310 + 19 * 7));
    assert_eq!(
        rows[0].version, 1,
        "a delay-only change does not bump the version (R5)"
    );
}

#[sqlx::test]
async fn a_dip_within_the_hold_publishes_no_close(pool: PgPool) {
    setup(&pool).await;
    delay(&pool, 301, ago(3)).await;
    pass(&pool).await;
    delay(&pool, 290, ago(2)).await;
    pass(&pool).await;
    assert!(
        automatic(&pool, S1_TRIP).await[0]
            .close_pending_since
            .is_some()
    );
    delay(&pool, 305, ago(1)).await;
    pass(&pool).await;
    let rows = automatic(&pool, S1_TRIP).await;
    assert_eq!(rows[0].status, "active");
    assert_eq!(rows[0].close_pending_since, None);
    assert_eq!(statuses(&events(&pool).await), [DisruptionStatus::Active]);
}

#[sqlx::test]
async fn a_completed_hold_closes_and_a_later_crossing_reopens_the_same_id(pool: PgPool) {
    setup(&pool).await;
    delay(&pool, 301, ago(10)).await;
    pass(&pool).await;
    let dip = ago(9);
    delay(&pool, 290, dip).await;
    pass(&pool).await; // the hold started 9 minutes ago and the timer closes it
    let closed = automatic(&pool, S1_TRIP).await;
    assert_eq!(closed[0].status, "closed");
    assert_eq!(closed[0].close_cause.as_deref(), Some("hold_end"));
    assert_eq!(
        closed[0].ends_at,
        Some(dip + chrono::Duration::minutes(5)),
        "closed at the hold's end"
    );

    let reopened_at = ago(1);
    delay(&pool, 305, reopened_at).await;
    pass(&pool).await;
    let rows = automatic(&pool, S1_TRIP).await;
    assert_eq!(rows.len(), 1, "the same disruption reopens");
    assert_eq!(rows[0].id, closed[0].id);
    assert_eq!(rows[0].status, "active");
    assert_eq!(rows[0].starts_at, reopened_at);
    assert_eq!(rows[0].ends_at, None);

    let events = events(&pool).await;
    assert_eq!(
        statuses(&events),
        [
            DisruptionStatus::Active,
            DisruptionStatus::Closed,
            DisruptionStatus::Active
        ]
    );
    assert!(
        events[1].data.ends_at.is_some(),
        "the closed event carries the end"
    );
    assert_eq!(events[2].data.starts_at, Some(reopened_at));
    // The earlier period stays in the history.
    let causes: Vec<_> = history(&pool, rows[0].id)
        .await
        .into_iter()
        .map(|h| h.0)
        .collect();
    assert_eq!(causes, ["delay_feed", "hold_end", "delay_feed"]);
}

#[sqlx::test]
async fn the_last_stop_closes_at_once(pool: PgPool) {
    setup(&pool).await;
    delay(&pool, 301, ago(3)).await;
    pass(&pool).await;
    ended(&pool, "last_stop", 301, ago(2)).await;
    pass(&pool).await;
    let rows = automatic(&pool, S1_TRIP).await;
    assert_eq!(rows[0].close_cause.as_deref(), Some("last_stop"));
    assert_eq!(
        statuses(&events(&pool).await),
        [DisruptionStatus::Active, DisruptionStatus::Closed]
    );
}

#[sqlx::test]
async fn silence_then_reactivation_still_late_within_the_hold_publishes_nothing(pool: PgPool) {
    setup(&pool).await;
    delay(&pool, 301, ago(4)).await;
    pass(&pool).await;
    ended(&pool, "silence", 301, ago(3)).await;
    pass(&pool).await;
    activated(&pool, Some(320), ago(1)).await;
    pass(&pool).await;
    assert_eq!(automatic(&pool, S1_TRIP).await[0].close_pending_since, None);
    assert_eq!(statuses(&events(&pool).await), [DisruptionStatus::Active]);
}

#[sqlx::test]
async fn a_backlog_that_opens_and_closes_publishes_nothing_and_stays_off_the_passenger_list(
    pool: PgPool,
) {
    setup(&pool).await;
    delay(&pool, 301, ago(30)).await;
    delay(&pool, 200, ago(29)).await;
    delay(&pool, 400, ago(20)).await;
    delay(&pool, 100, ago(19)).await;
    pass(&pool).await;
    let rows = automatic(&pool, S1_TRIP).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].status, "closed");
    assert_eq!(rows[0].published_status, None);
    assert!(events(&pool).await.is_empty(), "DIS-007");
    let causes: Vec<_> = history(&pool, rows[0].id).await;
    assert!(
        causes.iter().all(|(_, published)| !published),
        "kept in the history only"
    );
}

#[sqlx::test]
async fn a_backlog_ending_in_a_running_hold_waits_and_a_later_crossing_publishes(pool: PgPool) {
    setup(&pool).await;
    delay(&pool, 301, ago(2)).await;
    delay(&pool, 250, ago(1)).await;
    pass(&pool).await;
    let rows = automatic(&pool, S1_TRIP).await;
    assert_eq!(rows[0].status, "active");
    assert!(rows[0].close_pending_since.is_some());
    assert!(
        events(&pool).await.is_empty(),
        "nothing while the hold runs"
    );
    delay(&pool, 320, chrono::Utc::now()).await;
    pass(&pool).await;
    assert_eq!(statuses(&events(&pool).await), [DisruptionStatus::Active]);
}

#[sqlx::test]
async fn a_never_published_disruption_whose_hold_completes_closes_with_no_event(pool: PgPool) {
    setup(&pool).await;
    delay(&pool, 301, ago(8)).await;
    delay(&pool, 250, ago(7)).await;
    pass(&pool).await; // applied together, then the timer closes it: the hold began 7 minutes ago
    let rows = automatic(&pool, S1_TRIP).await;
    assert_eq!(rows[0].status, "closed");
    assert!(events(&pool).await.is_empty());
}

#[sqlx::test]
async fn the_same_entries_read_again_add_nothing(pool: PgPool) {
    setup(&pool).await;
    delay(&pool, 301, ago(2)).await;
    pass(&pool).await;
    // A restart re-runs the pass; the pending mark is gone and the cursor is past the entry.
    pass(&pool).await;
    sqlx::query("SELECT disruption_feed_backfill()")
        .execute(&pool)
        .await
        .unwrap();
    pass(&pool).await;
    assert_eq!(automatic(&pool, S1_TRIP).await.len(), 1);
    assert_eq!(events(&pool).await.len(), 1);
}

#[sqlx::test]
async fn an_operator_cancellation_or_delay_on_the_trip_blocks_a_crossing(pool: PgPool) {
    setup(&pool).await;
    operator_disruption(
        &pool,
        "cancellation",
        &[DisruptionScope::Trip(S1_PLANNED.into())],
        ago(60),
        None,
    )
    .await;
    delay(&pool, 400, ago(1)).await;
    pass(&pool).await;
    assert!(automatic(&pool, S1_TRIP).await.is_empty(), "DIS-026");
}

#[sqlx::test]
async fn a_diversion_on_the_trip_or_a_delay_on_its_line_does_not_block(pool: PgPool) {
    setup(&pool).await;
    operator_disruption(
        &pool,
        "diversion",
        &[DisruptionScope::Trip(S1_PLANNED.into())],
        ago(60),
        None,
    )
    .await;
    operator_disruption(
        &pool,
        "delay",
        &[DisruptionScope::Line("S1".into())],
        ago(60),
        None,
    )
    .await;
    // An ended cancellation on the trip does not block either.
    operator_disruption(
        &pool,
        "cancellation",
        &[DisruptionScope::Trip(S1_PLANNED.into())],
        ago(60),
        Some(ago(30)),
    )
    .await;
    delay(&pool, 400, ago(1)).await;
    pass(&pool).await;
    assert_eq!(automatic(&pool, S1_TRIP).await.len(), 1);
}

/// Owner decision (2026-11-29): an ended trip's delay is unknown, so coming back late after the
/// hold reopens the disruption.
#[sqlx::test]
async fn a_trip_back_late_after_silence_and_a_completed_hold_reopens(pool: PgPool) {
    setup(&pool).await;
    delay(&pool, 400, ago(20)).await;
    pass(&pool).await;
    ended(&pool, "silence", 400, ago(15)).await;
    pass(&pool).await; // the hold began 15 minutes ago: the timer closes it
    let closed = automatic(&pool, S1_TRIP).await;
    assert_eq!(closed[0].status, "closed");
    let back = ago(1);
    activated(&pool, Some(400), back).await;
    pass(&pool).await;
    let rows = automatic(&pool, S1_TRIP).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, closed[0].id);
    assert_eq!(rows[0].status, "active");
    assert_eq!(rows[0].starts_at, back);
    assert_eq!(
        statuses(&events(&pool).await),
        [
            DisruptionStatus::Active,
            DisruptionStatus::Closed,
            DisruptionStatus::Active
        ]
    );
}

#[sqlx::test]
async fn a_trip_back_late_after_silence_stays_blocked_by_an_operator_cancellation(pool: PgPool) {
    setup(&pool).await;
    delay(&pool, 400, ago(20)).await;
    pass(&pool).await;
    ended(&pool, "silence", 400, ago(15)).await;
    pass(&pool).await;
    operator_disruption(
        &pool,
        "cancellation",
        &[DisruptionScope::Trip(S1_PLANNED.into())],
        ago(5),
        None,
    )
    .await;
    activated(&pool, Some(400), ago(1)).await;
    pass(&pool).await;
    assert_eq!(
        automatic(&pool, S1_TRIP).await[0].status,
        "closed",
        "DIS-026"
    );
}

/// The version a staff save sends as `expected_version` (DIS-011, research R5): a delay-only
/// change leaves it, so the save is accepted; a status change moves it, so the save is refused.
/// The staff save itself is US3 (T026); this pins the version it compares with.
#[sqlx::test]
async fn the_version_a_staff_save_checks_survives_delay_changes_but_not_a_status_change(
    pool: PgPool,
) {
    setup(&pool).await;
    delay(&pool, 301, ago(10)).await;
    pass(&pool).await;
    let read_by_staff = automatic(&pool, S1_TRIP).await[0].version;
    // Delay-only changes: all above 300, so no hold starts and the status never changes.
    for (n, seconds) in [360, 420, 380, 330].into_iter().enumerate() {
        delay(&pool, seconds, ago(9 - n as i64)).await;
        pass(&pool).await;
    }
    let row = &automatic(&pool, S1_TRIP).await[0];
    assert_eq!(row.status, "active");
    assert_eq!(
        row.version, read_by_staff,
        "a save after delay-only changes is accepted"
    );

    ended(&pool, "last_stop", 330, ago(1)).await;
    pass(&pool).await;
    let row = &automatic(&pool, S1_TRIP).await[0];
    assert_eq!(row.status, "closed");
    assert_ne!(
        row.version, read_by_staff,
        "a save after a status change is refused"
    );
}

/// The database clock decides when a hold ends (research R3): `close_expired_holds` closes an
/// automatic disruption only once its hold has passed, at the hold's end.
#[sqlx::test]
async fn the_database_hold_timer_closes_only_once_the_hold_has_passed(pool: PgPool) {
    use core_api::disruptions::{Config, store::close_expired_holds};
    setup(&pool).await;
    delay(&pool, 301, ago(10)).await;
    delay(&pool, 290, ago(4)).await;
    pass(&pool).await;
    assert_eq!(
        close_expired_holds(&pool, &Config::default())
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        automatic(&pool, S1_TRIP).await[0].status,
        "active",
        "4 minutes into the hold"
    );

    let since: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(
        "UPDATE disruptions SET close_pending_since = now() - interval '6 minutes'
         RETURNING close_pending_since",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        close_expired_holds(&pool, &Config::default())
            .await
            .unwrap(),
        1
    );
    let row = &automatic(&pool, S1_TRIP).await[0];
    assert_eq!(row.status, "closed");
    assert_eq!(row.close_cause.as_deref(), Some("hold_end"));
    assert_eq!(row.ends_at, Some(since + chrono::Duration::minutes(5)));
}

/// The timer waits for unread entries recorded within the hold: here a crossing that cancels it.
#[sqlx::test]
async fn the_hold_timer_waits_for_unread_entries_recorded_within_the_hold(pool: PgPool) {
    use core_api::disruptions::{Config, store::close_expired_holds};
    setup(&pool).await;
    delay(&pool, 301, ago(12)).await;
    delay(&pool, 290, ago(10)).await;
    pass(&pool).await; // published; then the timer would close it: the hold began 10 minutes ago
    // ... but suppose the pass above ran before this entry was read: back to 400, 2 minutes into
    // the hold. Undo the close the pass just made so the timer sees the hold again.
    sqlx::query(
        "UPDATE disruptions SET status = 'active', close_cause = NULL, ends_at = NULL,
             close_pending_since = now() - interval '10 minutes'",
    )
    .execute(&pool)
    .await
    .unwrap();
    delay(&pool, 400, ago(8)).await; // unread, inside the hold
    assert_eq!(
        close_expired_holds(&pool, &Config::default())
            .await
            .unwrap(),
        0
    );
    pass(&pool).await; // reads the crossing: the close is cancelled
    let row = &automatic(&pool, S1_TRIP).await[0];
    assert_eq!(row.status, "active");
    assert_eq!(row.close_pending_since, None);
}

/// Story 1 scenario 11 with a vehicle moving on: a replacement within the hold publishes nothing;
/// with none, the disruption closes once the hold ends and one closed event is published.
#[sqlx::test]
async fn a_vehicle_moving_on_holds_and_closes_only_if_no_replacement_comes(pool: PgPool) {
    setup(&pool).await;
    delay(&pool, 301, ago(20)).await;
    pass(&pool).await;
    ended(&pool, "vehicle_moved_on", 301, ago(19)).await;
    activated(&pool, Some(330), ago(17)).await; // the replacement bus, within the hold
    pass(&pool).await;
    assert_eq!(automatic(&pool, S1_TRIP).await[0].status, "active");
    assert_eq!(statuses(&events(&pool).await), [DisruptionStatus::Active]);

    ended(&pool, "vehicle_moved_on", 330, ago(10)).await; // no replacement this time
    pass(&pool).await;
    let row = &automatic(&pool, S1_TRIP).await[0];
    assert_eq!(row.status, "closed");
    assert_eq!(row.close_cause.as_deref(), Some("hold_end"));
    assert_eq!(
        statuses(&events(&pool).await),
        [DisruptionStatus::Active, DisruptionStatus::Closed]
    );
}
