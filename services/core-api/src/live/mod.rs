//! Live tracking and delays (feature 004): consumes telemetry, keeps per-vehicle state and
//! serves it. See `specs/004-live-tracking-delays/`.

pub mod consumer;
pub mod handlers;
pub mod hub;
pub mod lifecycle;
pub mod matching;
pub mod rules;
pub mod store;

use async_nats::jetstream::{self, consumer::DeliverPolicy, consumer::pull};
use contracts::TELEMETRY_STREAM;
use sqlx::PgPool;

use crate::network::ActiveTimetable;

/// Durable name kept from the scaffold, so a deployment that already has it keeps working.
/// `get_or_create_consumer` keeps an existing durable's configuration (research R2).
pub const POSITIONS_DURABLE: &str = "core-api-positions";

pub fn positions_config() -> pull::Config {
    pull::Config {
        durable_name: Some(POSITIONS_DURABLE.into()),
        filter_subject: "telemetry.v1.position.>".into(),
        // Positions only matter from now on; the watermark protects against older ones.
        deliver_policy: DeliverPolicy::New,
        ..Default::default()
    }
}

/// Consumes positions forever. The operational consumer (stop and status) is wired only once
/// stop handling and the delay log exist (tasks T029), so no stop event is acknowledged without
/// its effect.
pub async fn consume_positions(js: jetstream::Context, db: PgPool, active: ActiveTimetable) {
    platform::messaging::run_consumer(js, TELEMETRY_STREAM, positions_config(), |payload| {
        let db = db.clone();
        async move {
            consumer::handle_position(&db, active, &payload).await?;
            Ok(())
        }
    })
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_position_consumer_keeps_its_name_filter_and_policy() {
        let config = positions_config();
        assert_eq!(config.durable_name.as_deref(), Some("core-api-positions"));
        assert_eq!(config.filter_subject, "telemetry.v1.position.>");
        assert!(config.filter_subjects.is_empty());
        assert_eq!(config.deliver_policy, DeliverPolicy::New);
    }
}
