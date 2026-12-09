//! Rows, locks, history and net publishing of disruptions (feature 005; research R2 to R5, R7,
//! R9, R10). Every change commits with its cursor, history row and outbox row (DIS-006).

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, SecondsFormat, Utc};
use chrono_tz::Europe::Lisbon;
use contracts::{
    Envelope,
    auth::DisruptionValues,
    core_events::DisruptionChanged,
    disruptions::{
        AUTOMATIC_DESCRIPTION, CloseCause, Disruption, DisruptionKind, DisruptionOrigin,
        DisruptionScope, DisruptionSource, DisruptionStatus, Processing,
    },
};
use platform::BoxError;
use sqlx::{PgConnection, PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

use super::{
    Config,
    rules::{self, Automatic, Blocks, Change, Entry},
};
use crate::{live::store::delay_log_after, outbox};

// ---------------------------------------------------------------------------------------------
// Column values

pub fn status_str(status: DisruptionStatus) -> &'static str {
    match status {
        DisruptionStatus::Active => "active",
        DisruptionStatus::Closed => "closed",
        DisruptionStatus::Dismissed => "dismissed",
    }
}

fn parse_status(text: &str) -> Result<DisruptionStatus, sqlx::Error> {
    match text {
        "active" => Ok(DisruptionStatus::Active),
        "closed" => Ok(DisruptionStatus::Closed),
        "dismissed" => Ok(DisruptionStatus::Dismissed),
        other => Err(decode(format!("unknown disruption status {other:?}"))),
    }
}

pub fn kind_str(kind: DisruptionKind) -> &'static str {
    match kind {
        DisruptionKind::Delay => "delay",
        DisruptionKind::Cancellation => "cancellation",
        DisruptionKind::Diversion => "diversion",
        DisruptionKind::Other => "other",
    }
}

fn parse_kind(text: &str) -> Result<DisruptionKind, sqlx::Error> {
    match text {
        "delay" => Ok(DisruptionKind::Delay),
        "cancellation" => Ok(DisruptionKind::Cancellation),
        "diversion" => Ok(DisruptionKind::Diversion),
        "other" => Ok(DisruptionKind::Other),
        other => Err(decode(format!("unknown disruption kind {other:?}"))),
    }
}

fn parse_source(text: &str) -> Result<DisruptionSource, sqlx::Error> {
    match text {
        "telemetry" => Ok(DisruptionSource::Telemetry),
        "operator" => Ok(DisruptionSource::Operator),
        other => Err(decode(format!("unknown disruption source {other:?}"))),
    }
}

fn parse_origin(text: &str) -> Result<DisruptionOrigin, sqlx::Error> {
    match text {
        "automatic" => Ok(DisruptionOrigin::Automatic),
        "operator" => Ok(DisruptionOrigin::Operator),
        other => Err(decode(format!("unknown disruption origin {other:?}"))),
    }
}

pub fn close_cause_str(cause: CloseCause) -> &'static str {
    match cause {
        CloseCause::HoldEnd => "hold_end",
        CloseCause::LastStop => "last_stop",
        CloseCause::Operator => "operator",
        CloseCause::PeriodEnd => "period_end",
        CloseCause::ReplacedBy => "replaced_by",
    }
}

fn parse_close_cause(text: &str) -> Result<CloseCause, sqlx::Error> {
    match text {
        "hold_end" => Ok(CloseCause::HoldEnd),
        "last_stop" => Ok(CloseCause::LastStop),
        "operator" => Ok(CloseCause::Operator),
        "period_end" => Ok(CloseCause::PeriodEnd),
        "replaced_by" => Ok(CloseCause::ReplacedBy),
        other => Err(decode(format!("unknown close cause {other:?}"))),
    }
}

/// A scope as its `disruption_scopes` columns.
pub fn scope_parts(scope: &DisruptionScope) -> (&'static str, &str) {
    match scope {
        DisruptionScope::Line(id) => ("line", id),
        DisruptionScope::Stop(id) => ("stop", id),
        DisruptionScope::Trip(id) => ("trip", id),
    }
}

fn scope_from(kind: &str, id: String) -> Result<DisruptionScope, sqlx::Error> {
    match kind {
        "line" => Ok(DisruptionScope::Line(id)),
        "stop" => Ok(DisruptionScope::Stop(id)),
        "trip" => Ok(DisruptionScope::Trip(id)),
        other => Err(decode(format!("unknown scope kind {other:?}"))),
    }
}

