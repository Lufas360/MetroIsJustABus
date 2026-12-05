//! Telemetry handlers: bytes in, one transaction, an outcome out (research R2, R3 and
//! `contracts/telemetry-consumer.md`). They return an error only for transient failures, so the
//! message is redelivered; undecodable, mismatched or conflicting messages are recorded as
//! anomalies and acknowledged, because redelivering them would never succeed.

use chrono::{DateTime, Utc};
use contracts::telemetry::{PositionReport, StopEvent, TelemetryMessage, VehicleStatusReport};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::{
    lifecycle::{self, Telemetry},
    store::{self, Anomaly, Inbox, InboxRow, PositionRow, Sender},
};
use crate::network::ActiveTimetable;

/// What a handler did with one message. Every outcome is acknowledged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The message changed stored state.
    Applied,
    /// A duplicate, or a position older than the stored one: nothing changed.
    Unchanged,
    /// Recorded in `telemetry_anomalies`, nothing else changed.
    Anomaly(Anomaly),
}

/// A transient failure: the message is not acknowledged and is redelivered.
#[derive(Debug)]
pub struct HandlerError(pub sqlx::Error);

impl From<sqlx::Error> for HandlerError {
    fn from(error: sqlx::Error) -> Self {
        Self(error)
    }
}

impl std::fmt::Display for HandlerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "database error: {}", self.0)
    }
}

impl std::error::Error for HandlerError {}

/// The parts of the envelope a handler needs. Other envelope fields are ignored. Shared with
/// 012's count handler (`occupancy::consumer`).
#[derive(Deserialize)]
pub(crate) struct RawEnvelope {
    pub(crate) event_id: Uuid,
    pub(crate) event_type: String,
    pub(crate) data: Value,
}

/// A decoded message whose identity has been checked.
pub(crate) struct Checked<T> {
    pub(crate) data: T,
    pub(crate) data_json: Value,
    pub(crate) sha256: Vec<u8>,
    pub(crate) sequence: i64,
}

pub(crate) type SenderParts = Option<(String, Option<i64>, Uuid)>;

pub(crate) enum Decoded<T> {
    Ok(Checked<T>),
    Anomaly(Anomaly, SenderParts),
}

fn sha256(bytes: &[u8]) -> Vec<u8> {
    Sha256::digest(bytes).to_vec()
}

/// Decodes `data` as `T` and checks that the envelope's id is `UUIDv5(vehicle_id:sequence)`.
pub(crate) fn check<T: DeserializeOwned + Clone>(
    event_id: Uuid,
    data: Value,
    as_message: impl Fn(T) -> TelemetryMessage,
) -> Decoded<T> {
    let Ok(typed) = serde_json::from_value::<T>(data) else {
        return Decoded::Anomaly(Anomaly::Undecodable, None);
    };
    let message = as_message(typed.clone());
    let vehicle_id = message.vehicle_id().to_owned();
    let Ok(sequence) = i64::try_from(message.sequence()) else {
        return Decoded::Anomaly(Anomaly::Undecodable, Some((vehicle_id, None, event_id)));
    };
    if sequence < 1 {
        return Decoded::Anomaly(
            Anomaly::Undecodable,
            Some((vehicle_id, Some(sequence), event_id)),
        );
    }
    if message.event_id() != event_id {
        return Decoded::Anomaly(
            Anomaly::IdentityMismatch,
            Some((vehicle_id, Some(sequence), event_id)),
        );
    }
    // Canonical form: the typed struct serialised again, so field order and time format are
    // fixed whatever the sender wrote.
    let data_json = match message {
        TelemetryMessage::Position(m) => serde_json::to_value(m),
        TelemetryMessage::Stop(m) => serde_json::to_value(m),
        TelemetryMessage::PassengerCount(m) => serde_json::to_value(m),
        TelemetryMessage::Status(m) => serde_json::to_value(m),
    }
    .expect("telemetry types serialise");
    let canonical = serde_json::to_vec(&data_json).expect("a JSON value serialises");
    Decoded::Ok(Checked {
        data: typed,
        sha256: sha256(&canonical),
        data_json,
        sequence,
    })
}

