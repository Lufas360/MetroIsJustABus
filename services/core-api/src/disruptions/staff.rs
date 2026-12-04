//! Staff changes to disruptions and the period timers (feature 005 US3; DIS-008 to DIS-014,
//! DIS-021, DIS-026, DIS-028; research R4 to R6). Every change commits with its audit entry,
//! history row and outbox row. Rows are locked with `SELECT ... FOR UPDATE` before they change.

use contracts::{
    auth::{Role, SecurityEvent},
    disruptions::{
        Change, ChangeCause, DisruptionInput, DisruptionKind, DisruptionOrigin, DisruptionScope,
        DisruptionStatus, EditInput, MAX_DESCRIPTION_CHARS, MAX_SCOPE_ID_CHARS, MAX_SCOPES,
        StaffDisruption,
    },
};
use platform::BoxError;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

use super::store::{
    self, Stored, kind_str, publish_if_changed, record_change, scope_parts, status_str,
};
use crate::security_events::{SecurityEventSink, emit_event};

/// Who is acting: the operator or admin account, its role and its network address.
pub struct Actor<'a> {
    pub account: Uuid,
    pub role: Role,
    pub address: &'a str,
    pub sink: &'a dyn SecurityEventSink,
}

impl Actor<'_> {
    fn event(&self, event: SecurityEvent) -> SecurityEvent {
        event.with_address(self.address)
    }
}

#[derive(Debug)]
pub enum StaffError {
    Invalid(String),
    NotFound,
    DismissedIsFinal,
    VersionConflict(Box<Stored>),
    AutomaticAlreadyOpen(Uuid),
    IdempotencyConflict,
    Database(BoxError),
}

impl From<sqlx::Error> for StaffError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error.into())
    }
}

impl From<BoxError> for StaffError {
    fn from(error: BoxError) -> Self {
        Self::Database(error)
    }
}

impl From<serde_json::Error> for StaffError {
    fn from(error: serde_json::Error) -> Self {
        Self::Database(error.into())
    }
}

/// The result of a staff call.
pub enum Outcome {
    /// Something was written.
    Applied(Stored),
    /// Nothing was written: a repeat, or a save that changes nothing.
    Unchanged(Stored),
}

// ---------------------------------------------------------------------------------------------
// Validation (DIS-008, DIS-025)

/// The input with its times at the store's precision. PostgreSQL keeps microseconds and a request
/// may carry nanoseconds, so every check and comparison works on what will be stored: a period
/// shorter than a microsecond is refused as invalid instead of failing the database check, and a
/// save that repeats the stored times changes nothing (Luís's review of #93, 2026-12-04).
fn at_store_precision(input: &DisruptionInput) -> DisruptionInput {
    use chrono::SubsecRound;
    DisruptionInput {
        starts_at: input.starts_at.trunc_subsecs(6),
        ends_at: input.ends_at.map(|end| end.trunc_subsecs(6)),
        ..input.clone()
    }
}

fn validate(input: &DisruptionInput) -> Result<(), StaffError> {
    let invalid = |message: &str| Err(StaffError::Invalid(message.to_owned()));
    let characters = input.description.chars().count();
    if characters == 0 || characters > MAX_DESCRIPTION_CHARS {
        return invalid("description must be 1 to 500 characters");
    }
    if input
        .description
        .chars()
        .any(|c| c.is_control() && c != '\n')
    {
        return invalid("description must not contain control characters other than a newline");
    }
    if input.scopes.is_empty() || input.scopes.len() > MAX_SCOPES {
        return invalid("a disruption needs 1 to 20 scopes");
    }
    let mut seen = std::collections::HashSet::new();
    for scope in &input.scopes {
        let (_, id) = scope_parts(scope);
        if id.is_empty() || id.chars().count() > MAX_SCOPE_ID_CHARS {
            return invalid("a scope id must be 1 to 64 characters");
        }
        if !seen.insert(scope.clone()) {
            return invalid("a scope is listed twice");
        }
    }
    if input.ends_at.is_some_and(|end| end <= input.starts_at) {
        return invalid("ends_at must be after starts_at");
    }
    Ok(())
}

