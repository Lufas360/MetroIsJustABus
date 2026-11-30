//! Reads of the network. Each function runs inside one read transaction (R9).

use chrono::NaiveDate;
use contracts::{
    api::LineSummary,
    network::{
        Availability, Direction, Gap, LineDetail, STAFF_EDITS_NOTE, Source, SourcesAnswer,
        StaffEdits, StopSummary, StopTime, TimetableRef, Trip, TripAnswer, TripsAnswer, Validation,
        Variant, VariantStop,
    },
};
use sqlx::{Postgres, Transaction};

use super::{
    ActiveTimetable,
    answers::{Answer, trip_out_of_service},
    calendar, time,
};
use crate::http;

type Tx = Transaction<'static, Postgres>;

pub fn direction(text: &str) -> Direction {
    match text {
        "inbound" => Direction::Inbound,
        _ => Direction::Outbound,
    }
}

/// The in-service lines (FR-01): the five of the snapshot and any created by staff (005).
pub async fn lines(tx: &mut Tx) -> Answer<Vec<LineSummary>> {
    let rows = sqlx::query_as::<_, (String, String, String, String)>(
        "SELECT id, code, name, color FROM lines WHERE in_service ORDER BY code",
    )
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, code, name, color)| LineSummary {
            id,
            code,
            name,
            color,
        })
        .collect())
}

