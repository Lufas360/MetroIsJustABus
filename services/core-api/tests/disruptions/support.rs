//! Helpers for the 005 tests: 004 rows written directly in SQL (the feed contract is the table,
//! 004 delay-feed.md), worker passes one at a time, and the outbox read back as events.

use chrono::{DateTime, Duration, SubsecRound, Utc};
use contracts::{
    Envelope,
    core_events::{DisruptionChanged, DisruptionScope},
};
use core_api::disruptions::{Config, store::scope_parts, worker};
use sqlx::PgPool;
use uuid::Uuid;

pub use crate::common::live::{MONDAY, S1_TRIP, load_network};

/// The planned trip of [`S1_TRIP`].
pub const S1_PLANNED: &str = "S1-out.wd.1";

/// The current time at PostgreSQL's precision. Linux clocks give nanoseconds and `timestamptz`
/// keeps microseconds, so a time a test writes and reads back must be truncated first (Luís's
/// review of #93; macOS clocks give microseconds, which hid it).
pub fn now_micros() -> DateTime<Utc> {
    Utc::now().trunc_subsecs(6)
}

pub fn ago(minutes: i64) -> DateTime<Utc> {
    now_micros() - Duration::minutes(minutes)
}

/// A `live_trips` row, as 004 writes it when a dated trip becomes active.
pub async fn live_trip(pool: &PgPool, dated: &str, planned: &str) {
    sqlx::query(
        "INSERT INTO live_trips (dated_trip_id, planned_trip_id, service_date, line_id, vehicle_id,
             state, activated_at, last_telemetry_at)
         VALUES ($1, $2, $3::date, 'S1', 'bus-01', 'active', now(), now())",
    )
    .bind(dated)
    .bind(planned)
    .bind(MONDAY)
    .execute(pool)
    .await
    .unwrap();
}

/// Appends a feed entry; returns its `seq`.
pub async fn log(
    pool: &PgPool,
    dated: &str,
    change: &str,
    delay: Option<i32>,
    reason: Option<&str>,
    at: DateTime<Utc>,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO trip_delay_log (dated_trip_id, change, delay_seconds, ended_reason, created_at)
         VALUES ($1, $2, $3, $4, $5) RETURNING seq",
    )
    .bind(dated)
    .bind(change)
    .bind(delay)
    .bind(reason)
    .bind(at)
    .fetch_one(pool)
    .await
    .unwrap()
}

pub async fn delay(pool: &PgPool, seconds: i32, at: DateTime<Utc>) -> i64 {
    log(pool, S1_TRIP, "delay_changed", Some(seconds), None, at).await
}

pub async fn ended(pool: &PgPool, reason: &str, last: i32, at: DateTime<Utc>) -> i64 {
    log(pool, S1_TRIP, "trip_ended", Some(last), Some(reason), at).await
}

pub async fn activated(pool: &PgPool, seconds: Option<i32>, at: DateTime<Utc>) -> i64 {
    log(pool, S1_TRIP, "trip_activated", seconds, None, at).await
}

/// The network and the live trip of [`S1_TRIP`].
pub async fn setup(pool: &PgPool) {
    load_network(pool).await;
    live_trip(pool, S1_TRIP, S1_PLANNED).await;
}

pub async fn pass(pool: &PgPool) -> worker::Pass {
    worker::pass(pool, &Config::default()).await.unwrap()
}

/// Every enqueued `DisruptionChanged`, in publication order.
pub async fn events(pool: &PgPool) -> Vec<Envelope<DisruptionChanged>> {
    let rows: Vec<(serde_json::Value,)> = sqlx::query_as(
        "SELECT payload FROM outbox WHERE subject = 'core.v1.disruption.changed' ORDER BY created_at",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    rows.into_iter()
        .map(|(payload,)| serde_json::from_value(payload).unwrap())
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub id: Uuid,
    pub status: String,
    pub starts_at: DateTime<Utc>,
    pub ends_at: Option<DateTime<Utc>>,
    pub close_cause: Option<String>,
    pub close_pending_since: Option<DateTime<Utc>>,
    pub delay_seconds: Option<i32>,
    pub version: i32,
    pub published_status: Option<String>,
}

/// The automatic disruptions of a dated trip, oldest first.
pub async fn automatic(pool: &PgPool, dated: &str) -> Vec<Row> {
    use sqlx::Row as _;
    sqlx::query(
        "SELECT id, status, starts_at, ends_at, close_cause, close_pending_since, delay_seconds,
                version, published_status
         FROM disruptions WHERE origin = 'automatic' AND dated_trip_id = $1
         ORDER BY created_at, id",
    )
    .bind(dated)
    .fetch_all(pool)
    .await
    .unwrap()
    .iter()
    .map(|row| Row {
        id: row.get("id"),
        status: row.get("status"),
        starts_at: row.get("starts_at"),
        ends_at: row.get("ends_at"),
        close_cause: row.get("close_cause"),
        close_pending_since: row.get("close_pending_since"),
        delay_seconds: row.get("delay_seconds"),
        version: row.get("version"),
        published_status: row.get("published_status"),
    })
    .collect()
}

/// An operator disruption written directly, as published (the staff routes are US3).
pub async fn operator_disruption(
    pool: &PgPool,
    kind: &str,
    scopes: &[DisruptionScope],
    starts_at: DateTime<Utc>,
    ends_at: Option<DateTime<Utc>>,
) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO disruptions (id, origin, source, operator_controlled, kind, status, starts_at,
             ends_at, description, published_status, published_starts_at, published_ends_at)
         VALUES ($1, 'operator', 'operator', true, $2, 'active', $3, $4, 'Operator notice',
                 'active', $3, $4)",
    )
    .bind(id)
    .bind(kind)
    .bind(starts_at)
    .bind(ends_at)
    .execute(pool)
    .await
    .unwrap();
    for scope in scopes {
        let (kind, target) = scope_parts(scope);
        sqlx::query(
            "INSERT INTO disruption_scopes (disruption_id, kind, target_id) VALUES ($1, $2, $3)",
        )
        .bind(id)
        .bind(kind)
        .bind(target)
        .execute(pool)
        .await
        .unwrap();
    }
    id
}

pub async fn mark(pool: &PgPool, dated: &str) -> Option<(i64, DateTime<Utc>)> {
    sqlx::query_as(
        "SELECT latest_seq, first_pending_at FROM disruption_feed_pending WHERE dated_trip_id = $1",
    )
    .bind(dated)
    .fetch_optional(pool)
    .await
    .unwrap()
}

pub async fn cursor(pool: &PgPool, dated: &str) -> Option<i64> {
    sqlx::query_scalar("SELECT last_seq FROM disruption_feed_cursors WHERE dated_trip_id = $1")
        .bind(dated)
        .fetch_optional(pool)
        .await
        .unwrap()
}

pub async fn history(pool: &PgPool, id: Uuid) -> Vec<(String, bool)> {
    sqlx::query_as(
        "SELECT cause, published FROM disruption_changes WHERE disruption_id = $1 ORDER BY id",
    )
    .bind(id)
    .fetch_all(pool)
    .await
    .unwrap()
}