/// Refuses scopes that name an unknown or retired item; `keep` are scopes already on the
/// disruption, which stay valid even if their item was retired since (spec edge case).
async fn check_scopes_exist(
    conn: &mut PgConnection,
    scopes: &[DisruptionScope],
    keep: &[DisruptionScope],
) -> Result<(), StaffError> {
    for scope in scopes.iter().filter(|scope| !keep.contains(scope)) {
        let (sql, id) = match scope {
            DisruptionScope::Line(id) => (
                "SELECT EXISTS (SELECT 1 FROM lines WHERE id = $1 AND in_service)",
                id,
            ),
            DisruptionScope::Stop(id) => (
                "SELECT EXISTS (SELECT 1 FROM stops WHERE id = $1 AND in_service)",
                id,
            ),
            DisruptionScope::Trip(id) => (
                "SELECT EXISTS (SELECT 1 FROM planned_trips WHERE id = $1 AND in_service)",
                id,
            ),
        };
        let exists: bool = sqlx::query_scalar(sql)
            .bind(id)
            .fetch_one(&mut *conn)
            .await?;
        if !exists {
            let (kind, id) = scope_parts(scope);
            return Err(StaffError::Invalid(format!("no {kind} {id} in service")));
        }
    }
    Ok(())
}

fn blocks_trips(kind: DisruptionKind) -> bool {
    matches!(kind, DisruptionKind::Cancellation | DisruptionKind::Delay)
}

fn planned_trips(scopes: &[DisruptionScope]) -> Vec<String> {
    scopes
        .iter()
        .filter_map(|scope| match scope {
            DisruptionScope::Trip(id) => Some(id.clone()),
            _ => None,
        })
        .collect()
}

fn sorted(scopes: &[DisruptionScope]) -> Vec<DisruptionScope> {
    let mut scopes = scopes.to_vec();
    scopes.sort_by(|a, b| scope_parts(a).cmp(&scope_parts(b)));
    scopes
}