/// A line with its in-service variants, or `None` if it does not exist or was retired (005).
pub async fn line(tx: &mut Tx, id: &str) -> Answer<Option<LineDetail>> {
    let Some((id, code, name, color)) = sqlx::query_as::<_, (String, String, String, String)>(
        "SELECT id, code, name, color FROM lines WHERE id = $1 AND in_service",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?
    else {
        return Ok(None);
    };
    let rows = sqlx::query_as::<_, (String, String, String, String, serde_json::Value)>(
        "SELECT id, direction, origin_stop_id, destination_stop_id, shape
         FROM route_variants WHERE line_id = $1 AND in_service ORDER BY id",
    )
    .bind(&id)
    .fetch_all(&mut **tx)
    .await?;
    let stops = sqlx::query_as::<_, (String, i32, String, String, f64, f64)>(
        "SELECT vs.variant_id, vs.position, vs.stop_id, s.name, vs.lat, vs.lon
         FROM variant_stops vs
         JOIN stops s ON s.id = vs.stop_id
         JOIN route_variants v ON v.id = vs.variant_id
         WHERE v.line_id = $1 AND v.in_service
         ORDER BY vs.variant_id, vs.position",
    )
    .bind(&id)
    .fetch_all(&mut **tx)
    .await?;
    let variants = rows
        .into_iter()
        .map(|(variant, way, origin, destination, shape)| Variant {
            stops: stops
                .iter()
                .filter(|row| row.0 == variant)
                .map(|row| VariantStop {
                    position: row.1,
                    stop_id: row.2.clone(),
                    name: row.3.clone(),
                    lat: row.4,
                    lon: row.5,
                })
                .collect(),
            id: variant,
            direction: direction(&way),
            origin_stop_id: origin,
            destination_stop_id: destination,
            shape: serde_json::from_value(shape).unwrap_or_default(),
        })
        .collect();
    Ok(Some(LineDetail {
        id,
        code,
        name,
        color,
        variants,
    }))
}

const STOPS: &str = "SELECT s.id, s.name, s.lat, s.lon,
        COALESCE(array_agg(DISTINCT v.line_id ORDER BY v.line_id) FILTER (WHERE v.line_id IS NOT NULL), '{}')
     FROM stops s
     LEFT JOIN variant_stops vs ON vs.stop_id = s.id
     LEFT JOIN route_variants v ON v.id = vs.variant_id AND v.in_service
     WHERE s.in_service";

fn summary((id, name, lat, lon, lines): (String, String, f64, f64, Vec<String>)) -> StopSummary {
    StopSummary {
        id,
        name,
        lat,
        lon,
        lines,
    }
}

/// In-service stops, each once, with the lines serving it.
pub async fn stops(tx: &mut Tx) -> Answer<Vec<StopSummary>> {
    let rows = sqlx::query_as(&format!("{STOPS} GROUP BY s.id ORDER BY s.id"))
        .fetch_all(&mut **tx)
        .await?;
    Ok(rows.into_iter().map(summary).collect())
}

/// One in-service stop, or `None`.
pub async fn stop(tx: &mut Tx, id: &str) -> Answer<Option<StopSummary>> {
    let row = sqlx::query_as(&format!("{STOPS} AND s.id = $1 GROUP BY s.id"))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?;
    Ok(row.map(summary))
}

/// In-service timetables of `lines` for a day type and the active kind. A timetable with no
/// in-service trip also counts as absent (001 data model; 005 NED-002).
async fn timetables(
    tx: &mut Tx,
    lines: &[String],
    day_type: &str,
    active: ActiveTimetable,
) -> Answer<Vec<(String, String, NaiveDate)>> {
    Ok(sqlx::query_as(
        "SELECT t.id, t.line_id, t.valid_from FROM timetables t
         WHERE t.line_id = ANY($1) AND t.day_type = $2 AND t.kind = $3 AND t.in_service
           AND EXISTS (SELECT 1 FROM planned_trips p
                       WHERE p.timetable_id = t.id AND p.in_service)",
    )
    .bind(lines)
    .bind(day_type)
    .bind(active.as_str())
    .fetch_all(&mut **tx)
    .await?)
}

type TripRow = (
    String,
    String,
    String,
    String,
    i32,
    String,
    String,
    i32,
    Option<i32>,
);

const TRIP_ROWS: &str =
    "SELECT p.id, t.line_id, p.variant_id, v.direction, st.position, st.stop_id, s.name,
            st.elapsed_seconds, st.arrival_elapsed_seconds
     FROM planned_trips p
     JOIN timetables t ON t.id = p.timetable_id
     JOIN route_variants v ON v.id = p.variant_id
     JOIN stop_times st ON st.planned_trip_id = p.id
     JOIN stops s ON s.id = st.stop_id";

/// Groups rows ordered by trip and position into trips, each with the elapsed time of its
/// first row, which is what the answers are sorted by.
fn assemble(rows: Vec<TripRow>, date: NaiveDate, active: ActiveTimetable) -> Vec<(i32, Trip)> {
    let mut trips: Vec<(i32, Trip)> = Vec::new();
    for (id, line, variant, way, position, stop_id, name, elapsed, arrival) in rows {
        if trips
            .last()
            .is_none_or(|(_, trip)| trip.planned_trip_id != id)
        {
            trips.push((
                elapsed,
                Trip {
                    dated_trip_id: format!("{id}@{date}"),
                    planned_trip_id: id,
                    line_id: line,
                    variant_id: variant,
                    direction: direction(&way),
                    timetable_kind: active.kind(),
                    stop_times: Vec::new(),
                },
            ));
        }
        let (expected_local, expected_at) = time::expected(date, elapsed);
        // 001b R9: a known arrival follows the same rule as the departure, and an unknown one
        // stays null in both fields.
        let (arrival_local, arrival_at) = match arrival {
            Some(arrival) => {
                let (local, at) = time::expected(date, arrival);
                (Some(local), Some(at))
            }
            None => (None, None),
        };
        if let Some((_, trip)) = trips.last_mut() {
            trip.stop_times.push(StopTime {
                position,
                stop_id,
                name,
                expected_local,
                expected_at,
                arrival_local,
                arrival_at,
            });
        }
    }
    trips
}

fn sorted(mut trips: Vec<(i32, Trip)>) -> Vec<Trip> {
    trips.sort_by(|a, b| (a.0, &a.1.planned_trip_id).cmp(&(b.0, &b.1.planned_trip_id)));
    trips.into_iter().map(|(_, trip)| trip).collect()
}

fn no_trips(
    date: NaiveDate,
    availability: Availability,
    timetable: Option<TimetableRef>,
) -> TripsAnswer {
    TripsAnswer {
        service_date: date,
        day_type: calendar::day_type(date),
        availability,
        timetable,
        trips: Vec::new(),
    }
}

/// The planned trips of a line on a service date (NET-017).
pub async fn trips_of_line(
    tx: &mut Tx,
    line: &str,
    date: NaiveDate,
    active: ActiveTimetable,
) -> Answer<TripsAnswer> {
    let exists: Option<bool> =
        sqlx::query_scalar("SELECT true FROM lines WHERE id = $1 AND in_service")
            .bind(line)
            .fetch_optional(&mut **tx)
            .await?;
    if exists.is_none() {
        return Err(http::not_found("no such line").into());
    }
    let day_type = calendar::day_type(date);
    let tables = timetables(tx, &[line.to_owned()], calendar::as_str(day_type), active).await?;
    let Some((table, _, valid_from)) = tables.into_iter().next() else {
        return Ok(no_trips(date, Availability::NoTimetable, None));
    };
    if date < valid_from {
        return Ok(no_trips(date, Availability::NoTimetable, None));
    }
    let rows: Vec<TripRow> = sqlx::query_as(&format!(
        "{TRIP_ROWS} WHERE p.timetable_id = $1 AND p.in_service ORDER BY p.id, st.position"
    ))
    .bind(&table)
    .fetch_all(&mut **tx)
    .await?;
    let trips = sorted(assemble(rows, date, active));
    let reference = TimetableRef {
        kind: active.kind(),
        valid_from,
    };
    if trips.is_empty() {
        return Ok(no_trips(date, Availability::NoService, Some(reference)));
    }
    Ok(TripsAnswer {
        availability: Availability::Service,
        timetable: Some(reference),
        trips,
        ..no_trips(date, Availability::Service, None)
    })
}

/// The planned trips serving a stop on a service date, ordered by elapsed time (NET-018).
pub async fn trips_at_stop(
    tx: &mut Tx,
    stop: &str,
    date: NaiveDate,
    active: ActiveTimetable,
) -> Answer<TripsAnswer> {
    let exists: Option<bool> =
        sqlx::query_scalar("SELECT true FROM stops WHERE id = $1 AND in_service")
            .bind(stop)
            .fetch_optional(&mut **tx)
            .await?;
    if exists.is_none() {
        return Err(http::not_found("no such stop").into());
    }
    let lines: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT v.line_id FROM variant_stops vs
         JOIN route_variants v ON v.id = vs.variant_id
         WHERE vs.stop_id = $1 AND v.in_service",
    )
    .bind(stop)
    .fetch_all(&mut **tx)
    .await?;
    let day_type = calendar::day_type(date);
    let tables = timetables(tx, &lines, calendar::as_str(day_type), active).await?;
    let Some(earliest) = tables.iter().map(|(_, _, from)| *from).min() else {
        return Ok(no_trips(date, Availability::NoTimetable, None));
    };
    let applicable: Vec<String> = tables
        .into_iter()
        .filter(|(_, _, from)| *from <= date)
        .map(|(id, _, _)| id)
        .collect();
    if applicable.is_empty() {
        return Ok(no_trips(date, Availability::NoTimetable, None));
    }
    let rows: Vec<TripRow> = sqlx::query_as(&format!(
        "{TRIP_ROWS} WHERE p.timetable_id = ANY($1) AND p.in_service AND st.stop_id = $2
         ORDER BY p.id, st.position"
    ))
    .bind(&applicable)
    .bind(stop)
    .fetch_all(&mut **tx)
    .await?;
    let trips = sorted(assemble(rows, date, active));
    let reference = TimetableRef {
        kind: active.kind(),
        valid_from: earliest,
    };
    Ok(TripsAnswer {
        availability: if trips.is_empty() {
            Availability::NoService
        } else {
            Availability::Service
        },
        timetable: Some(reference),
        trips,
        ..no_trips(date, Availability::NoService, None)
    })
}

