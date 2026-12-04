//! The background pass of feature 005 (research R1, R2, R10): about every second, apply the
//! unread delay-feed entries of each pending trip, then close the holds that have passed, then
//! record the pass. Started from `main.rs` next to the outbox relay.

use std::time::Duration;

use platform::BoxError;
use sqlx::PgPool;

use super::{Config, staff, store};

/// How many pending trips one pass takes, oldest first.
const TRIPS_PER_PASS: i64 = 200;

/// What one pass did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pass {
    pub trips: usize,
    pub entries: usize,
    pub published: usize,
    pub holds_closed: usize,
    pub failures: usize,
}

/// One pass. A trip that fails is logged with its reason and retried next pass; the pass is
/// recorded as complete (DIS-027) only when nothing failed, so repeated failures show as
/// processing behind.
pub async fn pass(db: &PgPool, config: &Config) -> Result<Pass, BoxError> {
    let trips: Vec<String> = sqlx::query_scalar(
        "SELECT dated_trip_id FROM disruption_feed_pending ORDER BY first_pending_at LIMIT $1",
    )
    .bind(TRIPS_PER_PASS)
    .fetch_all(db)
    .await?;
    let mut report = Pass::default();
    for trip in &trips {
        match store::apply_trip(db, trip, config).await {
            Ok(applied) => {
                report.trips += usize::from(!applied.skipped);
                report.entries += applied.entries;
                report.published += usize::from(applied.published);
            }
            Err(error) => {
                report.failures += 1;
                tracing::warn!(%error, dated_trip_id = %trip, "disruption feed entry not applied; retrying");
            }
        }
    }
    for (name, timer) in [
        ("period end", staff::close_ended_periods(db).await),
        ("period start", staff::apply_started_periods(db).await),
    ] {
        if let Err(error) = timer {
            report.failures += 1;
            tracing::warn!(%error, timer = name, "disruption period timer failed; retrying");
        }
    }
    match store::close_expired_holds(db, config).await {
        Ok(closed) => report.holds_closed = closed,
        Err(error) => {
            report.failures += 1;
            tracing::warn!(%error, "disruption hold timer failed; retrying");
        }
    }
    if report.failures == 0 {
        store::mark_pass(db).await?;
    }
    Ok(report)
}

/// Runs passes forever, about every second.
pub async fn run(db: PgPool, config: Config) {
    loop {
        if let Err(error) = pass(&db, &config).await {
            tracing::warn!(%error, "disruption pass failed; retrying");
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}
