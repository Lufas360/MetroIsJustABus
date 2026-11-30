//! Matching telemetry to feature 001's schedule (research R4). Reads 001's tables in the
//! caller's transaction, so a snapshot reload is seen entirely or not at all.

use chrono::NaiveDate;
use sqlx::PgConnection;

use super::rules::split_dated_trip_id;
use crate::network::{ActiveTimetable, calendar};

/// A dated trip of the active timetable that runs on its service date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TripRef {
    pub dated_trip_id: String,
    pub planned_trip_id: String,
    pub service_date: NaiveDate,
    pub line_id: String,
}

/// Why telemetry could not be matched (LIV-008); stored in `stop_events.unmatched_reason`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unmatched {
    UnknownTrip,
    InactiveTimetable,
    RetiredTrip,
    NoService,
    UnknownStop,
    StopAlreadyRecorded,
}

impl Unmatched {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UnknownTrip => "unknown_trip",
            Self::InactiveTimetable => "inactive_timetable",
            Self::RetiredTrip => "retired_trip",
            Self::NoService => "no_service",
            Self::UnknownStop => "unknown_stop",
            Self::StopAlreadyRecorded => "stop_already_recorded",
        }
    }
}

/// Research R4 steps 1 and 2, in the same order as 001's `GET /trips/{id}`: malformed or
/// missing, other timetable, retired, then service date before `valid_from` or of another day
/// type.
pub async fn lookup_trip(
    conn: &mut PgConnection,
    dated_trip_id: &str,
    active: ActiveTimetable,
) -> Result<Result<TripRef, Unmatched>, sqlx::Error> {
    let Some((planned, service_date)) = split_dated_trip_id(dated_trip_id) else {
        return Ok(Err(Unmatched::UnknownTrip));
    };
    let found: Option<(bool, String, String, NaiveDate, String)> = sqlx::query_as(
        "SELECT p.in_service, t.kind, t.day_type, t.valid_from, t.line_id
         FROM planned_trips p JOIN timetables t ON t.id = p.timetable_id
         WHERE p.id = $1",
    )
    .bind(planned)
    .fetch_optional(&mut *conn)
    .await?;
    let Some((in_service, kind, day_type, valid_from, line_id)) = found else {
        return Ok(Err(Unmatched::UnknownTrip));
    };
    if kind != active.as_str() {
        return Ok(Err(Unmatched::InactiveTimetable));
    }
    if !in_service {
        return Ok(Err(Unmatched::RetiredTrip));
    }
    if service_date < valid_from || calendar::as_str(calendar::day_type(service_date)) != day_type {
        return Ok(Err(Unmatched::NoService));
    }
    Ok(Ok(TripRef {
        dated_trip_id: dated_trip_id.to_owned(),
        planned_trip_id: planned.to_owned(),
        service_date,
        line_id,
    }))
}