fn decode(message: String) -> sqlx::Error {
    sqlx::Error::Decode(message.into())
}

/// RFC 3339 in Europe/Lisbon time, `Z` for a zero offset (NFR-11, as the 001 answers).
pub fn local(at: DateTime<Utc>) -> String {
    at.with_timezone(&Lisbon)
        .to_rfc3339_opts(SecondsFormat::Secs, true)
}

// ---------------------------------------------------------------------------------------------
// One disruption row

/// A stored disruption with its scopes, as the publisher and the views read it.
#[derive(Debug, Clone, PartialEq)]
pub struct Stored {
    pub id: Uuid,
    pub origin: DisruptionOrigin,
    pub source: DisruptionSource,
    pub operator_controlled: bool,
    pub kind: DisruptionKind,
    pub status: DisruptionStatus,
    pub starts_at: DateTime<Utc>,
    pub ends_at: Option<DateTime<Utc>>,
    pub description: String,
    pub dated_trip_id: Option<String>,
    pub delay_seconds: Option<i32>,
    pub close_pending_since: Option<DateTime<Utc>>,
    pub close_cause: Option<CloseCause>,
    pub replaced_by: Option<Uuid>,
    pub version: i32,
    pub published_status: Option<DisruptionStatus>,
    pub published_starts_at: Option<DateTime<Utc>>,
    pub published_ends_at: Option<DateTime<Utc>>,
    pub published_scopes: Option<serde_json::Value>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub scopes: Vec<DisruptionScope>,
}

const COLUMNS: &str = "id, origin, source, operator_controlled, kind, status, starts_at, ends_at,
    description, dated_trip_id, delay_seconds, close_pending_since, close_cause, replaced_by,
    version, published_status, published_starts_at, published_ends_at, published_scopes,
    created_at, updated_at";

fn stored_from(row: &sqlx::postgres::PgRow) -> Result<Stored, sqlx::Error> {
    Ok(Stored {
        id: row.try_get("id")?,
        origin: parse_origin(row.try_get("origin")?)?,
        source: parse_source(row.try_get("source")?)?,
        operator_controlled: row.try_get("operator_controlled")?,
        kind: parse_kind(row.try_get("kind")?)?,
        status: parse_status(row.try_get("status")?)?,
        starts_at: row.try_get("starts_at")?,
        ends_at: row.try_get("ends_at")?,
        description: row.try_get("description")?,
        dated_trip_id: row.try_get("dated_trip_id")?,
        delay_seconds: row.try_get("delay_seconds")?,
        close_pending_since: row.try_get("close_pending_since")?,
        close_cause: row
            .try_get::<Option<&str>, _>("close_cause")?
            .map(parse_close_cause)
            .transpose()?,
        replaced_by: row.try_get("replaced_by")?,
        version: row.try_get("version")?,
        published_status: row
            .try_get::<Option<&str>, _>("published_status")?
            .map(parse_status)
            .transpose()?,
        published_starts_at: row.try_get("published_starts_at")?,
        published_ends_at: row.try_get("published_ends_at")?,
        published_scopes: row.try_get("published_scopes")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
        scopes: Vec::new(),
    })
}

async fn scopes_of(conn: &mut PgConnection, id: Uuid) -> Result<Vec<DisruptionScope>, sqlx::Error> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT kind, target_id FROM disruption_scopes WHERE disruption_id = $1
         ORDER BY kind, target_id",
    )
    .bind(id)
    .fetch_all(conn)
    .await?;
    rows.into_iter()
        .map(|(kind, id)| scope_from(&kind, id))
        .collect()
}

/// Reads one disruption, locking it when `lock` is set.
pub async fn read(
    conn: &mut PgConnection,
    id: Uuid,
    lock: bool,
) -> Result<Option<Stored>, sqlx::Error> {
    let sql = format!(
        "SELECT {COLUMNS} FROM disruptions WHERE id = $1{}",
        if lock { " FOR UPDATE" } else { "" }
    );
    let Some(row) = sqlx::query(&sql)
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
    else {
        return Ok(None);
    };
    let mut stored = stored_from(&row)?;
    stored.scopes = scopes_of(conn, id).await?;
    Ok(Some(stored))
}