/// One planned trip on a service date. A trip of the timetable that is not active does not
/// exist in this environment (NET-013), even if it was retired.
pub async fn trip(
    tx: &mut Tx,
    id: &str,
    date: NaiveDate,
    active: ActiveTimetable,
) -> Answer<TripAnswer> {
    let found: Option<(bool, String, String, NaiveDate)> = sqlx::query_as(
        "SELECT p.in_service, t.kind, t.day_type, t.valid_from
         FROM planned_trips p JOIN timetables t ON t.id = p.timetable_id
         WHERE p.id = $1",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((in_service, kind, trip_day_type, valid_from)) = found else {
        return Err(http::not_found("no such trip").into());
    };
    if kind != active.as_str() {
        return Err(http::not_found("no such trip").into());
    }
    if !in_service {
        return Err(trip_out_of_service().into());
    }
    let day_type = calendar::day_type(date);
    let reference = TimetableRef {
        kind: active.kind(),
        valid_from,
    };
    let answer = |availability, timetable, trip| TripAnswer {
        service_date: date,
        day_type,
        availability,
        timetable,
        trip,
    };
    if date < valid_from {
        return Ok(answer(Availability::NoTimetable, None, None));
    }
    if calendar::as_str(day_type) != trip_day_type {
        return Ok(answer(Availability::NoService, Some(reference), None));
    }
    let rows: Vec<TripRow> =
        sqlx::query_as(&format!("{TRIP_ROWS} WHERE p.id = $1 ORDER BY st.position"))
            .bind(id)
            .fetch_all(&mut **tx)
            .await?;
    let trip = assemble(rows, date, active).pop().map(|(_, trip)| trip);
    Ok(answer(Availability::Service, Some(reference), trip))
}

