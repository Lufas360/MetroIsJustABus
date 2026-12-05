//! Staff network editing (feature 005; FR-36, FR-41, FR-44; NED-001 to NED-010; research R11 to
//! R13). Specified in `specs/005-disruptions/contracts/network-editing.md`.
//!
//! Each request runs in one transaction holding the snapshot load's lock, so edits are
//! serialised with each other and with loads, and readers (`REPEATABLE READ`) see the whole edit
//! or none of it (NED-008). The stored in-service network is read into a [`Snapshot`], the change
//! is applied to it, and the same validator that guards snapshot loads checks it with the
//! staff-edit rules (R11). Only then are the touched rows written, with one `network_edits` row
//! and one audit entry (NED-006).

use std::collections::HashMap;

use chrono::Utc;
use chrono_tz::Europe::Lisbon;
use contracts::{
    auth::{NetworkEditSummary, Role, SecurityEvent},
    network::{DayType, Direction, TimetableKind},
    network_edit::{
        Item, ItemKind, ItemRef, LineValues, Origin, Problem, StopTimeInput, StopValues,
        TimetableValues, TripValues, VariantStopInput, VariantValues, format_local_time,
        parse_local_time, valid_id,
    },
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::{
    calendar,
    load::LOCK_KEY,
    query,
    snapshot::{
        GapRecord, Line, PlannedTrip, RouteVariant, SCHEMA_VERSION, Snapshot, SourceRecord, Stop,
        Timetable, VariantStop,
    },
    validate::{self, Rules},
};
use crate::security_events::{SecurityEventSink, emit_event};

/// The source record that timetables created by staff name (data model "Staff source record").
/// Created by the first such timetable, so the source list changes only once one exists.
pub const STAFF_SOURCE_ID: &str = "staff-edits";
/// Longest name, code or colour accepted.
const MAX_TEXT_CHARS: usize = 200;

/// Who is acting: the operator or admin account, its role and its network address.
pub struct Actor<'a> {
    pub account: Uuid,
    pub role: Role,
    pub address: &'a str,
    pub sink: &'a dyn SecurityEventSink,
}

/// The editable values of one item.
#[derive(Debug, Clone, PartialEq)]
pub enum Values {
    Line(LineValues),
    Stop(StopValues),
    Variant(VariantValues),
    Timetable(TimetableValues),
    Trip(TripValues),
}

impl Values {
    pub fn kind(&self) -> ItemKind {
        match self {
            Self::Line(_) => ItemKind::Line,
            Self::Stop(_) => ItemKind::Stop,
            Self::Variant(_) => ItemKind::Variant,
            Self::Timetable(_) => ItemKind::Timetable,
            Self::Trip(_) => ItemKind::Trip,
        }
    }

    fn to_json(&self) -> Value {
        match self {
            Self::Line(v) => serde_json::to_value(v),
            Self::Stop(v) => serde_json::to_value(v),
            Self::Variant(v) => serde_json::to_value(v),
            Self::Timetable(v) => serde_json::to_value(v),
            Self::Trip(v) => serde_json::to_value(v),
        }
        .expect("values serialise")
    }
}

/// An item as stored, in service or retired.
#[derive(Debug, Clone, PartialEq)]
pub struct Stored {
    pub id: String,
    pub values: Values,
    pub origin: Origin,
    pub in_service: bool,
    pub version: i32,
}

impl Stored {
    /// The `Item` body of the contract; also the full record kept in `network_edits` (FR-41).
    pub fn to_json(&self) -> Value {
        let item = Item {
            id: self.id.clone(),
            values: self.values.to_json(),
            origin: self.origin,
            in_service: self.in_service,
            version: self.version,
        };
        serde_json::to_value(item).expect("an item serialises")
    }
}

#[derive(Debug)]
pub enum EditError {
    NotFound,
    /// `422 invalid_request`: malformed values or a change the identifier rules forbid.
    Invalid(String),
    /// `422 validation_failed`: the network after the change fails a 001 or 001b check.
    Validation(Vec<Problem>),
    AlreadyExists(Box<Stored>),
    VersionConflict(Box<Stored>),
    InUse(Vec<ItemRef>),
    /// No snapshot has been loaded yet.
    NotLoaded,
    Database(sqlx::Error),
}

impl From<sqlx::Error> for EditError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

#[derive(Debug)]
pub enum Outcome {
    Created(Stored),
    Applied(Stored),
    /// Already as asked: nothing was written.
    Unchanged(Stored),
}

// ---------------------------------------------------------------------------------------------
// Text forms of the enums as stored by 001.

fn direction_str(direction: Direction) -> &'static str {
    match direction {
        Direction::Outbound => "outbound",
        Direction::Inbound => "inbound",
    }
}

fn day_type_of(text: &str) -> DayType {
    match text {
        "saturday" => DayType::Saturday,
        "sunday_holiday" => DayType::SundayHoliday,
        _ => DayType::WorkingDay,
    }
}

fn kind_str(kind: TimetableKind) -> &'static str {
    match kind {
        TimetableKind::Official => "official",
        TimetableKind::Derived => "derived",
    }
}

fn kind_of(text: &str) -> TimetableKind {
    match text {
        "derived" => TimetableKind::Derived,
        _ => TimetableKind::Official,
    }
}

fn origin_of(text: &str) -> Origin {
    match text {
        "staff" => Origin::Staff,
        _ => Origin::Snapshot,
    }
}

fn table_of(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Line => "lines",
        ItemKind::Stop => "stops",
        ItemKind::Variant => "route_variants",
        ItemKind::Timetable => "timetables",
        ItemKind::Trip => "planned_trips",
    }
}