impl Stored {
    pub fn values(&self) -> DisruptionValues {
        DisruptionValues {
            kind: self.kind,
            status: self.status,
            scopes: self.scopes.clone(),
            starts_at: self.starts_at,
            ends_at: self.ends_at,
            description: self.description.clone(),
        }
    }

    /// The passenger body (no delay figure, DIS-020).
    pub fn passenger(&self) -> Disruption {
        Disruption {
            id: self.id,
            kind: self.kind,
            status: self.status,
            origin: self.origin,
            source: self.source,
            scopes: self.scopes.clone(),
            description: self.description.clone(),
            starts_at: self.starts_at,
            starts_local: local(self.starts_at),
            ends_at: self.ends_at,
            ends_local: self.ends_at.map(local),
            dated_trip_id: self.dated_trip_id.clone(),
        }
    }

    fn event(&self) -> DisruptionChanged {
        // A staff edit can remove the trip scope while the row still retains its origin instance.
        let dated_trip_id = self.dated_trip_id.as_ref().filter(|dated| {
            dated.rsplit_once('@').is_some_and(|(planned, _)| {
                self.scopes
                    .iter()
                    .any(|scope| matches!(scope, DisruptionScope::Trip(id) if id == planned))
            })
        });
        DisruptionChanged {
            disruption_id: self.id,
            dated_trip_id: dated_trip_id.cloned(),
            scopes: self.scopes.clone(),
            kind: self.kind,
            status: self.status,
            source: self.source,
            // Rounded up, for every disruption of origin automatic, taken over or not (R7).
            delay_minutes: match self.origin {
                DisruptionOrigin::Automatic => self
                    .delay_seconds
                    .map(|seconds| u32::try_from(seconds.max(0)).unwrap_or(0).div_ceil(60)),
                DisruptionOrigin::Operator => None,
            },
            description: self.description.clone(),
            starts_at: Some(self.starts_at),
            ends_at: self.ends_at,
        }
    }
}

/// Appends one history row (DIS-021, DIS-023).
#[allow(clippy::too_many_arguments)]
pub async fn record_change(
    conn: &mut PgConnection,
    disruption: Uuid,
    occurred_at: DateTime<Utc>,
    cause: &str,
    actor: Option<Uuid>,
    feed_seq: Option<i64>,
    before: Option<&DisruptionValues>,
    after: Option<&DisruptionValues>,
    published: bool,
) -> Result<(), BoxError> {
    let json = |values: Option<&DisruptionValues>| -> Result<Option<String>, serde_json::Error> {
        values.map(serde_json::to_string).transpose()
    };
    sqlx::query(
        "INSERT INTO disruption_changes
             (disruption_id, occurred_at, cause, actor_id, feed_seq, before, after, published)
         VALUES ($1, $2, $3, $4, $5, ($6::text)::jsonb, ($7::text)::jsonb, $8)",
    )
    .bind(disruption)
    .bind(occurred_at)
    .bind(cause)
    .bind(actor)
    .bind(feed_seq)
    .bind(json(before)?)
    .bind(json(after)?)
    .bind(published)
    .execute(conn)
    .await?;
    Ok(())
}

/// Enqueues `DisruptionChanged` for the locked disruption `id` if what passengers were last told
/// differs from its stored state (net publishing, DIS-007, DIS-015). An automatic disruption that
/// was never published is published only once it is active with no close pending, and its close
/// or dismissal is never published (research R3, R5). Returns whether an event was enqueued.
pub async fn publish_if_changed(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
) -> Result<bool, BoxError> {
    publish(tx, id, false).await
}

/// [`publish_if_changed`], or always when `staff_edit` is set: an applied operator edit or
/// extension is published even when only its kind or description changed (DIS-015).
pub async fn publish(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    staff_edit: bool,
) -> Result<bool, BoxError> {
    let Some(stored) = read(tx, id, false).await? else {
        return Ok(false);
    };
    let scopes = serde_json::to_value(&stored.scopes)?;
    let publish = staff_edit
        || match stored.published_status {
            None => match stored.origin {
                DisruptionOrigin::Automatic => {
                    stored.status == DisruptionStatus::Active
                        && stored.close_pending_since.is_none()
                }
                DisruptionOrigin::Operator => true,
            },
            Some(published) => {
                published != stored.status
                    || stored.published_starts_at != Some(stored.starts_at)
                    || stored.published_ends_at != stored.ends_at
                    || stored.published_scopes.as_ref() != Some(&scopes)
            }
        };
    if !publish {
        return Ok(false);
    }
    outbox::enqueue_now(tx, &Envelope::new(stored.event())).await?;
    sqlx::query(
        "UPDATE disruptions SET published_status = $2, published_starts_at = $3,
             published_ends_at = $4, published_scopes = $5
         WHERE id = $1",
    )
    .bind(id)
    .bind(status_str(stored.status))
    .bind(stored.starts_at)
    .bind(stored.ends_at)
    .bind(scopes)
    .execute(&mut **tx)
    .await?;
    Ok(true)
}

