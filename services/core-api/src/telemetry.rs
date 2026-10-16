//! Consumes bus positions from JetStream and keeps the latest one per vehicle.
//! Stop events, passenger counts and delay detection (FR-10, FR-11, FR-14) go here too.

use std::{collections::HashMap, sync::Arc, time::Duration};

use async_nats::jetstream::{self, consumer::DeliverPolicy, consumer::pull};
use chrono::Utc;
use contracts::{Envelope, TELEMETRY_STREAM, api::VehicleSnapshot, telemetry::PositionReport};
use tokio::sync::RwLock;

/// A vehicle with no report for longer than this is shown as unknown (FR-13).
const STALE_AFTER: Duration = Duration::from_secs(30);

#[derive(Clone, Default)]
pub struct LiveVehicles(Arc<RwLock<HashMap<String, PositionReport>>>);

impl LiveVehicles {
    /// Keeps a report only if it is newer than the stored one (FR-12: ignore out-of-order).
    pub async fn update(&self, report: PositionReport) -> bool {
        let mut vehicles = self.0.write().await;
        match vehicles.get(&report.vehicle_id) {
            Some(current) if current.sequence >= report.sequence => false,
            _ => {
                vehicles.insert(report.vehicle_id.clone(), report);
                true
            }
        }
    }

    pub async fn snapshot(&self) -> Vec<VehicleSnapshot> {
        let now = Utc::now();
        let mut list: Vec<_> = self
            .0
            .read()
            .await
            .values()
            .map(|report| VehicleSnapshot {
                vehicle_id: report.vehicle_id.clone(),
                trip_id: report.trip_id.clone(),
                lat: report.lat,
                lon: report.lon,
                recorded_at: report.recorded_at,
                stale: (now - report.recorded_at).to_std().unwrap_or_default() > STALE_AFTER,
            })
            .collect();
        list.sort_by(|a, b| a.vehicle_id.cmp(&b.vehicle_id));
        list
    }
}

pub async fn consume_positions(js: jetstream::Context, vehicles: LiveVehicles) {
    let config = pull::Config {
        durable_name: Some("core-api-positions".into()),
        filter_subject: "telemetry.v1.position.>".into(),
        // Live positions only matter from now on; history is not replayed.
        deliver_policy: DeliverPolicy::New,
        ..Default::default()
    };
    platform::messaging::run_consumer(js, TELEMETRY_STREAM, config, |payload| {
        let vehicles = vehicles.clone();
        async move {
            let envelope: Envelope<PositionReport> = serde_json::from_slice(&payload)?;
            vehicles.update(envelope.data).await;
            Ok(())
        }
    })
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(sequence: u64) -> PositionReport {
        PositionReport {
            vehicle_id: "bus-01".into(),
            trip_id: None,
            lat: 40.2,
            lon: -8.4,
            recorded_at: Utc::now(),
            sequence,
        }
    }

    #[tokio::test]
    async fn out_of_order_and_duplicate_reports_are_ignored() {
        let vehicles = LiveVehicles::default();
        assert!(vehicles.update(report(2)).await);
        assert!(!vehicles.update(report(1)).await);
        assert!(!vehicles.update(report(2)).await);
        assert!(vehicles.update(report(3)).await);
        assert_eq!(vehicles.snapshot().await.len(), 1);
    }

    #[tokio::test]
    async fn old_reports_are_stale() {
        let vehicles = LiveVehicles::default();
        let mut old = report(1);
        old.recorded_at = Utc::now() - chrono::Duration::seconds(60);
        vehicles.update(old).await;
        assert!(vehicles.snapshot().await[0].stale);
    }
}