/// Records an anomaly in the caller's transaction; nothing else has been written in it.
pub(crate) async fn record_anomaly(
    conn: &mut PgConnection,
    reason: Anomaly,
    sender: SenderParts,
    payload: &[u8],
) -> Result<Outcome, HandlerError> {
    let sender_ref = match &sender {
        Some((vehicle_id, sequence, event_id)) => Sender {
            vehicle_id: Some(vehicle_id),
            sequence: *sequence,
            event_id: Some(*event_id),
        },
        None => Sender::default(),
    };
    tracing::warn!(
        reason = reason.as_str(),
        vehicle_id = sender_ref.vehicle_id,
        sequence = sender_ref.sequence,
        "telemetry anomaly recorded"
    );
    store::insert_anomaly(conn, reason, &sender_ref, &sha256(payload), payload.len()).await?;
    Ok(Outcome::Anomaly(reason))
}

pub async fn handle_position(
    db: &PgPool,
    active: ActiveTimetable,
    payload: &[u8],
) -> Result<Outcome, HandlerError> {
    handle_position_at(db, active, payload, Utc::now()).await
}

/// `telemetry.v1.position.*` in one transaction. The guarded update is the persisted watermark
/// (LIV-001), so no inbox is needed; a position that is not newer has no other effect.
pub async fn handle_position_at(
    db: &PgPool,
    active: ActiveTimetable,
    payload: &[u8],
    now: DateTime<Utc>,
) -> Result<Outcome, HandlerError> {
    let mut tx = db.begin().await?;
    let outcome = apply_position_in(&mut tx, active, payload, now).await?;
    tx.commit().await?;
    Ok(outcome)
}

/// Applies one position message in the caller's transaction.
pub async fn apply_position_in(
    conn: &mut PgConnection,
    active: ActiveTimetable,
    payload: &[u8],
    now: DateTime<Utc>,
) -> Result<Outcome, HandlerError> {
    let envelope = match serde_json::from_slice::<RawEnvelope>(payload) {
        Ok(envelope) if envelope.event_type == "telemetry.position" => envelope,
        _ => return record_anomaly(conn, Anomaly::Undecodable, None, payload).await,
    };
    let checked =
        match check::<PositionReport>(envelope.event_id, envelope.data, TelemetryMessage::Position)
        {
            Decoded::Ok(checked) => checked,
            Decoded::Anomaly(reason, sender) => {
                return record_anomaly(conn, reason, sender, payload).await;
            }
        };
    let report = &checked.data;
    let current = store::lock_vehicle(conn, &report.vehicle_id).await?;
    let applied = store::apply_position(
        conn,
        &PositionRow {
            vehicle_id: &report.vehicle_id,
            sequence: checked.sequence,
            lat: report.lat,
            lon: report.lon,
            recorded_at: report.recorded_at,
            trip_id: report.trip_id.as_deref(),
        },
    )
    .await?;
    if !applied {
        return Ok(Outcome::Unchanged);
    }
    let message = Telemetry {
        vehicle_id: &report.vehicle_id,
        sequence: checked.sequence,
        event_id: envelope.event_id,
        recorded_at: report.recorded_at,
        trip_id: report.trip_id.as_deref(),
        stop: None,
    };
    lifecycle::on_telemetry(conn, active, &message, &current, now).await?;
    Ok(Outcome::Applied)
}

pub async fn handle_operational(
    db: &PgPool,
    active: ActiveTimetable,
    payload: &[u8],
) -> Result<Outcome, HandlerError> {
    handle_operational_at(db, active, payload, Utc::now()).await
}

/// `telemetry.v1.stop.*` and `telemetry.v1.status.*` in one transaction, acknowledged after
/// commit (LIV-006, LIV-007).
pub async fn handle_operational_at(
    db: &PgPool,
    active: ActiveTimetable,
    payload: &[u8],
    now: DateTime<Utc>,
) -> Result<Outcome, HandlerError> {
    let mut tx = db.begin().await?;
    let outcome = apply_in(&mut tx, active, payload, now).await?;
    tx.commit().await?;
    Ok(outcome)
}