// ---------------------------------------------------------------------------------------------
// The delay feed (research R2, R3)

/// What one trip's transaction did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Applied {
    /// Another process holds the trip's cursor; nothing was done.
    pub skipped: bool,
    pub entries: usize,
    pub published: bool,
}

const READ_BATCH: i64 = 500;

/// Applies every unread feed entry of `dated_trip_id` in one transaction: cursor, disruption,
/// history, outbox row and the conditional clear of its pending mark commit together.
pub async fn apply_trip(
    db: &PgPool,
    dated_trip_id: &str,
    config: &Config,
) -> Result<Applied, BoxError> {
    let mut tx = db.begin().await?;
    sqlx::query(
        "INSERT INTO disruption_feed_cursors (dated_trip_id, last_seq) VALUES ($1, 0)
         ON CONFLICT (dated_trip_id) DO NOTHING",
    )
    .bind(dated_trip_id)
    .execute(&mut *tx)
    .await?;
    let cursor: Option<(i64, Option<i32>)> = sqlx::query_as(
        "SELECT last_seq, last_delay_seconds FROM disruption_feed_cursors
         WHERE dated_trip_id = $1 FOR UPDATE SKIP LOCKED",
    )
    .bind(dated_trip_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((mut last_seq, last_delay)) = cursor else {
        tx.rollback().await?;
        return Ok(Applied {
            skipped: true,
            ..Applied::default()
        });
    };

    let mut entries = Vec::new();
    loop {
        let batch = delay_log_after(&mut tx, dated_trip_id, last_seq, READ_BATCH).await?;
        let Some(last) = batch.last() else { break };
        last_seq = last.seq;
        entries.extend(batch.into_iter().filter_map(|entry| {
            Some(Entry {
                seq: entry.seq,
                change: Change::parse(&entry.change, entry.ended_reason)?,
                delay_seconds: entry.delay_seconds,
                at: entry.created_at,
            })
        }));
    }

    let mut applied = Applied {
        entries: entries.len(),
        ..Applied::default()
    };
    let mut new_last_delay = last_delay;
    let planned: Option<String> =
        sqlx::query_scalar("SELECT planned_trip_id FROM live_trips WHERE dated_trip_id = $1")
            .bind(dated_trip_id)
            .fetch_optional(&mut *tx)
            .await?;
    if let (false, Some(planned)) = (entries.is_empty(), planned) {
        let current = latest_automatic(&mut tx, dated_trip_id).await?;
        let blocks = blocks(&mut tx, dated_trip_id, &planned).await?;
        let hold = chrono::Duration::from_std(config.close_hold)?;
        let before = current
            .as_ref()
            .map(|stored| (stored.clone(), automatic_of(stored)));
        let outcome = rules::apply(
            last_delay,
            before.as_ref().map(|(_, automatic)| automatic.clone()),
            &blocks,
            &entries,
            hold,
        );
        new_last_delay = outcome.last_delay;
        let last_entry = entries.last().map(|entry| entry.seq);
        if let Some(after) = outcome.current {
            let id = if outcome.created {
                Some(insert_automatic(&mut tx, dated_trip_id, &planned, &after).await?)
            } else if let Some((stored, automatic)) = before.as_ref().filter(|(_, a)| *a != after) {
                update_automatic(&mut tx, stored, automatic, &after).await?;
                Some(stored.id)
            } else {
                None
            };
            if let Some(id) = id {
                applied.published = publish_if_changed(&mut tx, id).await?;
                let state_changed = outcome.created
                    || before.as_ref().is_some_and(|(_, automatic)| {
                        automatic.status != after.status
                            || automatic.starts_at != after.starts_at
                            || automatic.ends_at != after.ends_at
                    });
                if state_changed {
                    let now_stored = read(&mut tx, id, false).await?.expect("just written");
                    record_change(
                        &mut tx,
                        id,
                        entries.last().map_or_else(Utc::now, |entry| entry.at),
                        "delay_feed",
                        None,
                        last_entry,
                        before
                            .as_ref()
                            .filter(|_| !outcome.created)
                            .map(|(stored, _)| stored.values())
                            .as_ref(),
                        Some(&now_stored.values()),
                        applied.published,
                    )
                    .await?;
                }
            }
        }
    }

    sqlx::query(
        "UPDATE disruption_feed_cursors SET last_seq = $2, last_delay_seconds = $3, updated_at = now()
         WHERE dated_trip_id = $1",
    )
    .bind(dated_trip_id)
    .bind(last_seq)
    .bind(new_last_delay)
    .execute(&mut *tx)
    .await?;
    if applied.entries > 0 {
        sqlx::query("UPDATE disruption_processing SET last_entry_at = now()")
            .execute(&mut *tx)
            .await?;
    }
    clear_mark(&mut tx, dated_trip_id, last_seq).await?;
    tx.commit().await?;
    Ok(applied)
}

/// The last statement of a trip's transaction: removes its pending mark if nothing newer than
/// `cursor` committed meanwhile. Under READ COMMITTED the `DELETE` waits for a concurrent 004
/// insert and rechecks `latest_seq` on its committed row, so a newer entry keeps the mark; its
/// `first_pending_at` then moves to that entry (research R2).
async fn clear_mark(
    tx: &mut Transaction<'_, Postgres>,
    dated_trip_id: &str,
    cursor: i64,
) -> Result<(), sqlx::Error> {
    let deleted = sqlx::query(
        "DELETE FROM disruption_feed_pending WHERE dated_trip_id = $1 AND latest_seq <= $2",
    )
    .bind(dated_trip_id)
    .bind(cursor)
    .execute(&mut **tx)
    .await?;
    if deleted.rows_affected() == 0 {
        sqlx::query(
            "UPDATE disruption_feed_pending p
             SET first_pending_at = coalesce(
                 (SELECT min(created_at) FROM trip_delay_log l
                  WHERE l.dated_trip_id = p.dated_trip_id AND l.seq > $2),
                 p.first_pending_at)
             WHERE p.dated_trip_id = $1",
        )
        .bind(dated_trip_id)
        .bind(cursor)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

/// The latest automatic disruption of a dated trip, locked.
async fn latest_automatic(
    tx: &mut Transaction<'_, Postgres>,
    dated_trip_id: &str,
) -> Result<Option<Stored>, sqlx::Error> {
    let id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM disruptions WHERE origin = 'automatic' AND dated_trip_id = $1
         ORDER BY created_at DESC, id DESC LIMIT 1 FOR UPDATE",
    )
    .bind(dated_trip_id)
    .fetch_optional(&mut **tx)
    .await?;
    match id {
        Some(id) => read(tx, id, false).await,
        None => Ok(None),
    }
}

fn automatic_of(stored: &Stored) -> Automatic {
    Automatic {
        id: Some(stored.id),
        status: stored.status,
        operator_controlled: stored.operator_controlled,
        starts_at: stored.starts_at,
        ends_at: stored.ends_at,
        close_pending_since: stored.close_pending_since,
        close_cause: stored.close_cause,
        delay_seconds: stored.delay_seconds,
    }
}

async fn blocks(
    tx: &mut Transaction<'_, Postgres>,
    dated_trip_id: &str,
    planned_trip_id: &str,
) -> Result<Blocks, sqlx::Error> {
    let dismissed: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM disruptions
         WHERE origin = 'automatic' AND dated_trip_id = $1 AND status = 'dismissed')",
    )
    .bind(dated_trip_id)
    .fetch_one(&mut **tx)
    .await?;
    let operator_periods: Vec<(DateTime<Utc>, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT d.starts_at, d.ends_at FROM disruptions d
         JOIN disruption_scopes s ON s.disruption_id = d.id
         WHERE d.origin = 'operator' AND d.status = 'active'
           AND d.kind IN ('cancellation', 'delay')
           AND s.kind = 'trip' AND s.target_id = $1",
    )
    .bind(planned_trip_id)
    .fetch_all(&mut **tx)
    .await?;
    Ok(Blocks {
        dismissed,
        operator_periods,
    })
}

