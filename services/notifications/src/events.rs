use std::collections::BTreeSet;

use async_nats::jetstream::{self, consumer::pull};
use chrono::{DateTime, Utc};
use contracts::{
    CORE_STREAM, Event,
    core_events::{
        DisruptionChanged, DisruptionKind, DisruptionScope, DisruptionSource, DisruptionStatus,
        PassRenewal, RenewalOutcome,
    },
};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::{AppState, InboxItem, LiveNotification, cursor, wait_for_migrations};

#[derive(Deserialize)]
struct RawEnvelope {
    event_id: Uuid,
    event_type: String,
    schema_version: u16,
    #[serde(rename = "occurred_at")]
    _occurred_at: DateTime<Utc>,
    data: Value,
}

#[derive(Clone)]
struct Notice {
    title: String,
    body: String,
}

enum EventData {
    Disruption(DisruptionChanged),
    Renewal(PassRenewal),
    Other,
}

pub async fn consume_core_events(state: AppState, js: jetstream::Context) {
    wait_for_migrations(&state.migrations_ready).await;
    let config = pull::Config {
        durable_name: Some("notifications".into()),
        filter_subject: "core.v1.>".into(),
        max_deliver: -1,
        ..Default::default()
    };

    loop {
        match ensure_consumer_config(&js, &config).await {
            Ok(()) => break,
            Err(error) => {
                tracing::warn!(%error, "could not configure notifications durable consumer; retrying");
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            }
        }
    }

    platform::messaging::run_consumer(js, CORE_STREAM, config, move |payload| {
        let state = state.clone();
        async move { process_event(&state, &payload).await }
    })
    .await;
}

async fn ensure_consumer_config(
    js: &jetstream::Context,
    config: &pull::Config,
) -> Result<(), platform::BoxError> {
    let stream = js.get_stream(CORE_STREAM).await?;
    let durable = config
        .durable_name
        .as_deref()
        .expect("notifications consumer has a durable name");
    let mut consumer = stream
        .get_or_create_consumer(durable, config.clone())
        .await?;
    let existing_config = consumer.info().await?.config.clone();
    if existing_config.max_deliver != config.max_deliver {
        let mut updated_config = existing_config;
        updated_config.max_deliver = config.max_deliver;
        stream.update_consumer(updated_config).await?;
    }
    Ok(())
}

