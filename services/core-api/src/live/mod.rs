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

/// Stop and status events (research R2). Created only now that stop handling and the delay log
/// exist; its filters and policy are fixed when the durable is first created.
pub const OPERATIONAL_DURABLE: &str = "core-api-operational";

pub fn operational_config() -> pull::Config {
    pull::Config {
        durable_name: Some(OPERATIONAL_DURABLE.into()),
        filter_subjects: vec!["telemetry.v1.stop.>".into(), "telemetry.v1.status.>".into()],
        // Operational events retained in the stream are history (FR-45): process them once.
        deliver_policy: DeliverPolicy::All,
        ..Default::default()
    }
}

/// Consumes stop and status events forever (LIV-006).
pub async fn consume_operational(js: jetstream::Context, db: PgPool, active: ActiveTimetable) {
    platform::messaging::run_consumer(js, TELEMETRY_STREAM, operational_config(), |payload| {
        let db = db.clone();
        async move {
            consumer::handle_operational(&db, active, &payload).await?;
            Ok(())
        }
    })
    .await;
}

/// Consumes positions forever.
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

    #[test]
    fn the_operational_consumer_takes_stop_and_status_from_the_start() {
        let config = operational_config();
        assert_eq!(config.durable_name.as_deref(), Some("core-api-operational"));
        assert_eq!(config.filter_subject, "");
        assert_eq!(
            config.filter_subjects,
            ["telemetry.v1.stop.>", "telemetry.v1.status.>"]
        );
        assert_eq!(config.deliver_policy, DeliverPolicy::All);
    }
}