async fn write_scopes(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    scopes: &[DisruptionScope],
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM disruption_scopes WHERE disruption_id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await?;
    for scope in scopes {
        let (kind, target) = scope_parts(scope);
        sqlx::query(
            "INSERT INTO disruption_scopes (disruption_id, kind, target_id) VALUES ($1, $2, $3)",
        )
        .bind(id)
        .bind(kind)
        .bind(target)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

fn request_sha256(input: &DisruptionInput) -> Result<String, serde_json::Error> {
    let canonical = serde_json::to_vec(input)?;
    Ok(Sha256::digest(canonical)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

// ---------------------------------------------------------------------------------------------
// Replacement (DIS-028, research R4)

/// Closes every active automatic disruption, never taken over, of a dated trip of these planned
/// trips, running or ended and in its hold, as replaced by `operator`.
async fn replace_automatic(
    tx: &mut Transaction<'_, Postgres>,
    operator: Uuid,
    planned: &[String],
) -> Result<(), BoxError> {
    if planned.is_empty() {
        return Ok(());
    }
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT d.id FROM disruptions d
         JOIN disruption_scopes s ON s.disruption_id = d.id
         WHERE d.origin = 'automatic' AND d.status = 'active' AND NOT d.operator_controlled
           AND s.kind = 'trip' AND s.target_id = ANY($1)
         ORDER BY d.id
         FOR UPDATE OF d",
    )
    .bind(planned)
    .fetch_all(&mut **tx)
    .await?;
    for id in ids {
        let before = store::read(tx, id, false).await?.expect("locked above");
        sqlx::query(
            "UPDATE disruptions SET status = 'closed', close_cause = 'replaced_by', replaced_by = $2,
                 ends_at = greatest(now(), starts_at), close_pending_since = NULL,
                 version = version + 1, updated_at = now()
             WHERE id = $1",
        )
        .bind(id)
        .bind(operator)
        .execute(&mut **tx)
        .await?;
        let published = publish_if_changed(tx, id).await?;
        let after = store::read(tx, id, false).await?.expect("just updated");
        record_change(
            tx,
            id,
            chrono::Utc::now(),
            "replaced_by",
            None,
            None,
            Some(&before.values()),
            Some(&after.values()),
            published,
        )
        .await?;
    }
    Ok(())
}

async fn has_started(
    conn: &mut PgConnection,
    starts_at: chrono::DateTime<chrono::Utc>,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT $1::timestamptz <= now()")
        .bind(starts_at)
        .fetch_one(conn)
        .await
}

// ---------------------------------------------------------------------------------------------
// Create (T025)

/// `POST /api/v1/admin/disruptions`: idempotent on `(account, key)` with the body's digest.
pub async fn create(
    db: &PgPool,
    actor: &Actor<'_>,
    key: Uuid,
    input: &DisruptionInput,
) -> Result<Outcome, StaffError> {
    let input = &at_store_precision(input);
    validate(input)?;
    let digest = request_sha256(input)?;
    loop {
        let mut tx = db.begin().await?;
        let existing: Option<(Uuid, String)> = sqlx::query_as(
            "SELECT id, request_sha256 FROM disruptions WHERE created_by = $1 AND idempotency_key = $2",
        )
        .bind(actor.account)
        .bind(key)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some((id, stored_digest)) = existing {
            if stored_digest != digest {
                return Err(StaffError::IdempotencyConflict);
            }
            let stored = store::read(&mut tx, id, false).await?.expect("found above");
            return Ok(Outcome::Unchanged(stored));
        }
        check_scopes_exist(&mut tx, &input.scopes, &[]).await?;
        let started = has_started(&mut tx, input.starts_at).await?;
        let id = Uuid::new_v4();
        let inserted = sqlx::query(
            "INSERT INTO disruptions
                 (id, origin, source, operator_controlled, kind, status, starts_at, ends_at,
                  start_applied, description, created_by, idempotency_key, request_sha256)
             VALUES ($1, 'operator', 'operator', true, $2, 'active', $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(id)
        .bind(kind_str(input.kind))
        .bind(input.starts_at)
        .bind(input.ends_at)
        .bind(started || !blocks_trips(input.kind))
        .bind(&input.description)
        .bind(actor.account)
        .bind(key)
        .bind(&digest)
        .execute(&mut *tx)
        .await;
        match inserted {
            Err(error) if crate::http::is_unique_violation(&error) => continue, // a racing repeat
            other => other?,
        };
        write_scopes(&mut tx, id, &sorted(&input.scopes)).await?;
        let stored = store::read(&mut tx, id, false)
            .await?
            .expect("just inserted");
        emit_event(
            actor.sink,
            &mut tx,
            actor.event(SecurityEvent::disruption_created(
                actor.account,
                actor.role,
                id,
                &stored.values(),
            )),
        )
        .await?;
        let published = publish_if_changed(&mut tx, id).await?;
        record_change(
            &mut tx,
            id,
            chrono::Utc::now(),
            "operator",
            Some(actor.account),
            None,
            None,
            Some(&stored.values()),
            published,
        )
        .await?;
        if started && blocks_trips(input.kind) {
            replace_automatic(&mut tx, id, &planned_trips(&input.scopes)).await?;
        }
        let stored = store::read(&mut tx, id, false)
            .await?
            .expect("just inserted");
        tx.commit().await?;
        return Ok(Outcome::Applied(stored));
    }
}

// ---------------------------------------------------------------------------------------------
// Edit, extend, close and dismiss (T026)

/// The disruption locked for a staff change, refused when it is unknown or dismissed.
async fn lock_for_staff(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
) -> Result<Stored, StaffError> {
    let stored = store::read(tx, id, true)
        .await?
        .ok_or(StaffError::NotFound)?;
    Ok(stored)
}

/// `PUT /api/v1/admin/disruptions/{id}`: replaces the editable values; `status: "active"`
/// reactivates a closed one (extend).
pub async fn edit(
    db: &PgPool,
    actor: &Actor<'_>,
    id: Uuid,
    edit: &EditInput,
) -> Result<Outcome, StaffError> {
    let mut tx = db.begin().await?;
    let stored = lock_for_staff(&mut tx, id).await?;
    if stored.status == DisruptionStatus::Dismissed {
        return Err(StaffError::DismissedIsFinal);
    }
    let input = &at_store_precision(&edit.input);
    let status = match edit.status {
        None => stored.status,
        Some(DisruptionStatus::Active) => DisruptionStatus::Active,
        Some(_) => {
            return Err(StaffError::Invalid(
                "status may only be \"active\", to reactivate a closed disruption".into(),
            ));
        }
    };
    let scopes = sorted(&input.scopes);
    let unchanged = stored.kind == input.kind
        && sorted(&stored.scopes) == scopes
        && stored.description == input.description
        && stored.starts_at == input.starts_at
        && stored.ends_at == input.ends_at
        && stored.status == status;
    if unchanged {
        return Ok(Outcome::Unchanged(stored));
    }
    if stored.version != edit.expected_version {
        return Err(StaffError::VersionConflict(Box::new(stored)));
    }
    validate(input)?;
    check_scopes_exist(&mut tx, &input.scopes, &stored.scopes).await?;
    let reactivating =
        stored.status == DisruptionStatus::Closed && status == DisruptionStatus::Active;
    if reactivating && stored.origin == DisruptionOrigin::Automatic {
        let newer: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM disruptions WHERE origin = 'automatic' AND status = 'active'
             AND dated_trip_id = $1 AND id <> $2",
        )
        .bind(&stored.dated_trip_id)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(newer) = newer {
            return Err(StaffError::AutomaticAlreadyOpen(newer));
        }
    }
    let started = has_started(&mut tx, input.starts_at).await?;
    sqlx::query(
        "UPDATE disruptions SET kind = $2, description = $3, starts_at = $4, ends_at = $5,
             status = $6,
             close_cause = CASE WHEN $6 = 'active' THEN NULL ELSE close_cause END,
             replaced_by = CASE WHEN $6 = 'active' THEN NULL ELSE replaced_by END,
             close_pending_since = NULL, operator_controlled = true, source = 'operator',
             start_applied = $7, version = version + 1, updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(kind_str(input.kind))
    .bind(&input.description)
    .bind(input.starts_at)
    .bind(input.ends_at)
    .bind(status_str(status))
    .bind(started || !blocks_trips(input.kind))
    .execute(&mut *tx)
    .await?;
    write_scopes(&mut tx, id, &scopes).await?;
    let after = store::read(&mut tx, id, false)
        .await?
        .expect("just updated");
    emit_event(
        actor.sink,
        &mut tx,
        actor.event(SecurityEvent::disruption_edited(
            actor.account,
            actor.role,
            id,
            &stored.values(),
            &after.values(),
        )),
    )
    .await?;
    let published = store::publish(&mut tx, id, true).await?;
    record_change(
        &mut tx,
        id,
        chrono::Utc::now(),
        "operator",
        Some(actor.account),
        None,
        Some(&stored.values()),
        Some(&after.values()),
        published,
    )
    .await?;
    if started && status == DisruptionStatus::Active && blocks_trips(input.kind) {
        replace_automatic(&mut tx, id, &planned_trips(&input.scopes)).await?;
    }
    let after = store::read(&mut tx, id, false)
        .await?
        .expect("just updated");
    tx.commit().await?;
    Ok(Outcome::Applied(after))
}

/// `POST .../close` and `POST .../dismiss`.
pub async fn end(
    db: &PgPool,
    actor: &Actor<'_>,
    id: Uuid,
    expected_version: i32,
    dismiss: bool,
) -> Result<Outcome, StaffError> {
    let mut tx = db.begin().await?;
    let stored = lock_for_staff(&mut tx, id).await?;
    let target = if dismiss {
        DisruptionStatus::Dismissed
    } else {
        DisruptionStatus::Closed
    };
    if stored.status == target {
        return Ok(Outcome::Unchanged(stored));
    }
    if stored.status == DisruptionStatus::Dismissed {
        return Err(StaffError::DismissedIsFinal);
    }
    if stored.version != expected_version {
        return Err(StaffError::VersionConflict(Box::new(stored)));
    }
    if dismiss {
        sqlx::query(
            "UPDATE disruptions SET status = 'dismissed', close_cause = NULL, replaced_by = NULL,
                 close_pending_since = NULL, operator_controlled = true, source = 'operator',
                 version = version + 1, updated_at = now()
             WHERE id = $1",
        )
    } else {
        sqlx::query(
            "UPDATE disruptions SET status = 'closed', close_cause = 'operator', replaced_by = NULL,
                 ends_at = CASE WHEN starts_at < now() AND (ends_at IS NULL OR ends_at > now())
                                THEN now() ELSE ends_at END,
                 close_pending_since = NULL, operator_controlled = true, source = 'operator',
                 version = version + 1, updated_at = now()
             WHERE id = $1",
        )
    }
    .bind(id)
    .execute(&mut *tx)
    .await?;
    let after = store::read(&mut tx, id, false)
        .await?
        .expect("just updated");
    let event = if dismiss {
        SecurityEvent::disruption_dismissed(
            actor.account,
            actor.role,
            id,
            &stored.values(),
            &after.values(),
        )
    } else {
        SecurityEvent::disruption_closed(
            actor.account,
            actor.role,
            id,
            &stored.values(),
            &after.values(),
        )
    };
    emit_event(actor.sink, &mut tx, actor.event(event)).await?;
    let published = publish_if_changed(&mut tx, id).await?;
    record_change(
        &mut tx,
        id,
        chrono::Utc::now(),
        "operator",
        Some(actor.account),
        None,
        Some(&stored.values()),
        Some(&after.values()),
        published,
    )
    .await?;
    tx.commit().await?;
    Ok(Outcome::Applied(after))
}

// ---------------------------------------------------------------------------------------------
// Period timers (T028)

/// Closes active disruptions whose period end has been reached (DIS-012), one transaction each.
pub async fn close_ended_periods(db: &PgPool) -> Result<usize, BoxError> {
    let mut closed = 0;
    loop {
        let mut tx = db.begin().await?;
        let due: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM disruptions WHERE status = 'active' AND ends_at <= now()
             ORDER BY ends_at LIMIT 1 FOR UPDATE SKIP LOCKED",
        )
        .fetch_optional(&mut *tx)
        .await?;
        let Some(id) = due else {
            tx.rollback().await?;
            return Ok(closed);
        };
        let before = store::read(&mut tx, id, false)
            .await?
            .expect("locked above");
        sqlx::query(
            "UPDATE disruptions SET status = 'closed', close_cause = 'period_end',
                 close_pending_since = NULL, version = version + 1, updated_at = now()
             WHERE id = $1",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
        let published = publish_if_changed(&mut tx, id).await?;
        let after = store::read(&mut tx, id, false)
            .await?
            .expect("just updated");
        let end = after.ends_at.unwrap_or_else(chrono::Utc::now);
        record_change(
            &mut tx,
            id,
            end,
            "period_end",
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

/// Applies DIS-028 to operator cancellations and delays whose start has been reached.
pub async fn apply_started_periods(db: &PgPool) -> Result<usize, BoxError> {
    let mut applied = 0;
    loop {
        let mut tx = db.begin().await?;
        let due: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM disruptions WHERE origin = 'operator' AND status = 'active'
               AND NOT start_applied AND starts_at <= now()
             ORDER BY starts_at LIMIT 1 FOR UPDATE SKIP LOCKED",
        )
        .fetch_optional(&mut *tx)
        .await?;
        let Some(id) = due else {
            tx.rollback().await?;
            return Ok(applied);
        };
        let stored = store::read(&mut tx, id, false)
            .await?
            .expect("locked above");
        if blocks_trips(stored.kind) {
            replace_automatic(&mut tx, id, &planned_trips(&stored.scopes)).await?;
        }
        sqlx::query("UPDATE disruptions SET start_applied = true WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        record_change(
            &mut tx,
            id,
            stored.starts_at,
            "period_start",
            None,
            None,
            None,
            None,
            false,
        )
        .await?;
        tx.commit().await?;
        applied += 1;
    }
}

// ---------------------------------------------------------------------------------------------
// Staff views (T027)

pub fn staff_view(stored: &Stored) -> StaffDisruption {
    StaffDisruption {
        disruption: stored.passenger(),
        version: stored.version,
        operator_controlled: stored.operator_controlled,
        delay_seconds: stored.delay_seconds,
        close_pending_since: stored.close_pending_since,
        close_cause: stored.close_cause,
        replaced_by: stored.replaced_by,
        created_at: stored.created_at,
        updated_at: stored.updated_at,
    }
}

/// The filters of the staff list (contracts/http-api.md).
#[derive(Debug, Default)]
pub struct StaffFilter {
    pub status: Option<DisruptionStatus>,
    pub origin: Option<DisruptionOrigin>,
    pub source: Option<contracts::disruptions::DisruptionSource>,
    pub scope: Option<DisruptionScope>,
    pub from: Option<chrono::DateTime<chrono::Utc>>,
    pub to: Option<chrono::DateTime<chrono::Utc>>,
}

pub async fn staff_page(
    db: &PgPool,
    filter: &StaffFilter,
    cursor: Option<&store::Cursor>,
    limit: u32,
) -> Result<(Vec<Stored>, Option<store::Cursor>), sqlx::Error> {
    let (scope_kind, scope_id) = match &filter.scope {
        Some(scope) => {
            let (kind, id) = scope_parts(scope);
            (Some(kind), Some(id.to_owned()))
        }
        None => (None, None),
    };
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT d.id FROM disruptions d
         WHERE ($1::text IS NULL OR d.status = $1)
           AND ($2::text IS NULL OR d.origin = $2)
           AND ($3::text IS NULL OR d.source = $3)
           AND ($4::text IS NULL OR EXISTS (SELECT 1 FROM disruption_scopes s
                WHERE s.disruption_id = d.id AND s.kind = $4 AND s.target_id = $5))
           AND ($6::timestamptz IS NULL OR d.ends_at IS NULL OR d.ends_at > $6)
           AND ($7::timestamptz IS NULL OR d.starts_at < $7)
           AND ($8::timestamptz IS NULL OR (d.starts_at, d.id) < ($8, $9))
         ORDER BY d.starts_at DESC, d.id DESC
         LIMIT $10",
    )
    .bind(filter.status.map(status_str))
    .bind(filter.origin.map(|origin| match origin {
        DisruptionOrigin::Automatic => "automatic",
        DisruptionOrigin::Operator => "operator",
    }))
    .bind(filter.source.map(|source| match source {
        contracts::disruptions::DisruptionSource::Telemetry => "telemetry",
        contracts::disruptions::DisruptionSource::Operator => "operator",
    }))
    .bind(scope_kind)
    .bind(scope_id)
    .bind(filter.from)
    .bind(filter.to)
    .bind(cursor.map(|c| c.starts_at))
    .bind(cursor.map(|c| c.id))
    .bind(i64::from(limit) + 1)
    .fetch_all(db)
    .await?;
    let mut conn = db.acquire().await?;
    let mut items = Vec::with_capacity(ids.len());
    for id in ids {
        if let Some(stored) = store::read(&mut conn, id, false).await? {
            items.push(stored);
        }
    }
    let next = (items.len() > limit as usize).then(|| {
        items.truncate(limit as usize);
        let last = items.last().expect("limit is at least 1");
        store::Cursor {
            starts_at: last.starts_at,
            id: last.id,
        }
    });
    Ok((items, next))
}

pub async fn history(conn: &mut PgConnection, id: Uuid) -> Result<Vec<Change>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT occurred_at, cause, actor_id, before::text AS before, after::text AS after, published
         FROM disruption_changes WHERE disruption_id = $1 ORDER BY id",
    )
    .bind(id)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| {
            let json = |column: &str| -> Result<Option<serde_json::Value>, sqlx::Error> {
                row.try_get::<Option<String>, _>(column)?
                    .map(|text| serde_json::from_str(&text))
                    .transpose()
                    .map_err(|cause| sqlx::Error::Decode(Box::new(cause)))
            };
            let cause = match row.try_get::<&str, _>("cause")? {
                "operator" => ChangeCause::Operator,
                "delay_feed" => ChangeCause::DelayFeed,
                "hold_end" => ChangeCause::HoldEnd,
                "period_start" => ChangeCause::PeriodStart,
                "period_end" => ChangeCause::PeriodEnd,
                "replaced_by" => ChangeCause::ReplacedBy,
                other => {
                    return Err(sqlx::Error::Decode(
                        format!("unknown cause {other:?}").into(),
                    ));
                }
            };
            Ok(Change {
                occurred_at: row.try_get("occurred_at")?,
                cause,
                actor_id: row.try_get("actor_id")?,
                before: json("before")?,
                after: json("after")?,
                published: row.try_get("published")?,
            })
        })
        .collect()
}