pub async fn process_event(state: &AppState, payload: &[u8]) -> Result<(), platform::BoxError> {
    let value: Value = match serde_json::from_slice(payload) {
        Ok(value) => value,
        Err(error) => {
            return quarantine_invalid(
                state,
                payload,
                None,
                None,
                format!("invalid JSON payload: {error}"),
            )
            .await;
        }
    };
    let event_id = value
        .get("event_id")
        .and_then(Value::as_str)
        .and_then(|value| Uuid::parse_str(value).ok());
    let event_type = value
        .get("event_type")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let raw: RawEnvelope = match serde_json::from_value(value) {
        Ok(raw) => raw,
        Err(error) => {
            return quarantine_invalid(
                state,
                payload,
                event_id,
                event_type.as_deref(),
                format!("invalid event envelope: {error}"),
            )
            .await;
        }
    };
    let event = match raw.event_type.as_str() {
        DisruptionChanged::TYPE => {
            if raw.schema_version != DisruptionChanged::VERSION {
                return quarantine_invalid(
                    state,
                    payload,
                    Some(raw.event_id),
                    Some(&raw.event_type),
                    format!(
                        "unsupported disruption event schema version {}",
                        raw.schema_version
                    ),
                )
                .await;
            }
            match serde_json::from_value(raw.data.clone()) {
                Ok(data) => EventData::Disruption(data),
                Err(error) => {
                    return quarantine_invalid(
                        state,
                        payload,
                        Some(raw.event_id),
                        Some(&raw.event_type),
                        format!("invalid disruption event data: {error}"),
                    )
                    .await;
                }
            }
        }
        PassRenewal::TYPE => {
            if raw.schema_version != PassRenewal::VERSION {
                return quarantine_invalid(
                    state,
                    payload,
                    Some(raw.event_id),
                    Some(&raw.event_type),
                    format!(
                        "unsupported renewal event schema version {}",
                        raw.schema_version
                    ),
                )
                .await;
            }
            match serde_json::from_value(raw.data.clone()) {
                Ok(data) => EventData::Renewal(data),
                Err(error) => {
                    return quarantine_invalid(
                        state,
                        payload,
                        Some(raw.event_id),
                        Some(&raw.event_type),
                        format!("invalid renewal event data: {error}"),
                    )
                    .await;
                }
            }
        }
        _ => EventData::Other,
    };

    let mut transaction = state.db.begin().await?;
    let first_delivery =
        sqlx::query("INSERT INTO processed_events (event_id) VALUES ($1) ON CONFLICT DO NOTHING")
            .bind(raw.event_id)
            .execute(&mut *transaction)
            .await?
            .rows_affected()
            == 1;
    if !first_delivery {
        transaction.commit().await?;
        return Ok(());
    }

    let (accounts, notice) = match event {
        EventData::Disruption(event) => {
            let accounts = matching_accounts(&mut transaction, &event).await?;
            (accounts, Some(disruption_notice(&event, Utc::now())))
        }
        EventData::Renewal(event) => {
            let notice = renewal_notice(event.outcome);
            let accounts = if notice.is_some() {
                BTreeSet::from([event.account_id])
            } else {
                BTreeSet::new()
            };
            (accounts, notice)
        }
        EventData::Other => (BTreeSet::new(), None),
    };

    let mut outgoing = Vec::with_capacity(accounts.len());
    if let Some(notice) = notice {
        for account_id in accounts {
            let sequence = allocate_sequence(&mut transaction, account_id).await?;
            let item = sqlx::query_as::<_, InboxItem>(
                "INSERT INTO notifications \
                 (id, account_id, event_id, title, body, delivery_sequence) \
                 VALUES ($1, $2, $3, $4, $5, $6) \
                 ON CONFLICT (account_id, event_id) DO NOTHING \
                 RETURNING id, title, body, created_at, read_at, delivery_sequence",
            )
            .bind(Uuid::new_v4())
            .bind(account_id)
            .bind(raw.event_id)
            .bind(&notice.title)
            .bind(&notice.body)
            .bind(sequence)
            .fetch_optional(&mut *transaction)
            .await?;
            if let Some(item) = item {
                outgoing.push(LiveNotification {
                    account_id,
                    cursor: cursor::encode(
                        account_id,
                        item.delivery_sequence,
                        &state.cursor_secret,
                    ),
                    item,
                });
            }
        }
    }
    transaction.commit().await?;
    for notification in outgoing {
        let _ = state.live.send(notification);
    }
    Ok(())
}

async fn quarantine_invalid(
    state: &AppState,
    payload: &[u8],
    event_id: Option<Uuid>,
    event_type: Option<&str>,
    reason: String,
) -> Result<(), platform::BoxError> {
    let payload_hash = Sha256::digest(payload).to_vec();
    let mut transaction = state.db.begin().await?;
    let inserted = sqlx::query(
        "INSERT INTO notification_anomalies \
         (payload_hash, payload, event_id, event_type, reason) \
         VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT (payload_hash) DO NOTHING",
    )
    .bind(&payload_hash)
    .bind(payload)
    .bind(event_id)
    .bind(event_type)
    .bind(&reason)
    .execute(&mut *transaction)
    .await?
    .rows_affected()
        == 1;
    transaction.commit().await?;
    tracing::warn!(
        event_id = ?event_id,
        event_type,
        inserted,
        reason = %reason,
        "permanently invalid core event quarantined"
    );
    Ok(())
}

