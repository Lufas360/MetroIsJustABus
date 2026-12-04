//! Loads a snapshot in one transaction (NET-025, R8, R19).

use std::{future::Future, time::Duration};

use chrono::Utc;
use sqlx::{PgPool, Postgres, Transaction};

use super::{
    NetworkStatus,
    snapshot::{self, Snapshot},
    validate::{Problem, Rules, validate, validate_with},
};

/// Serialises concurrent loads. Distinct from the bootstrap lock.
pub const LOCK_KEY: i64 = 0x4E45_5457_4F52_4B01;
/// Limit of each statement of a load, which also bounds the wait for the lock (R19).
pub const LOAD_TIME_LIMIT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadOutcome {
    Loaded,
    /// The same file is already loaded.
    Unchanged,
}

#[derive(Debug)]
pub enum LoadError {
    /// The file breaks NET-004. Retrying would not help.
    Refused(Vec<Problem>),
    /// The data store failed or the time limit passed. The data did not change.
    Database(sqlx::Error),
}

impl From<sqlx::Error> for LoadError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

pub async fn load(pool: &PgPool, bytes: &[u8]) -> Result<LoadOutcome, LoadError> {
    load_with_limit(pool, bytes, LOAD_TIME_LIMIT).await
}

pub async fn load_with_limit(
    pool: &PgPool,
    bytes: &[u8],
    limit: Duration,
) -> Result<LoadOutcome, LoadError> {
    let snapshot = snapshot::parse(bytes).map_err(|cause| {
        LoadError::Refused(vec![Problem {
            failed: format!("The snapshot file could not be understood: {cause}."),
            why: "The file does not follow the snapshot format.".to_owned(),
            how_to_fix:
                "Rebuild the snapshot with the network tool of this version of the project."
                    .to_owned(),
        }])
    })?;
    let problems = validate(&snapshot);
    if !problems.is_empty() {
        return Err(LoadError::Refused(problems));
    }
    let hash = snapshot::sha256(bytes);

    let mut tx = pool.begin().await?;
    sqlx::query(&format!(
        "SET LOCAL statement_timeout = {}",
        limit.as_millis()
    ))
    .execute(&mut *tx)
    .await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(LOCK_KEY)
        .execute(&mut *tx)
        .await?;
    let current: Option<String> = sqlx::query_scalar("SELECT content_sha256 FROM network_snapshot")
        .fetch_optional(&mut *tx)
        .await?;
    if current.as_deref() == Some(hash.as_str()) {
        tx.commit().await?;
        return Ok(LoadOutcome::Unchanged);
    }
    // 005 R12, NED-009: staff items stay; a snapshot that would leave one depending on a retired
    // item, or put a second timetable in service next to a staff one, is refused.
    let staff_items = has_staff_items(&mut tx).await?;
    if staff_items {
        let conflicts = staff_conflicts(&mut tx, &snapshot).await?;
        if !conflicts.is_empty() {
            return Err(LoadError::Refused(conflicts));
        }
    }
    write_sources(&mut tx, &snapshot).await?;
    write_network(&mut tx, &snapshot).await?;
    write_timetables(&mut tx, &snapshot).await?;
    if staff_items {
        // Backstop: the merged network, snapshot and staff items, passes the staff-edit rules.
        let merged = super::edit::stored_network(&mut tx)
            .await?
            .expect("written in this transaction");
        let problems = validate_with(&merged, Rules { staff_edit: true });
        if !problems.is_empty() {
            return Err(LoadError::Refused(problems));
        }
    }
    sqlx::query(
        "DELETE FROM source_records WHERE NOT (id = ANY($1))
         AND id NOT IN (SELECT source_record_id FROM timetables)",
    )
    .bind(ids(snapshot.sources.iter().map(|s| &s.id)))
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO network_snapshot
             (singleton, content_sha256, schema_version, snapshot_date, area,
              shape_tolerance_m, loaded_at)
         VALUES (true, $1, $2, $3, $4, $5, $6)
         ON CONFLICT (singleton) DO UPDATE SET
             content_sha256 = EXCLUDED.content_sha256,
             schema_version = EXCLUDED.schema_version,
             snapshot_date = EXCLUDED.snapshot_date,
             area = EXCLUDED.area,
             shape_tolerance_m = EXCLUDED.shape_tolerance_m,
             loaded_at = EXCLUDED.loaded_at",
    )
    .bind(hash)
    .bind(snapshot.schema_version as i32)
    .bind(snapshot.snapshot_date)
    .bind(serde_json::to_value(snapshot.area).expect("an area serializes"))
    .bind(snapshot.shape_tolerance_m as i32)
    .bind(Utc::now())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(LoadOutcome::Loaded)
}