async fn insert_automatic(
    tx: &mut Transaction<'_, Postgres>,
    dated_trip_id: &str,
    planned_trip_id: &str,
    automatic: &Automatic,
) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO disruptions
             (id, origin, source, kind, status, starts_at, ends_at, description, dated_trip_id,
              delay_seconds, close_pending_since, close_cause)
         VALUES ($1, 'automatic', 'telemetry', 'delay', $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(id)
    .bind(status_str(automatic.status))
    .bind(automatic.starts_at)
    .bind(automatic.ends_at)
    .bind(AUTOMATIC_DESCRIPTION)
    .bind(dated_trip_id)
    .bind(automatic.delay_seconds)
    .bind(automatic.close_pending_since)
    .bind(automatic.close_cause.map(close_cause_str))
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "INSERT INTO disruption_scopes (disruption_id, kind, target_id) VALUES ($1, 'trip', $2)",
    )
    .bind(id)
    .bind(planned_trip_id)
    .execute(&mut **tx)
    .await?;
    Ok(id)
}

/// Writes the rules' result over the stored row. `version` changes only with the status or the
/// period, never for a change of only the delay or the hold (research R5, DIS-011).
async fn update_automatic(
    tx: &mut Transaction<'_, Postgres>,
    stored: &Stored,
    before: &Automatic,
    after: &Automatic,
) -> Result<(), sqlx::Error> {
    let bump = before.status != after.status
        || before.starts_at != after.starts_at
        || before.ends_at != after.ends_at;
    sqlx::query(
        "UPDATE disruptions SET status = $2, starts_at = $3, ends_at = $4, delay_seconds = $5,
             close_pending_since = $6, close_cause = $7, version = version + $8, updated_at = now()
         WHERE id = $1",
    )
    .bind(stored.id)
    .bind(status_str(after.status))
    .bind(after.starts_at)
    .bind(after.ends_at)
    .bind(after.delay_seconds)
    .bind(after.close_pending_since)
    .bind(after.close_cause.map(close_cause_str))
    .bind(i32::from(bump))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The hold timer (research R3, R4)

/// Closes automatic disruptions whose hold has passed on the database clock, one transaction
/// each. A trip with unread feed entries recorded within the hold is skipped, so a backlog that
/// would cancel the close is applied first. Returns how many were closed.
pub async fn close_expired_holds(db: &PgPool, config: &Config) -> Result<usize, BoxError> {
    let hold_seconds = i64::try_from(config.close_hold.as_secs())?;
    let mut closed = 0;
    loop {
        let mut tx = db.begin().await?;
        let due: Option<(Uuid, DateTime<Utc>)> = sqlx::query_as(
            "SELECT d.id, d.close_pending_since + make_interval(secs => $1)
             FROM disruptions d
             WHERE d.origin = 'automatic' AND d.status = 'active' AND NOT d.operator_controlled
               AND d.close_pending_since <= now() - make_interval(secs => $1)
               AND NOT EXISTS (
                   SELECT 1 FROM disruption_feed_pending p
                   WHERE p.dated_trip_id = d.dated_trip_id
                     AND p.first_pending_at < d.close_pending_since + make_interval(secs => $1))
             ORDER BY d.close_pending_since
             LIMIT 1
             FOR UPDATE OF d SKIP LOCKED",
        )
        .bind(hold_seconds as f64)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((id, end)) = due else {
            tx.rollback().await?;
            return Ok(closed);
        };
        let before = read(&mut tx, id, false).await?.expect("locked above");
        sqlx::query(
            "UPDATE disruptions SET status = 'closed', close_cause = 'hold_end',
                 close_pending_since = NULL, ends_at = greatest($2, starts_at),
                 version = version + 1, updated_at = now()
             WHERE id = $1",
        )
        .bind(id)
        .bind(end)
        .execute(&mut *tx)
        .await?;
        let published = publish_if_changed(&mut tx, id).await?;
        let after = read(&mut tx, id, false).await?.expect("just updated");
        record_change(
            &mut tx,
            id,
            end,
            "hold_end",
            None,
            None,
            Some(&before.values()),
            Some(&after.values()),
            published,
        )
        .await?;
        tx.commit().await?;
        closed += 1;
    }
}

// ---------------------------------------------------------------------------------------------
// Processing status (DIS-027, research R10)

/// Records the end of a worker pass.
pub async fn mark_pass(db: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE disruption_processing SET last_pass_at = now()")
        .execute(db)
        .await?;
    Ok(())
}

/// Whether automatic processing is behind or stopped, and the times staff see.
pub async fn processing(
    conn: &mut PgConnection,
    config: &Config,
) -> Result<Processing, sqlx::Error> {
    let threshold = config.lag_threshold.as_secs_f64();
    let row = sqlx::query(
        "SELECT p.last_pass_at, p.last_entry_at,
                (SELECT min(first_pending_at) FROM disruption_feed_pending) AS oldest_pending_at,
                (p.last_pass_at IS NULL
                 OR now() - p.last_pass_at > make_interval(secs => $1)
                 OR coalesce(now() - (SELECT min(first_pending_at) FROM disruption_feed_pending)
                             > make_interval(secs => $1), false)) AS behind
         FROM disruption_processing p",
    )
    .bind(threshold)
    .fetch_one(conn)
    .await?;
    Ok(Processing {
        may_be_out_of_date: row.try_get("behind")?,
        last_pass_at: row.try_get("last_pass_at")?,
        last_entry_at: row.try_get("last_entry_at")?,
        oldest_pending_at: row.try_get("oldest_pending_at")?,
    })
}

// ---------------------------------------------------------------------------------------------
// The passenger list (DIS-019, research R9)

/// The filter of the passenger list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Filter {
    Line(String),
    Stop(String),
    Trip(String),
}

