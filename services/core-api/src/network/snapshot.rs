//! The snapshot file: `specs/001-network-and-schedules/contracts/snapshot-format.md`.
//! Fields the validator must be able to report on are optional or plain text here, so that a
//! bad value becomes a clear problem instead of a parse error.

use chrono::NaiveDate;
use contracts::network::Area;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The only snapshot format this version reads: version 2 adds `arrivals` (001b R3).
pub const SCHEMA_VERSION: u32 = 2;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub schema_version: u32,
    pub snapshot_date: NaiveDate,
    pub area: Area,
    pub shape_tolerance_m: u32,
    pub sources: Vec<SourceRecord>,
    pub gaps: Vec<GapRecord>,
    pub lines: Vec<Line>,
    pub stops: Vec<Stop>,
    pub variants: Vec<RouteVariant>,
    pub timetables: Vec<Timetable>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceRecord {
    pub id: String,
    pub title: String,
    pub source: String,
    pub url: Option<String>,
    pub checksum: Option<String>,
    pub retrieved_on: Option<NaiveDate>,
    pub licence: String,
    pub attribution: Option<String>,
    pub prepared_by: String,
    pub method: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GapRecord {
    pub id: String,
    pub subject: String,
    pub description: String,
    pub handling: String,
    pub source_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Line {
    pub id: String,
    pub code: String,
    pub name: String,
    pub color: String,
}

/// `lat` and `lon` are null when the sources give no position (NET-003).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stop {
    pub id: String,
    pub name: String,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RouteVariant {
    pub id: String,
    pub line_id: String,
    pub direction: String,
    /// GeoJSON order: `[lon, lat]`. Empty when no shape could be built.
    pub shape: Vec<[f64; 2]>,
    pub stops: Vec<VariantStop>,
}

/// The position in the list is the stop's position in the variant, so positions have no gaps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VariantStop {
    pub stop_id: String,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub relation: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Timetable {
    pub id: String,
    pub line_id: String,
    pub day_type: String,
    pub kind: String,
    pub valid_from: Option<NaiveDate>,
    pub source_id: String,
    pub trips: Vec<PlannedTrip>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlannedTrip {
    pub id: String,
    pub variant_id: String,
    pub source_ref: Option<String>,
    /// Departures: elapsed seconds since local midnight of the service date, one per variant stop.
    pub times: Vec<i32>,
    /// Arrivals, parallel to `times`; null when unknown (001b NET-029).
    pub arrivals: Vec<Option<i32>>,
}

pub fn parse(bytes: &[u8]) -> Result<Snapshot, serde_json::Error> {
    serde_json::from_slice(bytes)
}

/// Lowercase hexadecimal SHA-256 of the file.
pub fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