// ---------------------------------------------------------------------------------------------
// Input checks (`invalid_request`).

fn check_text(field: &str, text: &str) -> Result<(), EditError> {
    if text.trim().is_empty() || text.chars().count() > MAX_TEXT_CHARS {
        return Err(EditError::Invalid(format!(
            "{field} must be 1 to {MAX_TEXT_CHARS} characters"
        )));
    }
    Ok(())
}

/// Parsed stop times: departures and arrivals in position order.
fn parse_stop_times(
    stop_times: &[StopTimeInput],
) -> Result<(Vec<i32>, Vec<Option<i32>>), EditError> {
    let mut departures = Vec::with_capacity(stop_times.len());
    let mut arrivals = Vec::with_capacity(stop_times.len());
    for (index, time) in stop_times.iter().enumerate() {
        if time.position != index as i32 + 1 {
            return Err(EditError::Invalid(
                "stop_times must list positions 1, 2, 3, ... in order".to_owned(),
            ));
        }
        let parse = |text: &str| {
            parse_local_time(text).ok_or_else(|| {
                EditError::Invalid(format!(
                    "stop time {text:?} at position {} is not HH:MM:SS",
                    time.position
                ))
            })
        };
        departures.push(parse(&time.departure_local_time)?);
        arrivals.push(time.arrival_local_time.as_deref().map(parse).transpose()?);
    }
    Ok((departures, arrivals))
}

/// Checks the shape of the values (not the network rules) and puts them in canonical form, so
/// a repeat compares equal to what was stored.
fn checked(values: Values) -> Result<Values, EditError> {
    match values {
        Values::Line(line) => {
            check_text("code", &line.code)?;
            check_text("name", &line.name)?;
            check_text("color", &line.color)?;
            Ok(Values::Line(line))
        }
        Values::Stop(stop) => {
            check_text("name", &stop.name)?;
            Ok(Values::Stop(stop))
        }
        Values::Variant(variant) => Ok(Values::Variant(variant)),
        Values::Timetable(table) => Ok(Values::Timetable(table)),
        Values::Trip(mut trip) => {
            let (departures, arrivals) = parse_stop_times(&trip.stop_times)?;
            trip.stop_times = stop_times_of(&departures, &arrivals);
            Ok(Values::Trip(trip))
        }
    }
}

fn stop_times_of(departures: &[i32], arrivals: &[Option<i32>]) -> Vec<StopTimeInput> {
    departures
        .iter()
        .zip(arrivals)
        .enumerate()
        .map(|(index, (departure, arrival))| StopTimeInput {
            position: index as i32 + 1,
            departure_local_time: format_local_time(*departure),
            arrival_local_time: arrival.map(format_local_time),
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Reading items.

type Tx = Transaction<'static, Postgres>;

/// The stored item, in service or retired, or `None`.
pub async fn read(
    conn: &mut PgConnection,
    kind: ItemKind,
    id: &str,
) -> Result<Option<Stored>, sqlx::Error> {
    let stored = |values, origin: String, in_service, version| Stored {
        id: id.to_owned(),
        values,
        origin: origin_of(&origin),
        in_service,
        version,
    };
    Ok(match kind {
        ItemKind::Line => sqlx::query_as::<_, (String, String, String, String, bool, i32)>(
            "SELECT code, name, color, origin, in_service, version FROM lines WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .map(|(code, name, color, origin, in_service, version)| {
            stored(
                Values::Line(LineValues { code, name, color }),
                origin,
                in_service,
                version,
            )
        }),
        ItemKind::Stop => sqlx::query_as::<_, (String, f64, f64, String, bool, i32)>(
            "SELECT name, lat, lon, origin, in_service, version FROM stops WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .map(|(name, lat, lon, origin, in_service, version)| {
            stored(
                Values::Stop(StopValues { name, lat, lon }),
                origin,
                in_service,
                version,
            )
        }),
        ItemKind::Variant => {
            let Some((line_id, direction, shape, origin, in_service, version)) =
                sqlx::query_as::<_, (String, String, Value, String, bool, i32)>(
                    "SELECT line_id, direction, shape, origin, in_service, version
                     FROM route_variants WHERE id = $1",
                )
                .bind(id)
                .fetch_optional(&mut *conn)
                .await?
            else {
                return Ok(None);
            };
            let stops = variant_stops(conn, id)
                .await?
                .into_iter()
                .map(|stop| VariantStopInput {
                    stop_id: stop.stop_id,
                    lat: stop.lat.unwrap_or_default(),
                    lon: stop.lon.unwrap_or_default(),
                })
                .collect();
            Some(stored(
                Values::Variant(VariantValues {
                    line_id,
                    direction: query::direction(&direction),
                    stops,
                    shape: serde_json::from_value(shape).unwrap_or_default(),
                }),
                origin,
                in_service,
                version,
            ))
        }
        ItemKind::Timetable => {
            sqlx::query_as::<_, (String, String, String, chrono::NaiveDate, String, bool, i32)>(
                "SELECT line_id, day_type, kind, valid_from, origin, in_service, version
             FROM timetables WHERE id = $1",
            )
            .bind(id)
            .fetch_optional(&mut *conn)
            .await?
            .map(
                |(line_id, day_type, kind, valid_from, origin, in_service, version)| {
                    stored(
                        Values::Timetable(TimetableValues {
                            line_id,
                            day_type: day_type_of(&day_type),
                            kind: kind_of(&kind),
                            valid_from,
                        }),
                        origin,
                        in_service,
                        version,
                    )
                },
            )
        }
        ItemKind::Trip => {
            let Some((timetable_id, variant_id, origin, in_service, version)) =
                sqlx::query_as::<_, (String, String, String, bool, i32)>(
                    "SELECT timetable_id, variant_id, origin, in_service, version
                     FROM planned_trips WHERE id = $1",
                )
                .bind(id)
                .fetch_optional(&mut *conn)
                .await?
            else {
                return Ok(None);
            };
            let times: Vec<(i32, Option<i32>)> = sqlx::query_as(
                "SELECT elapsed_seconds, arrival_elapsed_seconds FROM stop_times
                 WHERE planned_trip_id = $1 ORDER BY position",
            )
            .bind(id)
            .fetch_all(&mut *conn)
            .await?;
            let (departures, arrivals): (Vec<i32>, Vec<Option<i32>>) = times.into_iter().unzip();
            Some(stored(
                Values::Trip(TripValues {
                    timetable_id,
                    variant_id,
                    stop_times: stop_times_of(&departures, &arrivals),
                }),
                origin,
                in_service,
                version,
            ))
        }
    })
}

async fn variant_stops(conn: &mut PgConnection, id: &str) -> Result<Vec<VariantStop>, sqlx::Error> {
    let rows: Vec<(String, f64, f64, Option<i64>)> = sqlx::query_as(
        "SELECT stop_id, lat, lon, position_relation FROM variant_stops
         WHERE variant_id = $1 ORDER BY position",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(stop_id, lat, lon, relation)| VariantStop {
            stop_id,
            lat: Some(lat),
            lon: Some(lon),
            relation,
        })
        .collect())
}

