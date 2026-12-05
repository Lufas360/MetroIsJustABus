//! Fare-evasion indicator: boardings against validated journeys per dated trip of one service
//! date (OCC-018, research R12; `specs/012-occupancy/contracts/http-api.md`). Computed on read in
//! a read-only snapshot, so reading changes neither counts nor validations. It is an indicator,
//! not proof (ASM-09): validation time is database time, telemetry time is the bus clock.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use axum::{
    Json,
    extract::{Query, State},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, NaiveDate, Utc};
use contracts::api::{OccupancyReport, ReportTrip, UnattributedBus};
use serde::Deserialize;
use sqlx::PgConnection;

use super::{
    handlers::{begin_read, unavailable},
    rules::{ValidationRow, Window, attribute},
};
use crate::{AppState, http::invalid_request};

#[derive(Deserialize)]
pub struct ReportQuery {
    date: Option<String>,
    line: Option<String>,
}

/// `YYYY-MM-DD`, a real date.
fn service_date(text: Option<&str>) -> Option<NaiveDate> {
    let text = text?;
    (text.len() == 10)
        .then(|| NaiveDate::parse_from_str(text, "%Y-%m-%d").ok())
        .flatten()
}

/// `GET /api/v1/admin/occupancy/report?date=YYYY-MM-DD[&line=<line_id>]` (FR-31).
pub async fn report(State(state): State<AppState>, Query(query): Query<ReportQuery>) -> Response {
    let Some(date) = service_date(query.date.as_deref()) else {
        return invalid_request("date must be a real date written as YYYY-MM-DD");
    };
    let line = query.line.filter(|line| !line.is_empty());
    let result = async {
        let mut tx = begin_read(&state.db).await?;
        read(&mut tx, date, line.as_deref()).await
    }
    .await;
    match result {
        Ok(body) => Json(body).into_response(),
        Err(cause) => unavailable(&cause),
    }
}

/// `(dated_trip_id, line_id, bus, first, last)` of each bus on each trip of the date.
type WindowRow = (String, String, String, DateTime<Utc>, DateTime<Utc>);

/// The report for `date`, optionally one line. Windows of every line are used for attribution,
/// so a journey on another line's trip is never reported as unattributed.
pub async fn read(
    conn: &mut PgConnection,
    date: NaiveDate,
    line: Option<&str>,
) -> Result<OccupancyReport, sqlx::Error> {
    // R12: a bus's window on a trip spans its matched stop events and counts there.
    let rows: Vec<WindowRow> = sqlx::query_as(
        "WITH telemetry AS (
             SELECT dated_trip_id, planned_trip_id, vehicle_id, recorded_at FROM stop_events
             WHERE service_date = $1 AND unmatched_reason IS NULL
             UNION ALL
             SELECT dated_trip_id, planned_trip_id, vehicle_id, recorded_at FROM passenger_counts
             WHERE service_date = $1 AND unmatched_reason IS NULL
         )
         SELECT e.dated_trip_id, tt.line_id, e.vehicle_id, min(e.recorded_at), max(e.recorded_at)
         FROM telemetry e
         JOIN planned_trips p ON p.id = e.planned_trip_id
         JOIN timetables tt ON tt.id = p.timetable_id
         GROUP BY e.dated_trip_id, tt.line_id, e.vehicle_id
         ORDER BY e.dated_trip_id, e.vehicle_id",
    )
    .bind(date)
    .fetch_all(&mut *conn)
    .await?;
    let boardings: HashMap<String, i64> = sqlx::query_as(
        "SELECT dated_trip_id, sum(boarded)::bigint FROM passenger_counts
         WHERE service_date = $1 AND unmatched_reason IS NULL
         GROUP BY dated_trip_id",
    )
    .bind(date)
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .collect();

    let in_line = |row_line: &str| line.is_none_or(|line| line == row_line);
    // The buses the report speaks about: those that ran a trip of the line on that date.
    let buses: BTreeSet<&str> = rows
        .iter()
        .filter(|row| in_line(&row.1))
        .map(|row| row.2.as_str())
        .collect();
    let windows: Vec<Window> = rows
        .iter()
        .filter(|row| buses.contains(row.2.as_str()))
        .map(|(trip, _, bus, from, to)| Window {
            dated_trip_id: trip.clone(),
            bus_id: bus.clone(),
            from: *from,
            to: *to,
        })
        .collect();
    let mut last_window: HashMap<&str, DateTime<Utc>> = HashMap::new();
    for window in &windows {
        let last = last_window
            .entry(window.bus_id.as_str())
            .or_insert(window.to);
        *last = (*last).max(window.to);
    }

    // The Lisbon calendar day of the date, extended to each bus's last window for trips that run
    // past midnight.
    let (day_start, day_end): (DateTime<Utc>, DateTime<Utc>) = sqlx::query_as(
        "SELECT ($1::date)::timestamp AT TIME ZONE 'Europe/Lisbon',
                ($1::date + 1)::timestamp AT TIME ZONE 'Europe/Lisbon'",
    )
    .bind(date)
    .fetch_one(&mut *conn)
    .await?;
    let until = last_window.values().copied().fold(day_end, DateTime::max);
    let bus_list: Vec<String> = buses.iter().map(|bus| (*bus).to_owned()).collect();
    let validations: Vec<ValidationRow> =
        sqlx::query_as::<_, (String, DateTime<Utc>, String, String)>(
            "SELECT bus_id, occurred_at, kind, outcome FROM validations
         WHERE bus_id = ANY($1) AND occurred_at >= $2 AND occurred_at <= $3",
        )
        .bind(&bus_list)
        .bind(day_start)
        .bind(until)
        .fetch_all(&mut *conn)
        .await?
        .into_iter()
        .filter(|(bus, occurred_at, ..)| {
            *occurred_at < day_end
                || last_window
                    .get(bus.as_str())
                    .is_some_and(|last| occurred_at <= last)
        })
        .map(|(bus_id, occurred_at, kind, outcome)| ValidationRow {
            bus_id,
            occurred_at,
            kind,
            outcome,
        })
        .collect();
    let attribution = attribute(&windows, &validations);

    let trips: BTreeMap<&str, &str> = rows
        .iter()
        .filter(|row| in_line(&row.1))
        .map(|row| (row.0.as_str(), row.1.as_str()))
        .collect();
    Ok(OccupancyReport {
        service_date: date,
        line_id: line.map(str::to_owned),
        trips: trips
            .into_iter()
            .map(|(trip, trip_line)| {
                let boarded = boardings.get(trip).copied().unwrap_or(0);
                let journeys = attribution.journeys.get(trip).copied().unwrap_or(0);
                ReportTrip {
                    dated_trip_id: trip.to_owned(),
                    line_id: trip_line.to_owned(),
                    boardings: boarded,
                    validated_journeys: journeys,
                    difference: boarded - journeys,
                }
            })
            .collect(),
        unattributed: attribution
            .unattributed
            .into_iter()
            .map(|(bus_id, validations)| UnattributedBus {
                bus_id,
                validations,
            })
            .collect(),
    })
}