fn ids<'a>(values: impl Iterator<Item = &'a String>) -> Vec<String> {
    values.cloned().collect()
}

async fn write_sources(
    tx: &mut Transaction<'_, Postgres>,
    snapshot: &Snapshot,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM data_gaps")
        .execute(&mut **tx)
        .await?;
    for source in &snapshot.sources {
        sqlx::query(
            "INSERT INTO source_records
                 (id, title, source, url, checksum, retrieved_on, licence, attribution,
                  prepared_by, method)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
             ON CONFLICT (id) DO UPDATE SET
                 title = EXCLUDED.title, source = EXCLUDED.source, url = EXCLUDED.url,
                 checksum = EXCLUDED.checksum, retrieved_on = EXCLUDED.retrieved_on,
                 licence = EXCLUDED.licence, attribution = EXCLUDED.attribution,
                 prepared_by = EXCLUDED.prepared_by, method = EXCLUDED.method",
        )
        .bind(&source.id)
        .bind(&source.title)
        .bind(&source.source)
        .bind(&source.url)
        .bind(&source.checksum)
        .bind(source.retrieved_on)
        .bind(&source.licence)
        .bind(&source.attribution)
        .bind(&source.prepared_by)
        .bind(&source.method)
        .execute(&mut **tx)
        .await?;
    }
    for gap in &snapshot.gaps {
        sqlx::query(
            "INSERT INTO data_gaps (id, subject, description, handling, source_record_id)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(&gap.id)
        .bind(&gap.subject)
        .bind(&gap.description)
        .bind(&gap.handling)
        .bind(&gap.source_id)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

async fn write_network(
    tx: &mut Transaction<'_, Postgres>,
    snapshot: &Snapshot,
) -> Result<(), sqlx::Error> {
    // 005 R12: rows the snapshot contains become snapshot rows in service; `version` goes up
    // only when their values change (NED-008). Absent snapshot rows are retired; staff rows stay.
    for line in &snapshot.lines {
        sqlx::query(
            "INSERT INTO lines (id, code, name, color) VALUES ($1, $2, $3, $4)
             ON CONFLICT (id) DO UPDATE SET
                 code = EXCLUDED.code, name = EXCLUDED.name, color = EXCLUDED.color,
                 origin = 'snapshot', in_service = true,
                 version = lines.version + CASE
                     WHEN (lines.code, lines.name, lines.color, lines.in_service)
                          IS DISTINCT FROM (EXCLUDED.code, EXCLUDED.name, EXCLUDED.color, true)
                     THEN 1 ELSE 0 END",
        )
        .bind(&line.id)
        .bind(&line.code)
        .bind(&line.name)
        .bind(&line.color)
        .execute(&mut **tx)
        .await?;
    }
    retire_absent(tx, "lines", ids(snapshot.lines.iter().map(|l| &l.id))).await?;
    for stop in &snapshot.stops {
        sqlx::query(
            "INSERT INTO stops (id, name, lat, lon) VALUES ($1, $2, $3, $4)
             ON CONFLICT (id) DO UPDATE SET
                 name = EXCLUDED.name, lat = EXCLUDED.lat, lon = EXCLUDED.lon,
                 origin = 'snapshot', in_service = true,
                 version = stops.version + CASE
                     WHEN (stops.name, stops.lat, stops.lon, stops.in_service)
                          IS DISTINCT FROM (EXCLUDED.name, EXCLUDED.lat, EXCLUDED.lon, true)
                     THEN 1 ELSE 0 END",
        )
        .bind(&stop.id)
        .bind(&stop.name)
        .bind(stop.lat)
        .bind(stop.lon)
        .execute(&mut **tx)
        .await?;
    }
    retire_absent(tx, "stops", ids(snapshot.stops.iter().map(|s| &s.id))).await?;

    for variant in &snapshot.variants {
        let first = &variant.stops[0].stop_id;
        let last = &variant.stops[variant.stops.len() - 1].stop_id;
        sqlx::query(
            "INSERT INTO route_variants
                 (id, line_id, direction, origin_stop_id, destination_stop_id, shape)
             VALUES ($1, $2, $3, $4, $5, $6)
             ON CONFLICT (id) DO UPDATE SET
                 line_id = EXCLUDED.line_id, direction = EXCLUDED.direction,
                 origin_stop_id = EXCLUDED.origin_stop_id,
                 destination_stop_id = EXCLUDED.destination_stop_id,
                 shape = EXCLUDED.shape, origin = 'snapshot', in_service = true,
                 version = route_variants.version + CASE
                     WHEN (route_variants.line_id, route_variants.direction,
                           route_variants.origin_stop_id, route_variants.destination_stop_id,
                           route_variants.shape, route_variants.in_service)
                          IS DISTINCT FROM (EXCLUDED.line_id, EXCLUDED.direction,
                           EXCLUDED.origin_stop_id, EXCLUDED.destination_stop_id,
                           EXCLUDED.shape, true)
                     THEN 1 ELSE 0 END",
        )
        .bind(&variant.id)
        .bind(&variant.line_id)
        .bind(&variant.direction)
        .bind(first)
        .bind(last)
        .bind(serde_json::to_value(&variant.shape).expect("a shape serializes"))
        .execute(&mut **tx)
        .await?;
    }
    let variant_ids = ids(snapshot.variants.iter().map(|v| &v.id));
    retire_absent(tx, "route_variants", variant_ids.clone()).await?;

    let (mut variant, mut position, mut stop) = (Vec::new(), Vec::new(), Vec::new());
    let (mut lat, mut lon, mut relation) = (Vec::new(), Vec::new(), Vec::new());
    for item in &snapshot.variants {
        for (index, entry) in item.stops.iter().enumerate() {
            variant.push(item.id.clone());
            position.push(index as i32 + 1);
            stop.push(entry.stop_id.clone());
            lat.push(entry.lat);
            lon.push(entry.lon);
            relation.push(entry.relation);
        }
    }
    // A stored variant whose stops change gets a new version too.
    sqlx::query(
        "WITH new AS (
             SELECT * FROM UNNEST($1::text[], $2::int[], $3::text[], $4::float8[], $5::float8[],
                                  $6::int8[])),
         old AS (
             SELECT variant_id, position, stop_id, lat, lon, position_relation
             FROM variant_stops WHERE variant_id = ANY($7))
         UPDATE route_variants SET version = version + 1
         WHERE id IN (SELECT variant_id FROM old) AND id IN (SELECT item FROM (
             (SELECT * FROM new EXCEPT SELECT * FROM old)
             UNION ALL (SELECT * FROM old EXCEPT SELECT * FROM new)) AS changed (item))",
    )
    .bind(&variant)
    .bind(&position)
    .bind(&stop)
    .bind(&lat)
    .bind(&lon)
    .bind(&relation)
    .bind(&variant_ids)
    .execute(&mut **tx)
    .await?;
    sqlx::query("DELETE FROM variant_stops WHERE variant_id = ANY($1)")
        .bind(&variant_ids)
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "INSERT INTO variant_stops (variant_id, position, stop_id, lat, lon, position_relation)
         SELECT * FROM UNNEST($1::text[], $2::int[], $3::text[], $4::float8[], $5::float8[], $6::int8[])",
    )
    .bind(variant)
    .bind(position)
    .bind(stop)
    .bind(lat)
    .bind(lon)
    .bind(relation)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn write_timetables(
    tx: &mut Transaction<'_, Postgres>,
    snapshot: &Snapshot,
) -> Result<(), sqlx::Error> {
    let variants: std::collections::HashMap<&str, &super::snapshot::RouteVariant> = snapshot
        .variants
        .iter()
        .map(|v| (v.id.as_str(), v))
        .collect();
    let (mut trip_ids, mut tables, mut trip_variants, mut refs) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut times_trip, mut times_position, mut times_stop, mut times_elapsed) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    // 001b R8: the arrival goes in the same row and statement as its departure.
    let mut times_arrival: Vec<Option<i32>> = Vec::new();
    // Absent snapshot timetables leave service first, so a timetable renamed by the snapshot can
    // take over its combination under the partial unique index (005 migration 0010).
    retire_absent(
        tx,
        "timetables",
        ids(snapshot.timetables.iter().map(|t| &t.id)),
    )
    .await?;
    for table in &snapshot.timetables {
        sqlx::query(
            "INSERT INTO timetables (id, line_id, day_type, kind, valid_from, source_record_id)
             VALUES ($1, $2, $3, $4, $5, $6)
             ON CONFLICT (id) DO UPDATE SET
                 line_id = EXCLUDED.line_id, day_type = EXCLUDED.day_type, kind = EXCLUDED.kind,
                 valid_from = EXCLUDED.valid_from, source_record_id = EXCLUDED.source_record_id,
                 origin = 'snapshot', in_service = true,
                 version = timetables.version + CASE
                     WHEN (timetables.line_id, timetables.day_type, timetables.kind,
                           timetables.valid_from, timetables.source_record_id,
                           timetables.in_service)
                          IS DISTINCT FROM (EXCLUDED.line_id, EXCLUDED.day_type, EXCLUDED.kind,
                           EXCLUDED.valid_from, EXCLUDED.source_record_id, true)
                     THEN 1 ELSE 0 END",
        )
        .bind(&table.id)
        .bind(&table.line_id)
        .bind(&table.day_type)
        .bind(&table.kind)
        .bind(table.valid_from)
        .bind(&table.source_id)
        .execute(&mut **tx)
        .await?;
        for trip in &table.trips {
            trip_ids.push(trip.id.clone());
            tables.push(table.id.clone());
            trip_variants.push(trip.variant_id.clone());
            refs.push(trip.source_ref.clone());
            let stops = &variants[trip.variant_id.as_str()].stops;
            for (index, ((stop, elapsed), arrival)) in stops
                .iter()
                .zip(&trip.times)
                .zip(&trip.arrivals)
                .enumerate()
            {
                times_trip.push(trip.id.clone());
                times_position.push(index as i32 + 1);
                times_stop.push(stop.stop_id.clone());
                times_elapsed.push(*elapsed);
                times_arrival.push(*arrival);
            }
        }
    }
    sqlx::query(
        "INSERT INTO planned_trips (id, timetable_id, variant_id, source_ref)
         SELECT * FROM UNNEST($1::text[], $2::text[], $3::text[], $4::text[])
         ON CONFLICT (id) DO UPDATE SET
             timetable_id = EXCLUDED.timetable_id, variant_id = EXCLUDED.variant_id,
             source_ref = EXCLUDED.source_ref, origin = 'snapshot', in_service = true,
             version = planned_trips.version + CASE
                 WHEN (planned_trips.timetable_id, planned_trips.variant_id,
                       planned_trips.source_ref, planned_trips.in_service)
                      IS DISTINCT FROM (EXCLUDED.timetable_id, EXCLUDED.variant_id,
                       EXCLUDED.source_ref, true)
                 THEN 1 ELSE 0 END",
    )
    .bind(&trip_ids)
    .bind(tables)
    .bind(trip_variants)
    .bind(refs)
    .execute(&mut **tx)
    .await?;
    retire_absent(tx, "planned_trips", trip_ids.clone()).await?;
    // A stored trip whose stop times change gets a new version too.
    sqlx::query(
        "WITH new AS (
             SELECT * FROM UNNEST($1::text[], $2::int[], $3::text[], $4::int[], $5::int[])),
         old AS (
             SELECT planned_trip_id, position, stop_id, elapsed_seconds, arrival_elapsed_seconds
             FROM stop_times WHERE planned_trip_id = ANY($6))
         UPDATE planned_trips SET version = version + 1
         WHERE id IN (SELECT planned_trip_id FROM old) AND id IN (SELECT item FROM (
             (SELECT * FROM new EXCEPT SELECT * FROM old)
             UNION ALL (SELECT * FROM old EXCEPT SELECT * FROM new)) AS changed (item))",
    )
    .bind(&times_trip)
    .bind(&times_position)
    .bind(&times_stop)
    .bind(&times_elapsed)
    .bind(&times_arrival)
    .bind(&trip_ids)
    .execute(&mut **tx)
    .await?;
    sqlx::query("DELETE FROM stop_times WHERE planned_trip_id = ANY($1)")
        .bind(&trip_ids)
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "INSERT INTO stop_times
             (planned_trip_id, position, stop_id, elapsed_seconds, arrival_elapsed_seconds)
         SELECT * FROM UNNEST($1::text[], $2::int[], $3::text[], $4::int[], $5::int[])",
    )
    .bind(times_trip)
    .bind(times_position)
    .bind(times_stop)
    .bind(times_elapsed)
    .bind(times_arrival)
    .execute(&mut **tx)
    .await?;
    // A staff trip on a snapshot variant serves that variant's stops at the same positions.
    sqlx::query(
        "UPDATE stop_times st SET stop_id = vs.stop_id
         FROM planned_trips p, variant_stops vs
         WHERE p.id = st.planned_trip_id AND p.in_service AND p.origin = 'staff'
           AND vs.variant_id = p.variant_id AND vs.position = st.position
           AND st.stop_id <> vs.stop_id",
    )
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Retires the snapshot rows of `table` that the snapshot no longer contains; rows created by
/// staff stay in service (005 NED-009).
async fn retire_absent(
    tx: &mut Transaction<'_, Postgres>,
    table: &str,
    present: Vec<String>,
) -> Result<(), sqlx::Error> {
    sqlx::query(&format!(
        "UPDATE {table} SET in_service = false, version = version + 1
         WHERE origin = 'snapshot' AND in_service AND NOT (id = ANY($1))"
    ))
    .bind(present)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn has_staff_items(tx: &mut Transaction<'_, Postgres>) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM lines WHERE origin = 'staff')
             OR EXISTS (SELECT 1 FROM stops WHERE origin = 'staff')
             OR EXISTS (SELECT 1 FROM route_variants WHERE origin = 'staff')
             OR EXISTS (SELECT 1 FROM timetables WHERE origin = 'staff')
             OR EXISTS (SELECT 1 FROM planned_trips WHERE origin = 'staff')",
    )
    .fetch_one(&mut **tx)
    .await
}

