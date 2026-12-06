//! Occupancy (feature 012): door counts become per-trip, per-bus occupancy, a coarse passenger
//! level, a staff view and a per-bus capacity. See `specs/012-occupancy/`.

pub mod capacity;
pub mod consumer;
pub mod handlers;
pub mod report;
pub mod rules;
pub mod store;

use async_nats::jetstream::{self, consumer::DeliverPolicy, consumer::pull};
use contracts::TELEMETRY_STREAM;
use sqlx::PgPool;

use crate::network::ActiveTimetable;

/// A durable of its own, so a failing count is redelivered without holding back positions, stop
/// events or status (OCC-017, research R2). Its filter and policy are fixed when it is first
/// created (`get_or_create_consumer` keeps an existing durable's configuration).
pub const OCCUPANCY_DURABLE: &str = "core-api-occupancy";

pub fn occupancy_config() -> pull::Config {
    pull::Config {
        durable_name: Some(OCCUPANCY_DURABLE.into()),
        filter_subject: "telemetry.v1.passenger_count.>".into(),
        // Counts retained in the stream are history (FR-45, ASM-05): process each once, including
        // those produced before 012 was deployed.
        deliver_policy: DeliverPolicy::All,
        ..Default::default()
    }
}

/// Consumes door counts forever (OCC-005).
pub async fn consume_counts(js: jetstream::Context, db: PgPool, active: ActiveTimetable) {
    platform::messaging::run_consumer(js, TELEMETRY_STREAM, occupancy_config(), |payload| {
        let db = db.clone();
        async move {
            consumer::handle_count(&db, active, &payload).await?;
            Ok(())
        }
    })
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_occupancy_consumer_takes_every_retained_count_on_its_own_durable() {
        let config = occupancy_config();
        assert_eq!(config.durable_name.as_deref(), Some("core-api-occupancy"));
        assert_eq!(config.filter_subject, "telemetry.v1.passenger_count.>");
        assert!(config.filter_subjects.is_empty());
        assert_eq!(config.deliver_policy, DeliverPolicy::All);
    }

    #[test]
    fn it_is_not_one_of_004s_durables() {
        assert_ne!(OCCUPANCY_DURABLE, crate::live::POSITIONS_DURABLE);
        assert_ne!(OCCUPANCY_DURABLE, crate::live::OPERATIONAL_DURABLE);
    }
}