/// Applies one stop or status message in the caller's transaction: its identity in
/// `telemetry_inbox` and its effect together.
pub async fn apply_in(
    conn: &mut PgConnection,
    active: ActiveTimetable,
    payload: &[u8],
    now: DateTime<Utc>,
) -> Result<Outcome, HandlerError> {
    let Ok(envelope) = serde_json::from_slice::<RawEnvelope>(payload) else {
        return record_anomaly(conn, Anomaly::Undecodable, None, payload).await;
    };
    match envelope.event_type.as_str() {
        "telemetry.status" => {
            let checked = match check::<VehicleStatusReport>(
                envelope.event_id,
                envelope.data,
                TelemetryMessage::Status,
            ) {
                Decoded::Ok(checked) => checked,
                Decoded::Anomaly(reason, sender) => {
                    return record_anomaly(conn, reason, sender, payload).await;
                }
            };
            let report = &checked.data;
            let identity = inbox_row(
                &checked,
                &report.vehicle_id,
                envelope.event_id,
                "status",
                report.recorded_at,
            );
            match record(conn, &identity, payload).await? {
                Some(outcome) => Ok(outcome),
                None => {
                    store::apply_status(conn, &report.vehicle_id, report.status, checked.sequence)
                        .await?;
                    store::notify(conn, "vehicle", &report.vehicle_id).await?;
                    Ok(Outcome::Applied)
                }
            }
        }
        "telemetry.stop" => {
            let checked = match check::<StopEvent>(
                envelope.event_id,
                envelope.data,
                TelemetryMessage::Stop,
            ) {
                Decoded::Ok(checked) => checked,
                Decoded::Anomaly(reason, sender) => {
                    return record_anomaly(conn, reason, sender, payload).await;
                }
            };
            let event = &checked.data;
            let identity = inbox_row(
                &checked,
                &event.vehicle_id,
                envelope.event_id,
                "stop",
                event.recorded_at,
            );
            if let Some(outcome) = record(conn, &identity, payload).await? {
                return Ok(outcome);
            }
            let current = store::lock_vehicle(conn, &event.vehicle_id).await?;
            let message = Telemetry {
                vehicle_id: &event.vehicle_id,
                sequence: checked.sequence,
                event_id: envelope.event_id,
                recorded_at: event.recorded_at,
                trip_id: Some(&event.trip_id),
                stop: Some((&event.stop_id, event.event)),
            };
            lifecycle::on_telemetry(conn, active, &message, &current, now).await?;
            Ok(Outcome::Applied)
        }
        _ => record_anomaly(conn, Anomaly::Undecodable, None, payload).await,
    }
}

pub(crate) fn inbox_row<'a, T>(
    checked: &'a Checked<T>,
    vehicle_id: &'a str,
    event_id: Uuid,
    kind: &'a str,
    recorded_at: DateTime<Utc>,
) -> InboxRow<'a> {
    InboxRow {
        vehicle_id,
        sequence: checked.sequence,
        event_id,
        kind,
        payload: &checked.data_json,
        payload_sha256: &checked.sha256,
        recorded_at,
    }
}

/// `None` when the identity is new and the caller applies the effect; otherwise the outcome.
pub(crate) async fn record(
    conn: &mut PgConnection,
    identity: &InboxRow<'_>,
    payload: &[u8],
) -> Result<Option<Outcome>, HandlerError> {
    match store::record_inbox(conn, identity).await? {
        Inbox::New => Ok(None),
        Inbox::Duplicate => Ok(Some(Outcome::Unchanged)),
        Inbox::Conflict => {
            let sender = Some((
                identity.vehicle_id.to_owned(),
                Some(identity.sequence),
                identity.event_id,
            ));
            record_anomaly(conn, Anomaly::ConflictingCopy, sender, payload)
                .await
                .map(Some)
        }
    }
}