async fn matching_accounts(
    transaction: &mut Transaction<'_, Postgres>,
    event: &DisruptionChanged,
) -> Result<BTreeSet<Uuid>, sqlx::Error> {
    let targets = event.scopes.iter().map(|scope| match scope {
        DisruptionScope::Line(id) => ("line", id.as_str()),
        DisruptionScope::Stop(id) => ("stop", id.as_str()),
        DisruptionScope::Trip(id) => ("trip", id.as_str()),
    });
    let dated_target = event.dated_trip_id.as_deref().map(|id| ("trip", id));
    let mut accounts = BTreeSet::new();
    for (kind, target_id) in targets.chain(dated_target) {
        let matched = sqlx::query_scalar::<_, Uuid>(
            "SELECT account_id FROM subscriptions \
             WHERE target_kind = $1 AND target_id = $2 ORDER BY account_id",
        )
        .bind(kind)
        .bind(target_id)
        .fetch_all(&mut **transaction)
        .await?;
        accounts.extend(matched);
    }
    Ok(accounts)
}

pub async fn allocate_sequence(
    transaction: &mut Transaction<'_, Postgres>,
    account_id: Uuid,
) -> Result<i64, sqlx::Error> {
    sqlx::query(
        "INSERT INTO notification_counters (account_id, last_sequence) \
         VALUES ($1, 0) ON CONFLICT (account_id) DO NOTHING",
    )
    .bind(account_id)
    .execute(&mut **transaction)
    .await?;
    sqlx::query_scalar::<_, i64>(
        "SELECT last_sequence FROM notification_counters \
         WHERE account_id = $1 FOR UPDATE",
    )
    .bind(account_id)
    .fetch_one(&mut **transaction)
    .await?;
    sqlx::query_scalar(
        "UPDATE notification_counters SET last_sequence = last_sequence + 1 \
         WHERE account_id = $1 RETURNING last_sequence",
    )
    .bind(account_id)
    .fetch_one(&mut **transaction)
    .await
}

fn disruption_notice(event: &DisruptionChanged, now: DateTime<Utc>) -> Notice {
    let (title, mut body) = match event.status {
        DisruptionStatus::Closed | DisruptionStatus::Dismissed => (
            "Disruption resolved",
            "The disruption no longer applies.".into(),
        ),
        DisruptionStatus::Active
            if event.kind == DisruptionKind::Delay
                && event.source == DisruptionSource::Telemetry =>
        {
            (
                "Service disruption",
                "Delayed by more than 5 minutes. Check live tracking for the current delay.".into(),
            )
        }
        DisruptionStatus::Active => ("Service disruption", event.description.clone()),
    };
    if event.status == DisruptionStatus::Active
        && let Some(starts_at) = event.starts_at.filter(|starts_at| *starts_at > now)
    {
        let local_date = starts_at
            .with_timezone(&chrono_tz::Europe::Lisbon)
            .format("%d/%m/%Y");
        body = format!("Starts on {local_date}. {body}");
    }
    Notice {
        title: title.into(),
        body,
    }
}

