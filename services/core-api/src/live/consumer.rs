//! Telemetry handlers: bytes in, one transaction, an outcome out (research R2, R3 and
//! `contracts/telemetry-consumer.md`). They return an error only for transient failures, so the
//! message is redelivered; undecodable, mismatched or conflicting messages are recorded as
//! anomalies and acknowledged, because redelivering them would never succeed.

use contracts::telemetry::{PositionReport, StopEvent, TelemetryMessage, VehicleStatusReport};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use super::{
    matching,
    store::{self, Anomaly, Inbox, InboxRow, PositionRow, Sender},
};
use crate::network::ActiveTimetable;

/// What a handler did with one message. Every outcome is acknowledged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The message changed stored state.
    Applied,
    /// A duplicate, or older than what is stored: nothing changed.
    Unchanged,
    /// Recorded in `telemetry_anomalies`, nothing else changed.
    Anomaly(Anomaly),
}

#[derive(Debug)]
pub enum HandlerError {
    Database(sqlx::Error),
    /// A stop event reached a build without stop handling (tasks T024, T025). Returned as an
    /// error so the message is redelivered later instead of acknowledged without its effect.
    StopNotHandled,
}

impl From<sqlx::Error> for HandlerError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

impl std::fmt::Display for HandlerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(error) => write!(f, "database error: {error}"),
            Self::StopNotHandled => f.write_str("stop events are not handled by this build"),
        }
    }
}

impl std::error::Error for HandlerError {}

/// The parts of the envelope a handler needs. Other envelope fields are ignored.
#[derive(Deserialize)]
struct RawEnvelope {
    event_id: Uuid,
    event_type: String,
    data: Value,
}

/// A decoded message whose identity has been checked.
struct Checked<T> {
    data: T,
    data_json: Value,
    sha256: Vec<u8>,
    sequence: i64,
}

enum Decoded<T> {
    Ok(Checked<T>),
    Anomaly(Anomaly, Option<(String, Option<i64>, Uuid)>),
}

fn sha256(bytes: &[u8]) -> Vec<u8> {
    Sha256::digest(bytes).to_vec()
}

/// Decodes `data` as `T` and checks that the envelope's id is `UUIDv5(vehicle_id:sequence)`.
fn check<T: DeserializeOwned + Clone>(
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

async fn record_anomaly(
    db: &PgPool,
    reason: Anomaly,
    sender: Option<(String, Option<i64>, Uuid)>,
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
    let mut conn = db.acquire().await?;
    store::insert_anomaly(
        &mut conn,
        reason,
        &sender_ref,
        &sha256(payload),
        payload.len(),
    )
    .await?;
    Ok(Outcome::Anomaly(reason))
}

/// `telemetry.v1.position.*`: the guarded upsert is the persisted watermark (LIV-001), so no
/// inbox is needed. `trip_known` is false when the named trip does not match the active
/// timetable (spec edge case "Position naming an unknown trip").
pub async fn handle_position(
    db: &PgPool,
    active: ActiveTimetable,
    payload: &[u8],
) -> Result<Outcome, HandlerError> {
    let envelope = match serde_json::from_slice::<RawEnvelope>(payload) {
        Ok(envelope) if envelope.event_type == "telemetry.position" => envelope,
        _ => return record_anomaly(db, Anomaly::Undecodable, None, payload).await,
    };
    let checked =
        match check::<PositionReport>(envelope.event_id, envelope.data, TelemetryMessage::Position)
        {
            Decoded::Ok(checked) => checked,
            Decoded::Anomaly(reason, sender) => {
                return record_anomaly(db, reason, sender, payload).await;
            }
        };
    let report = &checked.data;
    let mut tx = db.begin().await?;
    let trip_known = match &report.trip_id {
        Some(trip_id) => matching::lookup_trip(&mut tx, trip_id, active)
            .await?
            .is_ok(),
        None => true,
    };
    let applied = store::apply_position(
        &mut tx,
        &PositionRow {
            vehicle_id: &report.vehicle_id,
            sequence: checked.sequence,
            lat: report.lat,
            lon: report.lon,
            recorded_at: report.recorded_at,
            trip_id: report.trip_id.as_deref(),
            trip_known,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(if applied {
        Outcome::Applied
    } else {
        Outcome::Unchanged
    })
}

/// `telemetry.v1.stop.*` and `telemetry.v1.status.*`: identity in `telemetry_inbox` and the
/// effect in one transaction, acknowledged after commit (LIV-006, LIV-007).
pub async fn handle_operational(
    db: &PgPool,
    _active: ActiveTimetable,
    payload: &[u8],
) -> Result<Outcome, HandlerError> {
    let envelope = match serde_json::from_slice::<RawEnvelope>(payload) {
        Ok(envelope) => envelope,
        Err(_) => return record_anomaly(db, Anomaly::Undecodable, None, payload).await,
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
                    return record_anomaly(db, reason, sender, payload).await;
                }
            };
            let report = &checked.data;
            let mut tx = db.begin().await?;
            let inbox = InboxRow {
                vehicle_id: &report.vehicle_id,
                sequence: checked.sequence,
                event_id: envelope.event_id,
                kind: "status",
                payload: &checked.data_json,
                payload_sha256: &checked.sha256,
                recorded_at: report.recorded_at,
            };
            let outcome = match store::record_inbox(&mut tx, &inbox).await? {
                Inbox::New => {
                    store::apply_status(
                        &mut tx,
                        &report.vehicle_id,
                        report.status,
                        checked.sequence,
                    )
                    .await?;
                    Outcome::Applied
                }
                Inbox::Duplicate => Outcome::Unchanged,
                Inbox::Conflict => {
                    tx.rollback().await?;
                    let sender = Some((
                        report.vehicle_id.clone(),
                        Some(checked.sequence),
                        envelope.event_id,
                    ));
                    return record_anomaly(db, Anomaly::ConflictingCopy, sender, payload).await;
                }
            };
            tx.commit().await?;
            Ok(outcome)
        }
        "telemetry.stop" => {
            // Identity problems are permanent whatever the build, so they are recorded now.
            if let Decoded::Anomaly(reason, sender) =
                check::<StopEvent>(envelope.event_id, envelope.data, TelemetryMessage::Stop)
            {
                return record_anomaly(db, reason, sender, payload).await;
            }
            Err(HandlerError::StopNotHandled)
        }
        _ => record_anomaly(db, Anomaly::Undecodable, None, payload).await,
    }
}
