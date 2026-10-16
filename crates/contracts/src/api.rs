//! HTTP DTOs shared between services and mirrored in `web/src/api/types.ts`.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Error body returned by every service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiError {
    pub error: String,
    pub message: String,
    /// Requirement the endpoint belongs to, for scaffolded `501` routes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requirement: Option<String>,
}

/// `GET /api/v1/lines` item (FR-01).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineSummary {
    pub id: String,
    pub code: String,
    pub name: String,
    pub color: String,
}

/// `GET /api/v1/vehicles` item: latest known position (FR-13, FR-15).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VehicleSnapshot {
    pub vehicle_id: String,
    pub trip_id: Option<String>,
    pub lat: f64,
    pub lon: f64,
    pub recorded_at: DateTime<Utc>,
    /// No report for more than 30 s: show "position unknown" (FR-13).
    pub stale: bool,
}