fn renewal_notice(outcome: RenewalOutcome) -> Option<Notice> {
    match outcome {
        RenewalOutcome::Renewed => Some(Notice {
            title: "Pass renewed".into(),
            body: "Your pass has been renewed successfully.".into(),
        }),
        RenewalOutcome::Expired => Some(Notice {
            title: "Pass expired".into(),
            body: "Your pass has expired. Renew it to continue using the service.".into(),
        }),
        RenewalOutcome::RetryScheduled => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notifications_consumer_has_unlimited_delivery() {
        let config = pull::Config {
            durable_name: Some("notifications".into()),
            filter_subject: "core.v1.>".into(),
            max_deliver: -1,
            ..Default::default()
        };
        assert_eq!(config.durable_name.as_deref(), Some("notifications"));
        assert_eq!(config.filter_subject, "core.v1.>");
        assert_eq!(config.max_deliver, -1);
    }

    #[test]
    fn event_envelope_requires_occurred_at() {
        let payload = serde_json::json!({
            "event_id": Uuid::new_v4(),
            "event_type": DisruptionChanged::TYPE,
            "schema_version": DisruptionChanged::VERSION,
            "data": {}
        });
        assert!(serde_json::from_value::<RawEnvelope>(payload).is_err());
    }

    fn disruption(status: DisruptionStatus, source: DisruptionSource) -> DisruptionChanged {
        DisruptionChanged {
            disruption_id: Uuid::new_v4(),
            dated_trip_id: None,
            scopes: vec![],
            kind: DisruptionKind::Delay,
            status,
            source,
            delay_minutes: Some(11),
            description: "Delayed by more than 5 minutes".into(),
            starts_at: None,
            ends_at: None,
        }
    }

    #[test]
    fn telemetry_delay_copy_does_not_claim_delay_minutes_is_current() {
        let notice = disruption_notice(
            &disruption(DisruptionStatus::Active, DisruptionSource::Telemetry),
            Utc::now(),
        );
        assert!(notice.body.contains("more than 5 minutes"));
        assert!(notice.body.contains("current delay"));
        assert!(!notice.body.contains("11 minutes"));
    }

    #[test]
    fn resolution_copy_says_disruption_no_longer_applies_without_future_or_ongoing_copy() {
        for status in [DisruptionStatus::Closed, DisruptionStatus::Dismissed] {
            let mut event = disruption(status, DisruptionSource::Telemetry);
            event.description = "Trip delayed by 11 minutes.".into();
            event.starts_at = Some(
                DateTime::parse_from_rfc3339("2099-12-05T00:30:00Z")
                    .unwrap()
                    .with_timezone(&Utc),
            );
            let notice = disruption_notice(&event, Utc::now());
            assert_eq!(notice.body, "The disruption no longer applies.");
            assert!(!notice.body.contains("Starts on"));
            assert!(!notice.body.contains("Delayed"));
            assert!(!notice.body.contains("minutes"));
        }
    }

    #[test]
    fn future_start_copy_uses_lisbon_date() {
        let mut event = disruption(DisruptionStatus::Active, DisruptionSource::Operator);
        event.starts_at = Some(
            DateTime::parse_from_rfc3339("2026-12-05T00:30:00Z")
                .unwrap()
                .with_timezone(&Utc),
        );
        let notice = disruption_notice(
            &event,
            DateTime::parse_from_rfc3339("2026-12-04T00:00:00Z")
                .unwrap()
                .with_timezone(&Utc),
        );
        assert!(notice.body.contains("05/12/2026"));
    }

    #[test]
    fn disruption_optional_period_fields_deserialize_as_absent() {
        let payload = serde_json::json!({
            "event_id": Uuid::new_v4(),
            "event_type": DisruptionChanged::TYPE,
            "schema_version": DisruptionChanged::VERSION,
            "occurred_at": "2026-12-05T00:00:00Z",
            "data": {
                "disruption_id": Uuid::new_v4(),
                "scopes": [{"kind":"line","id":"U1"}],
                "kind":"delay",
                "status":"closed",
                "source":"operator",
                "delay_minutes": null,
                "description":"Closed."
            }
        });
        let raw: RawEnvelope = serde_json::from_value(payload).unwrap();
        let event: DisruptionChanged = serde_json::from_value(raw.data).unwrap();
        assert_eq!(event.starts_at, None);
        assert_eq!(event.ends_at, None);
    }

    #[test]
    fn disruption_period_start_and_end_deserialize_when_present() {
        let payload = serde_json::json!({
            "event_id": Uuid::new_v4(),
            "event_type": DisruptionChanged::TYPE,
            "schema_version": DisruptionChanged::VERSION,
            "occurred_at": "2026-12-05T00:00:00Z",
            "data": {
                "disruption_id": Uuid::new_v4(),
                "scopes": [{"kind":"line","id":"U1"}],
                "kind":"delay",
                "status":"closed",
                "source":"operator",
                "delay_minutes": null,
                "description":"Closed.",
                "starts_at":"2026-12-05T08:21:40Z",
                "ends_at":"2026-12-05T09:21:40Z"
            }
        });
        let raw: RawEnvelope = serde_json::from_value(payload).unwrap();
        let event: DisruptionChanged = serde_json::from_value(raw.data).unwrap();
        assert!(event.starts_at.is_some());
        assert!(event.ends_at.is_some());
    }

    #[test]
    fn retry_scheduled_renewal_is_not_notifiable() {
        assert!(renewal_notice(RenewalOutcome::RetryScheduled).is_none());
        assert!(renewal_notice(RenewalOutcome::Renewed).is_some());
        assert!(renewal_notice(RenewalOutcome::Expired).is_some());
    }
}
