//! HTTP contract of network and schedules (feature 001, FR-01, NET-022), as described in
//! `specs/001-network-and-schedules/contracts/http-api.md`. `LineSummary` stays in
//! [`crate::api`].

use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

/// Version of this contract. Removing or renaming a field is a breaking change.
pub const NETWORK_CONTRACT_VERSION: u16 = 1;

/// Values of `ApiError::error` added by this contract. `not_found` and
/// `database_unavailable` are [`crate::auth::error`] values.
pub mod error {
    pub const INVALID_DATE: &str = "invalid_date";
    pub const INVALID_QUERY: &str = "invalid_query";
    pub const TRIP_OUT_OF_SERVICE: &str = "trip_out_of_service";
    pub const NETWORK_NOT_LOADED: &str = "network_not_loaded";
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Outbound,
    Inbound,
}

/// The category of a date that selects a timetable (NET-010).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DayType {
    WorkingDay,
    Saturday,
    SundayHoliday,
}

/// Whether a date has service, which is distinct from an error (NET-020).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Availability {
    Service,
    NoService,
    NoTimetable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimetableKind {
    Official,
    Derived,
}

/// `GET /api/v1/lines/{id}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LineDetail {
    pub id: String,
    pub code: String,
    pub name: String,
    pub color: String,
    pub variants: Vec<Variant>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Variant {
    pub id: String,
    pub direction: Direction,
    pub origin_stop_id: String,
    pub destination_stop_id: String,
    pub stops: Vec<VariantStop>,
    /// GeoJSON order: `[lon, lat]`.
    pub shape: Vec<[f64; 2]>,
}

/// A stop of a variant, with its real position in that direction (NET-003).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VariantStop {
    pub position: i32,
    pub stop_id: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

/// `GET /api/v1/stops` item and `GET /api/v1/stops/{id}`; the representative coordinate.
/// `lines` is sorted by line id, ascending, without duplicates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StopSummary {
    pub id: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimetableRef {
    pub kind: TimetableKind,
    pub valid_from: NaiveDate,
}

/// `GET /api/v1/trips`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TripsAnswer {
    pub service_date: NaiveDate,
    pub day_type: DayType,
    pub availability: Availability,
    pub timetable: Option<TimetableRef>,
    pub trips: Vec<Trip>,
}

/// `GET /api/v1/trips/{id}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TripAnswer {
    pub service_date: NaiveDate,
    pub day_type: DayType,
    pub availability: Availability,
    pub timetable: Option<TimetableRef>,
    pub trip: Option<Trip>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Trip {
    pub planned_trip_id: String,
    /// `{planned_trip_id}@{service_date}` (NET-021).
    pub dated_trip_id: String,
    pub line_id: String,
    pub variant_id: String,
    pub direction: Direction,
    pub timetable_kind: TimetableKind,
    pub stop_times: Vec<StopTime>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StopTime {
    pub position: i32,
    pub stop_id: String,
    pub name: String,
    /// Departure at this stop: when the trip is due to leave it. Where the source publishes no
    /// departure, it is the arrival (001b NET-030). RFC 3339 with the Europe/Lisbon offset and the
    /// real calendar date (NET-014).
    pub expected_local: DateTime<FixedOffset>,
    /// The same instant as `expected_local`, in UTC.
    pub expected_at: DateTime<Utc>,
    /// Arrival at this stop, or null when no recorded source publishes one; never filled from the
    /// departure (001b NET-029, NET-034). Same format as `expected_local`.
    #[serde(default)]
    pub arrival_local: Option<DateTime<FixedOffset>>,
    /// The same instant as `arrival_local`, in UTC, or null together with it.
    #[serde(default)]
    pub arrival_at: Option<DateTime<Utc>>,
}

/// `GET /api/v1/network/sources`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourcesAnswer {
    pub snapshot_date: NaiveDate,
    pub active_timetable: TimetableKind,
    pub attributions: Vec<String>,
    pub validation: Validation,
    pub sources: Vec<Source>,
    pub gaps: Vec<Gap>,
    /// Added by 005 (NED-010, research R14): staff edits since the network was first loaded, or
    /// null before the first one. Additive under the versioning rule.
    #[serde(default)]
    pub staff_edits: Option<StaffEdits>,
}

/// The note of [`StaffEdits`]: fixed English text (005 R14).
pub const STAFF_EDITS_NOTE: &str = "Staff have edited the network after the snapshot was loaded; the audit log records each change.";

/// That staff edits may have changed the loaded data, and where each change is recorded (NED-010).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaffEdits {
    pub count: i64,
    pub last_edited_at: DateTime<Utc>,
    pub last_edited_local: DateTime<FixedOffset>,
    pub note: String,
}

/// The area and tolerance NET-004 validated the data against.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Validation {
    pub area: Area,
    pub shape_tolerance_m: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Area {
    pub min_lat: f64,
    pub max_lat: f64,
    pub min_lon: f64,
    pub max_lon: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    pub id: String,
    pub title: String,
    pub source: String,
    pub url: Option<String>,
    pub retrieved_on: NaiveDate,
    pub licence: String,
    pub attribution: Option<String>,
    pub prepared_by: String,
    pub method: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gap {
    pub id: String,
    pub subject: String,
    pub description: String,
    pub handling: String,
    pub source_id: String,
}
