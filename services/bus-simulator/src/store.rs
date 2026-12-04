//! Atomic progress, sequence allocation and pending messages (FR-12/16, NFR-03).
use crate::model::{Fault, FaultRequest, FaultResponse, VehicleState, is_position, set_sequence};
use chrono::{DateTime, Utc};
use contracts::telemetry::TelemetryMessage;
use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!();
pub const MAX_PENDING: i64 = 10_000;
#[derive(Clone)]
pub struct Store(pub PgPool);
#[derive(Debug)]
pub enum ControlError {
    Storage(sqlx::Error),
    NotFound,
    Conflict,
    Active,
    NoMessage,
    Invalid,
}
impl From<sqlx::Error> for ControlError {
    fn from(value: sqlx::Error) -> Self {
        Self::Storage(value)
    }
}
fn decode(v: Value) -> Result<VehicleState, sqlx::Error> {
    serde_json::from_value(v).map_err(|e| sqlx::Error::Decode(Box::new(e)))
}
fn encode<T: serde::Serialize>(v: &T) -> Result<Value, sqlx::Error> {
    serde_json::to_value(v).map_err(|e| sqlx::Error::Encode(Box::new(e)))
}
async fn save(
    tx: &mut Transaction<'_, Postgres>,
    id: &str,
    s: &VehicleState,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE simulator_vehicles SET state=$2 WHERE vehicle_id=$1")
        .bind(id)
        .bind(encode(s)?)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
impl Store {
    pub async fn register(&self, id: &str) -> Result<(), sqlx::Error> {
        self.register_at(id, 0).await
    }
    /// Reserve above the legacy in-memory simulator counter at upgrade. The stored
    /// maximum wins if the wall clock moves backwards; pending identities are untouched.
    pub async fn register_at(&self, id: &str, initial_sequence: i64) -> Result<(), sqlx::Error> {
        let initial_sequence = initial_sequence.max(0);
        let state = VehicleState {
            sequence: initial_sequence,
            ..Default::default()
        };
        sqlx::query("INSERT INTO simulator_vehicles(vehicle_id,state) VALUES($1,$2) ON CONFLICT(vehicle_id) DO UPDATE SET state=jsonb_set(simulator_vehicles.state,'{sequence}',to_jsonb(greatest((simulator_vehicles.state->>'sequence')::bigint,$3)))")
            .bind(id).bind(encode(&state)?).bind(initial_sequence).execute(&self.0).await?;
        Ok(())
    }
    pub async fn state(&self, id: &str) -> Result<VehicleState, sqlx::Error> {
        decode(
            sqlx::query_scalar("SELECT state FROM simulator_vehicles WHERE vehicle_id=$1")
                .bind(id)
                .fetch_one(&self.0)
                .await?,
        )
    }
    pub async fn assigned(&self) -> Result<Vec<String>, sqlx::Error> {
        sqlx::query_scalar("SELECT trip_id FROM simulator_assignments")
            .fetch_all(&self.0)
            .await
    }
    /// Row locking plus persisted last_tick fences concurrent engines and survives restarts.
    /// Nothing leaves the DB transaction before its sequence/progress has committed.
    pub async fn tick<F>(
        &self,
        id: &str,
        now: DateTime<Utc>,
        advance: F,
    ) -> Result<bool, sqlx::Error>
    where
        F: FnOnce(&mut VehicleState, Option<DateTime<Utc>>) -> Vec<TelemetryMessage>,
    {
        let mut tx = self.0.begin().await?;
        let (v, last): (Value, Option<DateTime<Utc>>) = sqlx::query_as(
            "SELECT state,last_tick FROM simulator_vehicles WHERE vehicle_id=$1 FOR UPDATE",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        if last.is_some_and(|at| at.timestamp().div_euclid(5) >= now.timestamp().div_euclid(5)) {
            return Ok(false);
        }
        let mut s = decode(v)?;
        let old_trip = s.journey.as_ref().map(|j| j.trip.dated_trip_id.clone());
        let mut messages = advance(&mut s, last);
        if let Some(j) = &s.journey
            && old_trip.as_deref() != Some(j.trip.dated_trip_id.as_str())
        {
            let n=sqlx::query("INSERT INTO simulator_assignments(trip_id,vehicle_id) VALUES($1,$2) ON CONFLICT DO NOTHING").bind(&j.trip.dated_trip_id).bind(id).execute(&mut *tx).await?.rows_affected();
            if n == 0 {
                return Ok(false);
            }
        }
        let pending: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM simulator_pending WHERE vehicle_id=$1 AND NOT position",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        if pending + messages.iter().filter(|m| !is_position(m)).count() as i64 > MAX_PENDING {
            return Err(sqlx::Error::Protocol(
                "operational backlog full; progress paused".into(),
            ));
        }
        for m in &mut messages {
            if m.vehicle_id() != id {
                return Err(sqlx::Error::Protocol("message vehicle mismatch".into()));
            }
            s.sequence = s
                .sequence
                .checked_add(1)
                .ok_or_else(|| sqlx::Error::Protocol("sequence exhausted".into()))?;
            set_sequence(m, s.sequence as u64);
            if is_position(m) {
                // Claimed positions may have reached the gateway: never replace their identity.
                sqlx::query("DELETE FROM simulator_pending WHERE vehicle_id=$1 AND position AND claimed_until IS NULL").bind(id).execute(&mut *tx).await?;
            }
            sqlx::query("INSERT INTO simulator_pending(vehicle_id,sequence,position,message,next_attempt) VALUES($1,$2,$3,$4,$5)").bind(id).bind(s.sequence).bind(is_position(m)).bind(encode(m)?).bind(now).execute(&mut *tx).await?;
        }
        save(&mut tx, id, &s).await?;
        sqlx::query("UPDATE simulator_vehicles SET last_tick=$2 WHERE vehicle_id=$1")
            .bind(id)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(true)
    }
    pub async fn claim(
        &self,
        id: &str,
        now: DateTime<Utc>,
    ) -> Result<Option<TelemetryMessage>, sqlx::Error> {
        let mut tx = self.0.begin().await?;
        let v: Value = sqlx::query_scalar(
            "SELECT state FROM simulator_vehicles WHERE vehicle_id=$1 FOR UPDATE",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        if decode(v)?
            .active_fault(now)
            .is_some_and(|f| matches!(f.request, FaultRequest::Offline { .. }))
        {
            return Ok(None);
        }
        // Only the oldest queued item can be claimed; later events do not jump its retry.
        let result: Option<Value>=sqlx::query_scalar("UPDATE simulator_pending SET claimed_until=$2 + interval '10 seconds' WHERE vehicle_id=$1 AND sequence=(SELECT min(sequence) FROM simulator_pending WHERE vehicle_id=$1) AND next_attempt<=$2 AND (claimed_until IS NULL OR claimed_until<=$2) RETURNING message").bind(id).bind(now).fetch_optional(&mut *tx).await?;
        tx.commit().await?;
        result
            .map(|v| serde_json::from_value(v).map_err(|e| sqlx::Error::Decode(Box::new(e))))
            .transpose()
    }
    pub async fn delivered(
        &self,
        id: &str,
        message: &TelemetryMessage,
        ok: bool,
        now: DateTime<Utc>,
    ) -> Result<(), sqlx::Error> {
        let mut tx = self.0.begin().await?;
        let mut s = decode(
            sqlx::query_scalar(
                "SELECT state FROM simulator_vehicles WHERE vehicle_id=$1 FOR UPDATE",
            )
            .bind(id)
            .fetch_one(&mut *tx)
            .await?,
        )?;
        let changed = if ok {
            sqlx::query("DELETE FROM simulator_pending WHERE vehicle_id=$1 AND sequence=$2")
                .bind(id)
                .bind(message.sequence() as i64)
                .execute(&mut *tx)
                .await?
                .rows_affected()
        } else {
            sqlx::query("UPDATE simulator_pending SET attempts=least(attempts+1,1000), claimed_until=NULL,next_attempt=$3+least(5,power(2,least(attempts,3))) * interval '1 second' WHERE vehicle_id=$1 AND sequence=$2").bind(id).bind(message.sequence() as i64).bind(now).execute(&mut *tx).await?.rows_affected()
        };
        if changed > 0 {
            s.last_send_ok = ok;
            if ok
                && s.last_ack
                    .as_ref()
                    .is_none_or(|m| m.sequence() <= message.sequence())
            {
                s.last_ack = Some(message.clone());
            }
            save(&mut tx, id, &s).await?;
        }
        tx.commit().await?;
        Ok(())
    }
    pub async fn pending(&self, id: &str) -> Result<i64, sqlx::Error> {
        sqlx::query_scalar("SELECT count(*) FROM simulator_pending WHERE vehicle_id=$1")
            .bind(id)
            .fetch_one(&self.0)
            .await
    }
    pub async fn control(
        &self,
        id: &str,
        key: Uuid,
        request: FaultRequest,
        now: DateTime<Utc>,
    ) -> Result<FaultResponse, ControlError> {
        if request.duration().is_some_and(|d| !(1..=3600).contains(&d)) {
            return Err(ControlError::Invalid);
        }
        let mut tx = self.0.begin().await?;
        // A transaction-scoped key lock serializes the same idempotency key across vehicles.
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(i64::from_be_bytes(
                key.as_bytes()[..8].try_into().expect("UUID prefix"),
            ))
            .execute(&mut *tx)
            .await?;
        let original: Option<(String, Value, Value)> = sqlx::query_as(
            "SELECT vehicle_id,request,response FROM simulator_fault_requests WHERE id=$1",
        )
        .bind(key)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some((vehicle, body, response)) = original {
            if vehicle != id || body != encode(&request)? {
                return Err(ControlError::Conflict);
            }
            return serde_json::from_value(response)
                .map_err(|e| ControlError::Storage(sqlx::Error::Decode(Box::new(e))));
        }
        let v: Option<(Value, Option<DateTime<Utc>>)> = sqlx::query_as(
            "SELECT state,last_tick FROM simulator_vehicles WHERE vehicle_id=$1 FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        let (value, last) = v.ok_or(ControlError::NotFound)?;
        let mut s = decode(value)?;
        if request.duration().is_some() && s.active_fault(now).is_some() {
            return Err(ControlError::Active);
        }
        let resume = matches!(request, FaultRequest::Reset {})
            && s.active_fault(now)
                .is_some_and(|f| matches!(f.request, FaultRequest::Breakdown { .. }));
        if !matches!(request, FaultRequest::Duplicate {}) {
            crate::engine::settle_fault(&mut s, last, now);
        }
        let status = if matches!(request, FaultRequest::Breakdown { .. }) {
            Some(contracts::telemetry::VehicleStatus::Breakdown)
        } else if resume {
            Some(if s.journey.is_some() {
                contracts::telemetry::VehicleStatus::InService
            } else {
                contracts::telemetry::VehicleStatus::OutOfService
            })
        } else {
            None
        };
        if let Some(status) = status {
            let n: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM simulator_pending WHERE vehicle_id=$1 AND NOT position",
            )
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
            if n >= MAX_PENDING {
                return Err(ControlError::Storage(sqlx::Error::Protocol(
                    "backlog full".into(),
                )));
            }
            s.sequence = s.sequence.checked_add(1).ok_or_else(|| {
                ControlError::Storage(sqlx::Error::Protocol("sequence exhausted".into()))
            })?;
            let message = TelemetryMessage::Status(contracts::telemetry::VehicleStatusReport {
                vehicle_id: id.into(),
                status,
                recorded_at: now,
                sequence: s.sequence as u64,
            });
            sqlx::query("INSERT INTO simulator_pending(vehicle_id,sequence,position,message,next_attempt) VALUES($1,$2,false,$3,$4)").bind(id).bind(s.sequence).bind(encode(&message)?).bind(now).execute(&mut *tx).await?;
        }
        let expires_at = request
            .duration()
            .map(|d| now + chrono::Duration::seconds(i64::from(d)));
        match request {
            FaultRequest::Reset {} => s.fault = None,
            FaultRequest::Duplicate {} => {
                let message = s.last_ack.as_ref().ok_or(ControlError::NoMessage)?;
                sqlx::query("INSERT INTO simulator_pending(vehicle_id,sequence,position,message,next_attempt) VALUES($1,$2,$3,$4,$5) ON CONFLICT DO NOTHING").bind(id).bind(message.sequence() as i64).bind(false).bind(encode(message)?).bind(now).execute(&mut *tx).await?;
            }
            _ => {
                s.fault = Some(Fault {
                    id: key,
                    request: request.clone(),
                    started_at: now,
                    expires_at: expires_at.expect("timed fault"),
                })
            }
        }
        let response = FaultResponse {
            fault_id: key,
            vehicle_id: id.into(),
            kind: request.kind().into(),
            expires_at,
        };
        save(&mut tx, id, &s).await?;
        sqlx::query("INSERT INTO simulator_fault_requests(id,vehicle_id,request,response) VALUES($1,$2,$3,$4)").bind(key).bind(id).bind(encode(&request)?).bind(encode(&response)?).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(response)
    }
}