/// Reads a whole item by kind and id within a request. Wraps [`read`] for the GET route.
pub async fn get(pool: &PgPool, kind: ItemKind, id: &str) -> Result<Option<Stored>, sqlx::Error> {
    if !valid_id(id) {
        return Ok(None);
    }
    let mut conn = pool.acquire().await?;
    read(&mut conn, kind, id).await
}

// ---------------------------------------------------------------------------------------------
// The stored in-service network as a snapshot value (research R11).

fn staff_source(retrieved_on: chrono::NaiveDate) -> SourceRecord {
    SourceRecord {
        id: STAFF_SOURCE_ID.to_owned(),
        title: "Staff network edits".to_owned(),
        source: "Changes made by operator and admin accounts through the network editing routes"
            .to_owned(),
        url: None,
        checksum: None,
        retrieved_on: Some(retrieved_on),
        licence: "not applicable".to_owned(),
        attribution: None,
        prepared_by: "Operator staff".to_owned(),
        method: Some(
            "Entered by staff after the snapshot was loaded; the audit log records each change."
                .to_owned(),
        ),
    }
}

type SourceRow = (
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    chrono::NaiveDate,
    String,
    Option<String>,
    String,
    Option<String>,
);

/// What is in service, as a snapshot the validator can check; `None` before the first load.
/// Retired items are left out, so an in-service item that uses one reads as using an unknown
/// item (NED-004).
pub async fn stored_network(conn: &mut PgConnection) -> Result<Option<Snapshot>, sqlx::Error> {
    let Some((snapshot_date, area, shape_tolerance_m)) =
        sqlx::query_as::<_, (chrono::NaiveDate, Value, i32)>(
            "SELECT snapshot_date, area, shape_tolerance_m FROM network_snapshot",
        )
        .fetch_optional(&mut *conn)
        .await?
    else {
        return Ok(None);
    };
    let sources = sqlx::query_as::<_, SourceRow>(
        "SELECT id, title, source, url, checksum, retrieved_on, licence, attribution,
                prepared_by, method
         FROM source_records ORDER BY id",
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(
        |(
            id,
            title,
            source,
            url,
            checksum,
            retrieved_on,
            licence,
            attribution,
            prepared_by,
            method,
        )| {
            SourceRecord {
                id,
                title,
                source,
                url,
                checksum,
                retrieved_on: Some(retrieved_on),
                licence,
                attribution,
                prepared_by,
                method,
            }
        },
    )
    .collect();
    let gaps = sqlx::query_as::<_, (String, String, String, String, String)>(
        "SELECT id, subject, description, handling, source_record_id FROM data_gaps ORDER BY id",
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(
        |(id, subject, description, handling, source_id)| GapRecord {
            id,
            subject,
            description,
            handling,
            source_id,
        },
    )
    .collect();
    let lines = sqlx::query_as::<_, (String, String, String, String)>(
        "SELECT id, code, name, color FROM lines WHERE in_service ORDER BY id",
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|(id, code, name, color)| Line {
        id,
        code,
        name,
        color,
    })
    .collect();
    let stops = sqlx::query_as::<_, (String, String, f64, f64)>(
        "SELECT id, name, lat, lon FROM stops WHERE in_service ORDER BY id",
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|(id, name, lat, lon)| Stop {
        id,
        name,
        lat: Some(lat),
        lon: Some(lon),
    })
    .collect();

    let mut variant_stops: HashMap<String, Vec<VariantStop>> = HashMap::new();
    for (variant, stop_id, lat, lon, relation) in
        sqlx::query_as::<_, (String, String, f64, f64, Option<i64>)>(
            "SELECT vs.variant_id, vs.stop_id, vs.lat, vs.lon, vs.position_relation
             FROM variant_stops vs JOIN route_variants v ON v.id = vs.variant_id
             WHERE v.in_service ORDER BY vs.variant_id, vs.position",
        )
        .fetch_all(&mut *conn)
        .await?
    {
        variant_stops.entry(variant).or_default().push(VariantStop {
            stop_id,
            lat: Some(lat),
            lon: Some(lon),
            relation,
        });
    }
    let variants = sqlx::query_as::<_, (String, String, String, Value)>(
        "SELECT id, line_id, direction, shape FROM route_variants WHERE in_service ORDER BY id",
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|(id, line_id, direction, shape)| RouteVariant {
        stops: variant_stops.remove(&id).unwrap_or_default(),
        id,
        line_id,
        direction,
        shape: serde_json::from_value(shape).unwrap_or_default(),
    })
    .collect();

    let mut trip_times: HashMap<String, (Vec<i32>, Vec<Option<i32>>)> = HashMap::new();
    for (trip, departure, arrival) in sqlx::query_as::<_, (String, i32, Option<i32>)>(
        "SELECT st.planned_trip_id, st.elapsed_seconds, st.arrival_elapsed_seconds
         FROM stop_times st JOIN planned_trips p ON p.id = st.planned_trip_id
         WHERE p.in_service ORDER BY st.planned_trip_id, st.position",
    )
    .fetch_all(&mut *conn)
    .await?
    {
        let entry = trip_times.entry(trip).or_default();
        entry.0.push(departure);
        entry.1.push(arrival);
    }
    let mut trips: HashMap<String, Vec<PlannedTrip>> = HashMap::new();
    for (id, timetable, variant_id, source_ref) in
        sqlx::query_as::<_, (String, String, String, Option<String>)>(
            "SELECT id, timetable_id, variant_id, source_ref FROM planned_trips
             WHERE in_service ORDER BY id",
        )
        .fetch_all(&mut *conn)
        .await?
    {
        let (times, arrivals) = trip_times.remove(&id).unwrap_or_default();
        trips.entry(timetable).or_default().push(PlannedTrip {
            id,
            variant_id,
            source_ref,
            times,
            arrivals,
        });
    }
    let timetables =
        sqlx::query_as::<_, (String, String, String, String, chrono::NaiveDate, String)>(
            "SELECT id, line_id, day_type, kind, valid_from, source_record_id
         FROM timetables WHERE in_service ORDER BY id",
        )
        .fetch_all(&mut *conn)
        .await?
        .into_iter()
        .map(
            |(id, line_id, day_type, kind, valid_from, source_id)| Timetable {
                trips: trips.remove(&id).unwrap_or_default(),
                id,
                line_id,
                day_type,
                kind,
                valid_from: Some(valid_from),
                source_id,
            },
        )
        .collect();

    Ok(Some(Snapshot {
        schema_version: SCHEMA_VERSION,
        snapshot_date,
        area: serde_json::from_value(area).expect("the load stores a valid area"),
        shape_tolerance_m: shape_tolerance_m as u32,
        sources,
        gaps,
        lines,
        stops,
        variants,
        timetables,
    }))
}

/// Every problem of the network under the staff-edit rules, in the contract's shape.
pub fn problems_of(network: &Snapshot) -> Vec<Problem> {
    validate::validate_with(network, Rules { staff_edit: true })
        .into_iter()
        .map(contract_problem)
        .collect()
}

fn contract_problem(problem: validate::Problem) -> Problem {
    Problem {
        failed: problem.failed,
        why: problem.why,
        how_to_fix: problem.how_to_fix,
    }
}

// ---------------------------------------------------------------------------------------------
// Applying a change to the network value.

/// Where an item goes in the network value. `relations` are the stop positions' OpenStreetMap
/// relations, for a variant.
fn put(
    network: &mut Snapshot,
    id: &str,
    values: &Values,
    relations: &[Option<i64>],
    problems: &mut Vec<Problem>,
) {
    remove(network, values.kind(), id);
    match values {
        Values::Line(line) => network.lines.push(Line {
            id: id.to_owned(),
            code: line.code.clone(),
            name: line.name.clone(),
            color: line.color.clone(),
        }),
        Values::Stop(stop) => network.stops.push(Stop {
            id: id.to_owned(),
            name: stop.name.clone(),
            lat: Some(stop.lat),
            lon: Some(stop.lon),
        }),
        Values::Variant(variant) => network.variants.push(RouteVariant {
            id: id.to_owned(),
            line_id: variant.line_id.clone(),
            direction: direction_str(variant.direction).to_owned(),
            shape: variant.shape.clone(),
            stops: variant
                .stops
                .iter()
                .zip(relations)
                .map(|(stop, relation)| VariantStop {
                    stop_id: stop.stop_id.clone(),
                    lat: Some(stop.lat),
                    lon: Some(stop.lon),
                    relation: *relation,
                })
                .collect(),
        }),
        Values::Timetable(table) => network.timetables.push(Timetable {
            id: id.to_owned(),
            line_id: table.line_id.clone(),
            day_type: calendar::as_str(table.day_type).to_owned(),
            kind: kind_str(table.kind).to_owned(),
            valid_from: Some(table.valid_from),
            source_id: STAFF_SOURCE_ID.to_owned(),
            trips: Vec::new(),
        }),
        Values::Trip(trip) => {
            let (times, arrivals) =
                parse_stop_times(&trip.stop_times).expect("checked before it is put");
            match network
                .timetables
                .iter_mut()
                .find(|t| t.id == trip.timetable_id)
            {
                Some(table) => table.trips.push(PlannedTrip {
                    id: id.to_owned(),
                    variant_id: trip.variant_id.clone(),
                    source_ref: None,
                    times,
                    arrivals,
                }),
                None => problems.push(Problem {
                    failed: format!(
                        "Trip {id} belongs to the unknown timetable {}.",
                        trip.timetable_id
                    ),
                    why: "Every trip must belong to an in-service timetable of the network."
                        .to_owned(),
                    how_to_fix: "Name a timetable that is in service, or create it first."
                        .to_owned(),
                }),
            }
        }
    }
}

/// Takes an item out of the network value; a timetable keeps its trips out with it.
fn remove(network: &mut Snapshot, kind: ItemKind, id: &str) {
    match kind {
        ItemKind::Line => network.lines.retain(|l| l.id != id),
        ItemKind::Stop => network.stops.retain(|s| s.id != id),
        ItemKind::Variant => network.variants.retain(|v| v.id != id),
        ItemKind::Timetable => network.timetables.retain(|t| t.id != id),
        ItemKind::Trip => {
            for table in &mut network.timetables {
                table.trips.retain(|t| t.id != id);
            }
        }
    }
}

/// A timetable keeps its stored source and trips when staff edit it.
fn keep_timetable_contents(network: &Snapshot, id: &str) -> Option<(String, Vec<PlannedTrip>)> {
    network
        .timetables
        .iter()
        .find(|t| t.id == id)
        .map(|t| (t.source_id.clone(), t.trips.clone()))
}

/// The relation of each new stop position: the stored one when the stop keeps its stored
/// coordinates, none when staff entered the position (owner decision 2026-11-30). A variant
/// loaded from the snapshot may not get a position no source supports.
fn relations(
    id: &str,
    values: &VariantValues,
    stored: &[VariantStop],
    origin: Origin,
    problems: &mut Vec<Problem>,
) -> Vec<Option<i64>> {
    values
        .stops
        .iter()
        .map(|stop| {
            let relation = stored
                .iter()
                .find(|old| {
                    old.stop_id == stop.stop_id
                        && old.lat == Some(stop.lat)
                        && old.lon == Some(stop.lon)
                })
                .and_then(|old| old.relation);
            if relation.is_none() && origin == Origin::Snapshot {
                problems.push(Problem {
                    failed: format!(
                        "Stop {} has a position in variant {id} that no source supports.",
                        stop.stop_id
                    ),
                    why: "A variant loaded from the snapshot keeps the OpenStreetMap positions of its stops (NET-003); a position entered by staff can only be in a variant created by staff.".to_owned(),
                    how_to_fix: "Keep the stop positions of this variant, or create a new variant with these positions, move its trips to it and retire this one.".to_owned(),
                });
            }
            relation
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Requests.

async fn begin(pool: &PgPool) -> Result<Tx, EditError> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET LOCAL statement_timeout = '30s'")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(LOCK_KEY)
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}

/// The network with the change applied, refused with its problems if any check fails.
async fn check_network(
    tx: &mut Tx,
    id: &str,
    change: Option<&Values>,
    remove_kind: ItemKind,
    stored: Option<&Stored>,
) -> Result<Vec<Option<i64>>, EditError> {
    let mut network = stored_network(tx).await?.ok_or(EditError::NotLoaded)?;
    let mut problems = Vec::new();
    let mut variant_relations = Vec::new();
    match change {
        None => remove(&mut network, remove_kind, id),
        Some(values) => {
            if let Values::Line(line) = values {
                let taken: Option<String> =
                    sqlx::query_scalar("SELECT id FROM lines WHERE code = $1 AND id <> $2 LIMIT 1")
                        .bind(&line.code)
                        .bind(id)
                        .fetch_optional(&mut **tx)
                        .await?;
                if let Some(other) = taken {
                    problems.push(Problem {
                        failed: format!("Line code {} is already used by line {other}.", line.code),
                        why: "Passengers and other features tell lines apart by their code."
                            .to_owned(),
                        how_to_fix: "Choose a code no other line uses, retired lines included."
                            .to_owned(),
                    });
                }
            }
            if let Values::Variant(variant) = values {
                let old = variant_stops(tx, id).await?;
                let origin = stored.map_or(Origin::Staff, |s| s.origin);
                variant_relations = relations(id, variant, &old, origin, &mut problems);
            }
            let kept = keep_timetable_contents(&network, id);
            put(&mut network, id, values, &variant_relations, &mut problems);
            if let (Values::Timetable(_), Some((source, trips))) = (values, kept)
                && let Some(table) = network.timetables.iter_mut().find(|t| t.id == id)
            {
                table.source_id = source;
                table.trips = trips;
            }
            if !network.sources.iter().any(|s| s.id == STAFF_SOURCE_ID) {
                network
                    .sources
                    .push(staff_source(Utc::now().with_timezone(&Lisbon).date_naive()));
            }
        }
    }
    problems.extend(problems_of(&network));
    if problems.is_empty() {
        Ok(variant_relations)
    } else {
        Err(EditError::Validation(problems))
    }
}

/// `POST /api/v1/admin/{kind}`.
pub async fn create(
    pool: &PgPool,
    actor: &Actor<'_>,
    id: &str,
    values: Values,
) -> Result<Outcome, EditError> {
    // A standalone dot segment is normalized away in the detail URL.
    if !valid_id(id) || matches!(id, "." | "..") {
        return Err(EditError::Invalid(
            "id must be 1 to 64 ASCII letters, digits, '-' or '.', and cannot be '.' or '..'"
                .to_owned(),
        ));
    }
    let values = checked(values)?;
    let kind = values.kind();
    let mut tx = begin(pool).await?;
    if stored_network(&mut tx).await?.is_none() {
        return Err(EditError::NotLoaded);
    }
    if let Some(existing) = read(&mut tx, kind, id).await? {
        // NED-007, NED-008: a repeat of a staff create answers the item; an id is never reused.
        return if existing.origin == Origin::Staff && existing.values == values {
            Ok(Outcome::Unchanged(existing))
        } else {
            Err(EditError::AlreadyExists(Box::new(existing)))
        };
    }
    let relations = check_network(&mut tx, id, Some(&values), kind, None).await?;
    write_create(&mut tx, id, &values, &relations).await?;
    let after = read(&mut tx, kind, id).await?.expect("just created");
    record(&mut tx, actor, "created", None, &after).await?;
    tx.commit().await?;
    Ok(Outcome::Created(after))
}

/// `PUT /api/v1/admin/{kind}/{id}` (FR-44, NED-005): overwrites the stored values.
pub async fn edit(
    pool: &PgPool,
    actor: &Actor<'_>,
    id: &str,
    values: Values,
    expected_version: i32,
) -> Result<Outcome, EditError> {
    let kind = values.kind();
    if !valid_id(id) {
        return Err(EditError::NotFound);
    }
    let values = checked(values)?;
    let mut tx = begin(pool).await?;
    let stored = read(&mut tx, kind, id).await?.ok_or(EditError::NotFound)?;
    if stored.values == values {
        return Ok(Outcome::Unchanged(stored));
    }
    if !stored.in_service {
        return Err(EditError::Invalid(
            "this item is retired; a retired item keeps its last values".to_owned(),
        ));
    }
    if stored.version != expected_version {
        return Err(EditError::VersionConflict(Box::new(stored)));
    }
    match (&stored.values, &values) {
        (Values::Trip(old), Values::Trip(new))
            if old.timetable_id != new.timetable_id || old.variant_id != new.variant_id =>
        {
            return Err(EditError::Invalid(
                "a trip that moves to another variant or timetable gets a new identifier (NET-021): create a new trip and retire this one".to_owned(),
            ));
        }
        (Values::Timetable(old), Values::Timetable(new))
            if (old.line_id != new.line_id
                || old.day_type != new.day_type
                || old.kind != new.kind)
                && sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS (SELECT 1 FROM planned_trips WHERE timetable_id = $1)",
                )
                .bind(id)
                .fetch_one(&mut *tx)
                .await? =>
        {
            return Err(EditError::Invalid(
                "the line, day type and kind of a timetable with trips cannot change, because its trips would change identity (NET-021): create a new timetable".to_owned(),
            ));
        }
        _ => {}
    }
    let relations = check_network(&mut tx, id, Some(&values), kind, Some(&stored)).await?;
    write_edit(&mut tx, id, &values, &relations).await?;
    let after = read(&mut tx, kind, id).await?.expect("just edited");
    record(&mut tx, actor, "edited", Some(&stored), &after).await?;
    tx.commit().await?;
    Ok(Outcome::Applied(after))
}

/// `POST /api/v1/admin/{kind}/{id}/retire` (NED-002, NED-004).
pub async fn retire(
    pool: &PgPool,
    actor: &Actor<'_>,
    kind: ItemKind,
    id: &str,
    expected_version: i32,
) -> Result<Outcome, EditError> {
    if !valid_id(id) {
        return Err(EditError::NotFound);
    }
    let mut tx = begin(pool).await?;
    let stored = read(&mut tx, kind, id).await?.ok_or(EditError::NotFound)?;
    if !stored.in_service {
        return Ok(Outcome::Unchanged(stored));
    }
    if stored.version != expected_version {
        return Err(EditError::VersionConflict(Box::new(stored)));
    }
    let used_by = users(&mut tx, kind, id).await?;
    if !used_by.is_empty() {
        return Err(EditError::InUse(used_by));
    }
    check_network(&mut tx, id, None, kind, Some(&stored)).await?;
    sqlx::query(&format!(
        "UPDATE {} SET in_service = false, version = version + 1 WHERE id = $1",
        table_of(kind)
    ))
    .bind(id)
    .execute(&mut *tx)
    .await?;
    let after = read(&mut tx, kind, id).await?.expect("just retired");
    record(&mut tx, actor, "retired", Some(&stored), &after).await?;
    tx.commit().await?;
    Ok(Outcome::Applied(after))
}

/// In-service items that use the item (NED-004): a stop by variants, a variant by trips, a line
/// by variants and timetables, a timetable by trips.
async fn users(tx: &mut Tx, kind: ItemKind, id: &str) -> Result<Vec<ItemRef>, sqlx::Error> {
    let sql = match kind {
        ItemKind::Stop => {
            "SELECT DISTINCT 'variant', v.id FROM variant_stops vs
             JOIN route_variants v ON v.id = vs.variant_id
             WHERE vs.stop_id = $1 AND v.in_service"
        }
        ItemKind::Line => {
            "SELECT 'variant', id FROM route_variants WHERE line_id = $1 AND in_service
             UNION ALL
             SELECT 'timetable', id FROM timetables WHERE line_id = $1 AND in_service"
        }
        ItemKind::Variant => {
            "SELECT 'trip', id FROM planned_trips WHERE variant_id = $1 AND in_service"
        }
        ItemKind::Timetable => {
            "SELECT 'trip', id FROM planned_trips WHERE timetable_id = $1 AND in_service"
        }
        ItemKind::Trip => return Ok(Vec::new()),
    };
    let mut rows: Vec<(String, String)> = sqlx::query_as(sql).bind(id).fetch_all(&mut **tx).await?;
    rows.sort();
    Ok(rows
        .into_iter()
        .map(|(kind, id)| ItemRef {
            kind: match kind.as_str() {
                "variant" => ItemKind::Variant,
                "timetable" => ItemKind::Timetable,
                _ => ItemKind::Trip,
            },
            id,
        })
        .collect())
}

// ---------------------------------------------------------------------------------------------
// Writes: only the touched rows (R11).

async fn write_variant_stops(
    tx: &mut Tx,
    id: &str,
    variant: &VariantValues,
    relations: &[Option<i64>],
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM variant_stops WHERE variant_id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await?;
    for (index, (stop, relation)) in variant.stops.iter().zip(relations).enumerate() {
        sqlx::query(
            "INSERT INTO variant_stops (variant_id, position, stop_id, lat, lon, position_relation)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(id)
        .bind(index as i32 + 1)
        .bind(&stop.stop_id)
        .bind(stop.lat)
        .bind(stop.lon)
        .bind(relation)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

async fn write_stop_times(tx: &mut Tx, id: &str, trip: &TripValues) -> Result<(), sqlx::Error> {
    let (departures, arrivals) =
        parse_stop_times(&trip.stop_times).expect("checked before it is written");
    sqlx::query("DELETE FROM stop_times WHERE planned_trip_id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "INSERT INTO stop_times
             (planned_trip_id, position, stop_id, elapsed_seconds, arrival_elapsed_seconds)
         SELECT $1, vs.position, vs.stop_id, t.departure, t.arrival
         FROM UNNEST($3::int[], $4::int[]) WITH ORDINALITY AS t(departure, arrival, position)
         JOIN variant_stops vs ON vs.variant_id = $2 AND vs.position = t.position",
    )
    .bind(id)
    .bind(&trip.variant_id)
    .bind(departures)
    .bind(arrivals)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn write_create(
    tx: &mut Tx,
    id: &str,
    values: &Values,
    relations: &[Option<i64>],
) -> Result<(), sqlx::Error> {
    match values {
        Values::Line(line) => {
            sqlx::query(
                "INSERT INTO lines (id, code, name, color, origin) VALUES ($1, $2, $3, $4, 'staff')",
            )
            .bind(id)
            .bind(&line.code)
            .bind(&line.name)
            .bind(&line.color)
            .execute(&mut **tx)
            .await?;
        }
        Values::Stop(stop) => {
            sqlx::query(
                "INSERT INTO stops (id, name, lat, lon, origin) VALUES ($1, $2, $3, $4, 'staff')",
            )
            .bind(id)
            .bind(&stop.name)
            .bind(stop.lat)
            .bind(stop.lon)
            .execute(&mut **tx)
            .await?;
        }
        Values::Variant(variant) => {
            sqlx::query(
                "INSERT INTO route_variants
                     (id, line_id, direction, origin_stop_id, destination_stop_id, shape, origin)
                 VALUES ($1, $2, $3, $4, $5, $6, 'staff')",
            )
            .bind(id)
            .bind(&variant.line_id)
            .bind(direction_str(variant.direction))
            .bind(&variant.stops[0].stop_id)
            .bind(&variant.stops[variant.stops.len() - 1].stop_id)
            .bind(serde_json::to_value(&variant.shape).expect("a shape serialises"))
            .execute(&mut **tx)
            .await?;
            write_variant_stops(tx, id, variant, relations).await?;
        }
        Values::Timetable(table) => {
            let source = staff_source(Utc::now().with_timezone(&Lisbon).date_naive());
            sqlx::query(
                "INSERT INTO source_records
                     (id, title, source, url, checksum, retrieved_on, licence, attribution,
                      prepared_by, method)
                 VALUES ($1, $2, $3, NULL, NULL, $4, $5, NULL, $6, $7)
                 ON CONFLICT (id) DO NOTHING",
            )
            .bind(&source.id)
            .bind(&source.title)
            .bind(&source.source)
            .bind(source.retrieved_on)
            .bind(&source.licence)
            .bind(&source.prepared_by)
            .bind(&source.method)
            .execute(&mut **tx)
            .await?;
            sqlx::query(
                "INSERT INTO timetables
                     (id, line_id, day_type, kind, valid_from, source_record_id, origin)
                 VALUES ($1, $2, $3, $4, $5, $6, 'staff')",
            )
            .bind(id)
            .bind(&table.line_id)
            .bind(calendar::as_str(table.day_type))
            .bind(kind_str(table.kind))
            .bind(table.valid_from)
            .bind(STAFF_SOURCE_ID)
            .execute(&mut **tx)
            .await?;
        }
        Values::Trip(trip) => {
            sqlx::query(
                "INSERT INTO planned_trips (id, timetable_id, variant_id, origin)
                 VALUES ($1, $2, $3, 'staff')",
            )
            .bind(id)
            .bind(&trip.timetable_id)
            .bind(&trip.variant_id)
            .execute(&mut **tx)
            .await?;
            write_stop_times(tx, id, trip).await?;
        }
    }
    Ok(())
}

async fn write_edit(
    tx: &mut Tx,
    id: &str,
    values: &Values,
    relations: &[Option<i64>],
) -> Result<(), sqlx::Error> {
    match values {
        Values::Line(line) => {
            sqlx::query(
                "UPDATE lines SET code = $2, name = $3, color = $4, version = version + 1
                 WHERE id = $1",
            )
            .bind(id)
            .bind(&line.code)
            .bind(&line.name)
            .bind(&line.color)
            .execute(&mut **tx)
            .await?;
        }
        Values::Stop(stop) => {
            sqlx::query(
                "UPDATE stops SET name = $2, lat = $3, lon = $4, version = version + 1 WHERE id = $1",
            )
            .bind(id)
            .bind(&stop.name)
            .bind(stop.lat)
            .bind(stop.lon)
            .execute(&mut **tx)
            .await?;
        }
        Values::Variant(variant) => {
            sqlx::query(
                "UPDATE route_variants SET line_id = $2, direction = $3, origin_stop_id = $4,
                     destination_stop_id = $5, shape = $6, version = version + 1
                 WHERE id = $1",
            )
            .bind(id)
            .bind(&variant.line_id)
            .bind(direction_str(variant.direction))
            .bind(&variant.stops[0].stop_id)
            .bind(&variant.stops[variant.stops.len() - 1].stop_id)
            .bind(serde_json::to_value(&variant.shape).expect("a shape serialises"))
            .execute(&mut **tx)
            .await?;
            write_variant_stops(tx, id, variant, relations).await?;
            // The in-service trips of the variant serve its new stops at the same positions.
            sqlx::query(
                "UPDATE stop_times st SET stop_id = vs.stop_id
                 FROM planned_trips p, variant_stops vs
                 WHERE p.id = st.planned_trip_id AND p.variant_id = $1 AND p.in_service
                   AND vs.variant_id = $1 AND vs.position = st.position
                   AND st.stop_id <> vs.stop_id",
            )
            .bind(id)
            .execute(&mut **tx)
            .await?;
        }
        Values::Timetable(table) => {
            sqlx::query(
                "UPDATE timetables SET line_id = $2, day_type = $3, kind = $4, valid_from = $5,
                     version = version + 1
                 WHERE id = $1",
            )
            .bind(id)
            .bind(&table.line_id)
            .bind(calendar::as_str(table.day_type))
            .bind(kind_str(table.kind))
            .bind(table.valid_from)
            .execute(&mut **tx)
            .await?;
        }
        Values::Trip(trip) => {
            sqlx::query("UPDATE planned_trips SET version = version + 1 WHERE id = $1")
                .bind(id)
                .execute(&mut **tx)
                .await?;
            write_stop_times(tx, id, trip).await?;
        }
    }
    Ok(())
}

/// Names of the value fields that differ, sorted.
fn changed_fields(before: Option<&Value>, after: &Value) -> Vec<String> {
    let mut fields: Vec<String> = after
        .as_object()
        .expect("an item is an object")
        .iter()
        .filter(|(name, value)| {
            !["id", "origin", "version"].contains(&name.as_str())
                && before.is_none_or(|before| before.get(name.as_str()) != Some(*value))
        })
        .map(|(name, _)| name.clone())
        .collect();
    if before.is_none() {
        fields.retain(|name| name != "in_service");
    }
    fields.sort();
    fields
}

/// One `network_edits` row with the full values and one audit entry pointing to it (NED-006).
async fn record(
    tx: &mut Tx,
    actor: &Actor<'_>,
    action: &str,
    before: Option<&Stored>,
    after: &Stored,
) -> Result<(), sqlx::Error> {
    let kind = after.values.kind();
    let before = before.map(Stored::to_json);
    let after_json = after.to_json();
    let edit_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_edits (occurred_at, actor_id, item_kind, item_id, action, before, after)
         VALUES (now(), $1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(actor.account)
    .bind(kind.as_str())
    .bind(&after.id)
    .bind(action)
    .bind(&before)
    .bind(&after_json)
    .fetch_one(&mut **tx)
    .await?;
    let summary = NetworkEditSummary {
        item_kind: kind,
        edit_id,
        fields: changed_fields(before.as_ref(), &after_json),
        sha256: Sha256::digest(serde_json::to_vec(&after_json).expect("an item serialises"))
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    };
    let event = match action {
        "created" => SecurityEvent::network_item_created,
        "edited" => SecurityEvent::network_item_edited,
        _ => SecurityEvent::network_item_retired,
    };
    emit_event(
        actor.sink,
        tx,
        event(actor.account, actor.role, &after.id, &summary).with_address(actor.address),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn changed_fields_name_only_the_values_that_differ() {
        let before = json!({ "id": "s", "name": "A", "lat": 1.0, "lon": 2.0,
                             "origin": "staff", "in_service": true, "version": 1 });
        let after = json!({ "id": "s", "name": "B", "lat": 1.0, "lon": 2.0,
                            "origin": "staff", "in_service": true, "version": 2 });
        assert_eq!(changed_fields(Some(&before), &after), ["name"]);
        let retired = json!({ "id": "s", "name": "A", "lat": 1.0, "lon": 2.0,
                              "origin": "staff", "in_service": false, "version": 2 });
        assert_eq!(changed_fields(Some(&before), &retired), ["in_service"]);
        assert_eq!(changed_fields(None, &before), ["lat", "lon", "name"]);
    }

    #[test]
    fn stop_times_must_be_in_position_order_and_well_formed() {
        let time = |position, departure: &str| StopTimeInput {
            position,
            departure_local_time: departure.to_owned(),
            arrival_local_time: None,
        };
        assert!(parse_stop_times(&[time(1, "08:00:00"), time(2, "08:05:00")]).is_ok());
        assert!(parse_stop_times(&[time(2, "08:00:00"), time(1, "08:05:00")]).is_err());
        assert!(parse_stop_times(&[time(1, "8:00")]).is_err());
    }

    #[test]
    fn a_new_position_in_a_snapshot_variant_is_a_problem_and_a_kept_one_keeps_its_relation() {
        let stored = vec![VariantStop {
            stop_id: "a".into(),
            lat: Some(40.1),
            lon: Some(-8.4),
            relation: Some(7),
        }];
        let values = |lat| VariantValues {
            line_id: "S1".into(),
            direction: Direction::Outbound,
            stops: vec![VariantStopInput {
                stop_id: "a".into(),
                lat,
                lon: -8.4,
            }],
            shape: Vec::new(),
        };
        let mut problems = Vec::new();
        assert_eq!(
            relations("v", &values(40.1), &stored, Origin::Snapshot, &mut problems),
            [Some(7)]
        );
        assert!(problems.is_empty());
        assert_eq!(
            relations("v", &values(40.2), &stored, Origin::Staff, &mut problems),
            [None]
        );
        assert!(problems.is_empty());
        relations("v", &values(40.2), &stored, Origin::Snapshot, &mut problems);
        assert_eq!(problems.len(), 1);
    }
}
