//! Loads a snapshot in one transaction (NET-025, R8, R19).

use std::{future::Future, time::Duration};

use chrono::Utc;
use sqlx::{PgPool, Postgres, Transaction};

use super::{
    NetworkStatus,
    snapshot::{self, Snapshot},
    validate::{Problem, validate},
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
    write_sources(&mut tx, &snapshot).await?;
    write_network(&mut tx, &snapshot).await?;
    write_timetables(&mut tx, &snapshot).await?;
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
    for line in &snapshot.lines {
        sqlx::query(
            "INSERT INTO lines (id, code, name, color) VALUES ($1, $2, $3, $4)
             ON CONFLICT (id) DO UPDATE SET
                 code = EXCLUDED.code, name = EXCLUDED.name, color = EXCLUDED.color",
        )
        .bind(&line.id)
        .bind(&line.code)
        .bind(&line.name)
        .bind(&line.color)
        .execute(&mut **tx)
        .await?;
    }
    for stop in &snapshot.stops {
        sqlx::query(
            "INSERT INTO stops (id, name, lat, lon) VALUES ($1, $2, $3, $4)
             ON CONFLICT (id) DO UPDATE SET
                 name = EXCLUDED.name, lat = EXCLUDED.lat, lon = EXCLUDED.lon",
        )
        .bind(&stop.id)
        .bind(&stop.name)
        .bind(stop.lat)
        .bind(stop.lon)
        .execute(&mut **tx)
        .await?;
    }
    sqlx::query("UPDATE stops SET in_service = (id = ANY($1))")
        .bind(ids(snapshot.stops.iter().map(|s| &s.id)))
        .execute(&mut **tx)
        .await?;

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
                 shape = EXCLUDED.shape",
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
    sqlx::query("UPDATE route_variants SET in_service = (id = ANY($1))")
        .bind(&variant_ids)
        .execute(&mut **tx)
        .await?;
    sqlx::query("DELETE FROM variant_stops WHERE variant_id = ANY($1)")
        .bind(&variant_ids)
        .execute(&mut **tx)
        .await?;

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
    for table in &snapshot.timetables {
        sqlx::query(
            "INSERT INTO timetables (id, line_id, day_type, kind, valid_from, source_record_id)
             VALUES ($1, $2, $3, $4, $5, $6)
             ON CONFLICT (id) DO UPDATE SET
                 line_id = EXCLUDED.line_id, day_type = EXCLUDED.day_type, kind = EXCLUDED.kind,
                 valid_from = EXCLUDED.valid_from, source_record_id = EXCLUDED.source_record_id",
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
             source_ref = EXCLUDED.source_ref",
    )
    .bind(&trip_ids)
    .bind(tables)
    .bind(trip_variants)
    .bind(refs)
    .execute(&mut **tx)
    .await?;
    sqlx::query("UPDATE planned_trips SET in_service = (id = ANY($1))")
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
    Ok(())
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