type SourceRow = (
    String,
    String,
    String,
    Option<String>,
    NaiveDate,
    String,
    Option<String>,
    String,
    Option<String>,
);

/// The source record of the loaded snapshot (NET-007), with the staff edits made since (005
/// NED-010).
pub async fn sources(tx: &mut Tx, active: ActiveTimetable) -> Answer<SourcesAnswer> {
    let (snapshot_date, area, shape_tolerance_m): (NaiveDate, serde_json::Value, i32) =
        sqlx::query_as("SELECT snapshot_date, area, shape_tolerance_m FROM network_snapshot")
            .fetch_one(&mut **tx)
            .await?;
    let rows: Vec<SourceRow> = sqlx::query_as(
        "SELECT id, title, source, url, retrieved_on, licence, attribution, prepared_by, method
         FROM source_records ORDER BY id",
    )
    .fetch_all(&mut **tx)
    .await?;
    let gaps: Vec<(String, String, String, String, String)> = sqlx::query_as(
        "SELECT id, subject, description, handling, source_record_id
         FROM data_gaps ORDER BY id",
    )
    .fetch_all(&mut **tx)
    .await?;
    let sources: Vec<Source> = rows
        .into_iter()
        .map(
            |(id, title, source, url, retrieved_on, licence, attribution, prepared_by, method)| {
                Source {
                    id,
                    title,
                    source,
                    url,
                    retrieved_on,
                    licence,
                    attribution,
                    prepared_by,
                    method,
                }
            },
        )
        .collect();
    let staff_edits = sqlx::query_as::<_, (i64, Option<chrono::DateTime<chrono::Utc>>)>(
        "SELECT count(*), max(occurred_at) FROM network_edits",
    )
    .fetch_one(&mut **tx)
    .await?;
    let staff_edits = match staff_edits {
        (count, Some(at)) if count > 0 => Some(StaffEdits {
            count,
            last_edited_at: at,
            last_edited_local: at.with_timezone(&chrono_tz::Europe::Lisbon).fixed_offset(),
            note: STAFF_EDITS_NOTE.to_owned(),
        }),
        _ => None,
    };
    let mut attributions: Vec<String> = sources
        .iter()
        .filter_map(|source| source.attribution.clone())
        .collect();
    attributions.sort();
    attributions.dedup();
    Ok(SourcesAnswer {
        snapshot_date,
        active_timetable: active.kind(),
        attributions,
        validation: Validation {
            area: serde_json::from_value(area).expect("the load stores a valid area"),
            shape_tolerance_m: shape_tolerance_m as u32,
        },
        sources,
        gaps: gaps
            .into_iter()
            .map(|(id, subject, description, handling, source_id)| Gap {
                id,
                subject,
                description,
                handling,
                source_id,
            })
            .collect(),
        staff_edits,
    })
}