/// The page position: the `(starts_at, id)` of the last item already returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cursor {
    pub starts_at: DateTime<Utc>,
    pub id: Uuid,
}

pub fn encode_cursor(cursor: &Cursor) -> String {
    URL_SAFE_NO_PAD.encode(format!(
        "{}|{}",
        cursor
            .starts_at
            .to_rfc3339_opts(SecondsFormat::Micros, true),
        cursor.id
    ))
}

pub fn decode_cursor(text: &str) -> Option<Cursor> {
    let bytes = URL_SAFE_NO_PAD.decode(text).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    let (at, id) = text.split_once('|')?;
    Some(Cursor {
        starts_at: at.parse().ok()?,
        id: id.parse().ok()?,
    })
}

/// The filter's scopes widened over the in-service network of the active timetable, or `None`
/// when the line, stop or trip does not exist or is out of service.
async fn widened(
    conn: &mut PgConnection,
    filter: &Filter,
    timetable_kind: &str,
) -> Result<Option<Vec<(String, String)>>, sqlx::Error> {
    let (own, id, exists_sql, related_sql) = match filter {
        Filter::Line(id) => (
            "line",
            id,
            "SELECT EXISTS (SELECT 1 FROM lines WHERE id = $1 AND in_service AND $2 <> '')",
            "SELECT DISTINCT 'stop', vs.stop_id FROM route_variants v
                 JOIN variant_stops vs ON vs.variant_id = v.id
                 WHERE v.line_id = $1 AND v.in_service
             UNION
             SELECT DISTINCT 'trip', t.id FROM planned_trips t
                 JOIN route_variants v ON v.id = t.variant_id
                 JOIN timetables tt ON tt.id = t.timetable_id
                 WHERE v.line_id = $1 AND t.in_service AND tt.kind = $2",
        ),
        Filter::Stop(id) => (
            "stop",
            id,
            "SELECT EXISTS (SELECT 1 FROM stops WHERE id = $1 AND in_service AND $2 <> '')",
            "SELECT DISTINCT 'line', v.line_id FROM route_variants v
                 JOIN variant_stops vs ON vs.variant_id = v.id
                 WHERE vs.stop_id = $1 AND v.in_service
             UNION
             SELECT DISTINCT 'trip', t.id FROM planned_trips t
                 JOIN stop_times st ON st.planned_trip_id = t.id
                 JOIN timetables tt ON tt.id = t.timetable_id
                 WHERE st.stop_id = $1 AND t.in_service AND tt.kind = $2",
        ),
        Filter::Trip(id) => (
            "trip",
            id,
            "SELECT EXISTS (SELECT 1 FROM planned_trips t
                 JOIN timetables tt ON tt.id = t.timetable_id
                 WHERE t.id = $1 AND t.in_service AND tt.kind = $2)",
            "SELECT DISTINCT 'line', v.line_id FROM planned_trips t
                 JOIN route_variants v ON v.id = t.variant_id
                 JOIN timetables tt ON tt.id = t.timetable_id
                 WHERE t.id = $1 AND tt.kind = $2
             UNION
             SELECT DISTINCT 'stop', st.stop_id FROM stop_times st
                 JOIN planned_trips t ON t.id = st.planned_trip_id
                 JOIN timetables tt ON tt.id = t.timetable_id
                 WHERE st.planned_trip_id = $1 AND tt.kind = $2",
        ),
    };
    // Every query takes the id and the active timetable kind as $1 and $2, so they bind alike.
    let exists: bool = sqlx::query_scalar(exists_sql)
        .bind(id)
        .bind(timetable_kind)
        .fetch_one(&mut *conn)
        .await?;
    if !exists {
        return Ok(None);
    }
    let mut scopes: Vec<(String, String)> = sqlx::query_as(related_sql)
        .bind(id)
        .bind(timetable_kind)
        .fetch_all(&mut *conn)
        .await?;
    scopes.push((own.to_owned(), id.clone()));
    Ok(Some(scopes))
}