/// 005 R12: what the snapshot would retire that an in-service staff item it does not contain
/// still uses, and timetables it would put in service where a staff timetable now is. Each
/// problem names both items.
async fn staff_conflicts(
    tx: &mut Transaction<'_, Postgres>,
    snapshot: &Snapshot,
) -> Result<Vec<Problem>, sqlx::Error> {
    let present = |kind: &str| -> Vec<String> {
        match kind {
            "line" => ids(snapshot.lines.iter().map(|l| &l.id)),
            "stop" => ids(snapshot.stops.iter().map(|s| &s.id)),
            "variant" => ids(snapshot.variants.iter().map(|v| &v.id)),
            "timetable" => ids(snapshot.timetables.iter().map(|t| &t.id)),
            _ => ids(snapshot
                .timetables
                .iter()
                .flat_map(|t| t.trips.iter().map(|trip| &trip.id))),
        }
    };
    let table = |kind: &str| match kind {
        "line" => "lines",
        "stop" => "stops",
        "variant" => "route_variants",
        "timetable" => "timetables",
        _ => "planned_trips",
    };
    // (what is retired, who uses it, how `u` uses `r`)
    let uses = [
        (
            "stop",
            "variant",
            "EXISTS (SELECT 1 FROM variant_stops vs WHERE vs.variant_id = u.id AND vs.stop_id = r.id)",
        ),
        ("line", "variant", "u.line_id = r.id"),
        ("line", "timetable", "u.line_id = r.id"),
        ("variant", "trip", "u.variant_id = r.id"),
        ("timetable", "trip", "u.timetable_id = r.id"),
    ];
    let mut problems = Vec::new();
    for (retired, user, joined) in uses {
        let (retired_table, user_table) = (table(retired), table(user));
        let rows: Vec<(String, String)> = sqlx::query_as(&format!(
            "SELECT DISTINCT r.id, u.id FROM {retired_table} r, {user_table} u
             WHERE r.origin = 'snapshot' AND r.in_service AND NOT (r.id = ANY($1))
               AND u.origin = 'staff' AND u.in_service AND NOT (u.id = ANY($2))
               AND {joined}
             ORDER BY 1, 2"
        ))
        .bind(present(retired))
        .bind(present(user))
        .fetch_all(&mut **tx)
        .await?;
        for (retired_id, user_id) in rows {
            problems.push(Problem {
                failed: format!(
                    "The snapshot retires {retired} {retired_id}, which the in-service {user} {user_id} created by staff uses."
                ),
                why: "Nothing in service may depend on a retired item, and staff items stay when a snapshot is loaded (005 NED-004, NED-009).".to_owned(),
                how_to_fix: format!(
                    "Keep {retired} {retired_id} in the snapshot, or retire or change {user} {user_id} through the network editing routes, then load the snapshot again."
                ),
            });
        }
    }
    let (mut id, mut line, mut day_type, mut kind) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for table in &snapshot.timetables {
        id.push(table.id.clone());
        line.push(table.line_id.clone());
        day_type.push(table.day_type.clone());
        kind.push(table.kind.clone());
    }
    let taken: Vec<(String, String, String, String, String)> = sqlx::query_as(
        "SELECT n.id, t.id, n.line_id, n.day_type, n.kind
         FROM UNNEST($1::text[], $2::text[], $3::text[], $4::text[]) AS n (id, line_id, day_type, kind)
         JOIN timetables t ON t.line_id = n.line_id AND t.day_type = n.day_type
                          AND t.kind = n.kind AND t.in_service AND t.origin = 'staff'
                          AND t.id <> n.id AND NOT (t.id = ANY($1))
         ORDER BY 1",
    )
    .bind(&id)
    .bind(&line)
    .bind(&day_type)
    .bind(&kind)
    .fetch_all(&mut **tx)
    .await?;
    for (snapshot_table, staff_table, line, day_type, kind) in taken {
        problems.push(Problem {
            failed: format!(
                "The snapshot puts timetable {snapshot_table} in service for line {line}, {day_type}, {kind}, which the in-service timetable {staff_table} created by staff now covers."
            ),
            why: "A line has one timetable in service for each day type and kind (005 R12).".to_owned(),
            how_to_fix: format!(
                "Retire timetable {staff_table} and its trips through the network editing routes, or leave {snapshot_table} out of the snapshot, then load it again."
            ),
        });
    }
    Ok(problems)
}

/// Repeats `attempt` after each database error. A refused snapshot is not retried, because the
/// same file would be refused again (R19).
pub async fn retry_load<F, Fut>(status: &NetworkStatus, delay: Duration, mut attempt: F)
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<LoadOutcome, LoadError>>,
{
    loop {
        match attempt().await {
            Ok(outcome) => {
                tracing::info!(?outcome, "network snapshot ready");
                status.set(Ok(()));
                return;
            }
            Err(LoadError::Refused(problems)) => {
                for problem in &problems {
                    tracing::error!("network snapshot refused. {problem}");
                }
                let summary = problems
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(" | ");
                status.set(Err(format!("network snapshot refused: {summary}")));
                return;
            }
            Err(LoadError::Database(error)) => {
                tracing::warn!(%error, "network snapshot load failed; retrying");
                tokio::time::sleep(delay).await;
            }
        }
    }
}

/// Loads the embedded snapshot, retrying while the data store is unreachable (R1, R8, R19).
pub async fn run_with_retry(db: PgPool, status: std::sync::Arc<NetworkStatus>) {
    retry_load(&status, Duration::from_secs(3), || {
        load(&db, super::EMBEDDED)
    })
    .await;
}