/// The page of the passenger list, or `None` when the filter names an unknown or retired item.
/// Active disruptions whose period has not ended, upcoming ones included, newest `starts_at`
/// first, each once; automatic disruptions only once published (DIS-019).
pub async fn passenger_page(
    db: &PgPool,
    filter: Option<&Filter>,
    cursor: Option<&Cursor>,
    limit: u32,
    timetable_kind: &str,
) -> Result<Option<(Vec<Stored>, Option<Cursor>)>, sqlx::Error> {
    let mut tx = db.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let scopes = match filter {
        Some(filter) => match widened(&mut tx, filter, timetable_kind).await? {
            Some(scopes) => Some(scopes),
            None => return Ok(None),
        },
        None => None,
    };
    let (kinds, ids): (Vec<String>, Vec<String>) =
        scopes.clone().unwrap_or_default().into_iter().unzip();
    let sql = format!(
        "SELECT {COLUMNS} FROM disruptions d
         WHERE d.status = 'active' AND (d.ends_at IS NULL OR d.ends_at > now())
           AND NOT (d.origin = 'automatic' AND d.published_status IS NULL)
           AND ($1 = false OR EXISTS (
               SELECT 1 FROM disruption_scopes s
               JOIN unnest($2::text[], $3::text[]) AS f(kind, target_id)
                 ON f.kind = s.kind AND f.target_id = s.target_id
               WHERE s.disruption_id = d.id))
           AND ($4::timestamptz IS NULL OR (d.starts_at, d.id) < ($4, $5))
         ORDER BY d.starts_at DESC, d.id DESC
         LIMIT $6"
    );
    let rows = sqlx::query(&sql)
        .bind(scopes.is_some())
        .bind(&kinds)
        .bind(&ids)
        .bind(cursor.map(|c| c.starts_at))
        .bind(cursor.map(|c| c.id))
        .bind(i64::from(limit) + 1)
        .fetch_all(&mut *tx)
        .await?;
    let mut items = Vec::with_capacity(rows.len());
    for row in &rows {
        let mut stored = stored_from(row)?;
        stored.scopes = scopes_of(&mut tx, stored.id).await?;
        items.push(stored);
    }
    tx.commit().await?;
    let next = (items.len() > limit as usize).then(|| {
        items.truncate(limit as usize);
        let last = items.last().expect("limit is at least 1");
        Cursor {
            starts_at: last.starts_at,
            id: last.id,
        }
    });
    Ok(Some((items, next)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cursor_round_trips_and_garbage_is_refused() {
        let cursor = Cursor {
            starts_at: "2026-12-01T08:21:40.123456Z".parse().unwrap(),
            id: Uuid::from_u128(5),
        };
        assert_eq!(decode_cursor(&encode_cursor(&cursor)), Some(cursor));
        assert_eq!(decode_cursor("not-a-cursor"), None);
        assert_eq!(decode_cursor(&URL_SAFE_NO_PAD.encode("x|y")), None);
    }

    #[test]
    fn local_time_is_lisbon_with_z_in_winter_and_plus_one_in_summer() {
        assert_eq!(
            local("2026-12-01T08:00:00Z".parse().unwrap()),
            "2026-12-01T08:00:00Z"
        );
        assert_eq!(
            local("2026-07-01T08:00:00Z".parse().unwrap()),
            "2026-07-01T09:00:00+01:00"
        );
    }
}
