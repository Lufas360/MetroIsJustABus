//! The audit log (feature 013; FR-41, FR-46): the sink that persists security events in the
//! caller's transaction, the fingerprint of an attempted email, and the administrator's read
//! route. Specified in `specs/013-audit-and-history/`.

use std::{
    collections::HashMap,
    sync::{Mutex, PoisonError},
};

use axum::{
    Json,
    extract::{Query, State},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, SecondsFormat, Utc};
use chrono_tz::Europe::Lisbon;
use contracts::{
    audit::{
        AUDIT_FILTER_MAX_LENGTH, AUDIT_PAGE_DEFAULT_LIMIT, AUDIT_PAGE_MAX_LIMIT, AuditActor,
        AuditEntryItem, AuditPage, AuditSubject,
    },
    auth::{NetworkEditSummary, Role, SecurityEvent, SecurityEventKind},
};
use futures::future::BoxFuture;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use sqlx::{PgConnection, Postgres, QueryBuilder, Row};
use uuid::Uuid;

use crate::{
    AppState,
    accounts::{internal_error, role_name},
    http::{database_unavailable, invalid_request},
    ratelimit::DEFAULT_WINDOW_SECONDS,
    security_events::{SecurityEventSink, emit_event, format_line, kind_name},
};

/// Prefix of every email fingerprint, so a fingerprint is never mistaken for an id.
pub const FINGERPRINT_PREFIX: &str = "email#";
/// Hex characters kept from the HMAC: 16 bytes.
const FINGERPRINT_HEX_CHARS: usize = 32;

/// Keyed fingerprint of the attempted email of a failed sign-in (AUD-013, research R3).
///
/// `limiter_key` is the trimmed, lower-cased, length-bounded email the rate limiter already
/// uses, so every spelling of one email gives the same value and the typed text never reaches
/// the audit log. Without `secret` the value cannot be matched against a list of emails.
pub fn email_fingerprint(secret: &[u8], limiter_key: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("HMAC accepts any key length");
    mac.update(limiter_key.as_bytes());
    let hex: String = mac
        .finalize()
        .into_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{FINGERPRINT_PREFIX}{}", &hex[..FINGERPRINT_HEX_CHARS])
}

/// What an entry's actor is, derived from the event (data-model "Rows by kind").
fn actor_kind(event: &SecurityEvent) -> &'static str {
    match (&event.actor, event.kind) {
        (None, _) => "system",
        (Some(_), SecurityEventKind::SignInFailed | SecurityEventKind::SignInThrottled) => {
            "email_fingerprint"
        }
        (Some(_), _) => "account",
    }
}

/// What an entry's subject is, derived from the event kind. A network edit's kind does not say
/// which item kind it is about; [`subject_kind_of`] reads that from its summary.
fn subject_kind(kind: SecurityEventKind) -> &'static str {
    match kind {
        // 012 (OCC-014): a capacity change is about the bus, a device.
        SecurityEventKind::DeviceRegistered
        | SecurityEventKind::DeviceDisabled
        | SecurityEventKind::BusCapacityChanged => "device",
        SecurityEventKind::DeviceKeyIssued | SecurityEventKind::DeviceKeyRevoked => "device_key",
        SecurityEventKind::DisruptionCreated
        | SecurityEventKind::DisruptionEdited
        | SecurityEventKind::DisruptionClosed
        | SecurityEventKind::DisruptionDismissed => "disruption",
        SecurityEventKind::NetworkItemCreated
        | SecurityEventKind::NetworkItemEdited
        | SecurityEventKind::NetworkItemRetired => "network_item",
        SecurityEventKind::TicketTypeCreated | SecurityEventKind::TicketTypeEdited => "ticket_type",
        SecurityEventKind::TicketVoided => "ticket",
        SecurityEventKind::SignIn
        | SecurityEventKind::SignInFailed
        | SecurityEventKind::SignInThrottled
        | SecurityEventKind::PasswordChanged
        | SecurityEventKind::AccountCreated
        | SecurityEventKind::AccountDisabled
        | SecurityEventKind::StaffPasswordSet => "account",
    }
}

/// [`subject_kind`], with a network edit's item kind taken from its summary (005 research R8).
fn subject_kind_of(event: &SecurityEvent) -> &'static str {
    match subject_kind(event.kind) {
        "network_item" => event
            .after
            .as_ref()
            .and_then(|after| serde_json::from_value::<NetworkEditSummary>(after.clone()).ok())
            .map_or("network_item", |summary| summary.item_kind.as_str()),
        kind => kind,
    }
}

/// Start of the throttling window `at` falls in: the limiter's window, aligned to the epoch
/// (AUD-014, research R7).
pub fn throttle_bucket(at: DateTime<Utc>) -> i64 {
    at.timestamp().div_euclid(DEFAULT_WINDOW_SECONDS as i64)
}

/// At most one `sign_in_throttled` entry exists per fingerprint per window; the database
/// refuses a second insert with the same key.
fn dedupe_key(event: &SecurityEvent) -> Option<String> {
    match (event.kind, &event.actor) {
        (SecurityEventKind::SignInThrottled, Some(fingerprint)) => Some(format!(
            "throttled:{fingerprint}:{}",
            throttle_bucket(event.occurred_at)
        )),
        _ => None,
    }
}

/// Writes each event into `audit_log` on the connection it is given, so an entry commits or
/// rolls back with the change it describes (AUD-003, AUD-004). It then writes the same
/// structured log line the log-only sink wrote before.
pub struct PgAuditSink;

impl SecurityEventSink for PgAuditSink {
    fn record<'a>(
        &'a self,
        conn: &'a mut PgConnection,
        event: SecurityEvent,
    ) -> BoxFuture<'a, Result<(), sqlx::Error>> {
        Box::pin(async move {
            let subject_kind = event.subject.as_ref().map(|_| subject_kind_of(&event));
            // `before` and `after` go in as text and are cast, which needs no JSON feature of
            // the database driver.
            let json_text =
                |value: &Option<serde_json::Value>| value.as_ref().map(|v| v.to_string());
            sqlx::query(
                "INSERT INTO audit_log
                    (occurred_at, kind, actor_kind, actor_id, actor_role, subject_kind,
                     subject_id, before, after, address, dedupe_key)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, ($8::text)::jsonb, ($9::text)::jsonb, $10, $11)
                 ON CONFLICT (dedupe_key) DO NOTHING",
            )
            .bind(event.occurred_at)
            .bind(kind_name(event.kind))
            .bind(actor_kind(&event))
            .bind(event.actor.as_deref())
            .bind(event.actor_role.map(role_name))
            .bind(subject_kind)
            .bind(event.subject.as_deref())
            .bind(json_text(&event.before))
            .bind(json_text(&event.after))
            .bind(event.address.as_deref())
            .bind(dedupe_key(&event))
            .execute(&mut *conn)
            .await?;
            tracing::info!(target: "security", "{}", format_line(&event));
            Ok(())
        })
    }
}

/// The filters and paging of `GET /api/v1/admin/audit`, validated (AUD-007).
#[derive(Debug, Default, PartialEq)]
pub struct AuditQuery {
    pub actor: Option<String>,
    pub subject: Option<String>,
    pub kind: Option<SecurityEventKind>,
    /// Inclusive.
    pub from: Option<DateTime<Utc>>,
    /// Exclusive.
    pub to: Option<DateTime<Utc>>,
    pub limit: u32,
    /// Only entries older than this id.
    pub before_id: Option<i64>,
}

/// Parses the query string. An unknown or repeated parameter and every invalid value is
/// refused with a message naming the parameter: an audit query that silently ignores a typo
/// would show everything and look like an answer.
pub fn parse_query(pairs: &[(String, String)]) -> Result<AuditQuery, String> {
    let mut parsed = AuditQuery {
        limit: AUDIT_PAGE_DEFAULT_LIMIT,
        ..AuditQuery::default()
    };
    let mut seen: Vec<&str> = Vec::new();
    for (name, value) in pairs {
        if seen.contains(&name.as_str()) {
            return Err(format!("{name} was given more than once"));
        }
        seen.push(name);
        match name.as_str() {
            "actor" => parsed.actor = Some(identifier("actor", value)?),
            "subject" => parsed.subject = Some(identifier("subject", value)?),
            "kind" => {
                parsed.kind = Some(
                    serde_json::from_value(serde_json::Value::String(value.clone()))
                        .map_err(|_| "kind is not a known kind of audit entry".to_owned())?,
                )
            }
            "from" => parsed.from = Some(instant("from", value)?),
            "to" => parsed.to = Some(instant("to", value)?),
            "limit" => parsed.limit = limit(value)?,
            "cursor" => parsed.before_id = Some(decode_cursor(value)?),
            other => return Err(format!("{other} is not a filter of the audit log")),
        }
    }
    if let (Some(from), Some(to)) = (parsed.from, parsed.to)
        && to <= from
    {
        return Err("to must be later than from".to_owned());
    }
    Ok(parsed)
}

fn identifier(name: &str, value: &str) -> Result<String, String> {
    if value.is_empty() || value.len() > AUDIT_FILTER_MAX_LENGTH {
        return Err(format!(
            "{name} must be 1 to {AUDIT_FILTER_MAX_LENGTH} characters"
        ));
    }
    Ok(value.to_owned())
}

/// RFC 3339 with an offset. A `+` in a query string arrives as a space, and RFC 3339 has no
/// spaces, so a space is read as the `+` of an offset that was not percent-encoded.
pub(crate) fn instant(name: &str, value: &str) -> Result<DateTime<Utc>, String> {
    DateTime::parse_from_rfc3339(&value.replace(' ', "+"))
        .map(|at| at.with_timezone(&Utc))
        .map_err(|_| format!("{name} must be an RFC 3339 time with an offset"))
}

fn limit(value: &str) -> Result<u32, String> {
    match value.parse::<u32>() {
        Ok(n) if (1..=AUDIT_PAGE_MAX_LIMIT).contains(&n) => Ok(n),
        _ => Err(format!(
            "limit must be a whole number from 1 to {AUDIT_PAGE_MAX_LIMIT}"
        )),
    }
}

/// The cursor is the id of the last entry of a page, as unpadded URL-safe base64 of its
/// decimal text. It is opaque to callers; one the server did not issue is refused.
pub fn encode_cursor(id: i64) -> String {
    URL_SAFE_NO_PAD.encode(id.to_string())
}

pub fn decode_cursor(cursor: &str) -> Result<i64, String> {
    let refused = || "cursor is not one issued by this server".to_owned();
    let bytes = URL_SAFE_NO_PAD.decode(cursor).map_err(|_| refused())?;
    let id = std::str::from_utf8(&bytes)
        .ok()
        .and_then(|text| text.parse::<i64>().ok())
        .filter(|id| *id > 0)
        .ok_or_else(refused)?;
    // Only the canonical spelling is accepted, so one id has one cursor.
    (encode_cursor(id) == cursor)
        .then_some(id)
        .ok_or_else(refused)
}

/// The instant with the Europe/Lisbon offset in force then (NFR-11), to the second.
pub fn local_time(at: DateTime<Utc>) -> String {
    at.with_timezone(&Lisbon)
        .to_rfc3339_opts(SecondsFormat::Secs, false)
}

fn staff_role(role: &str) -> bool {
    matches!(role, "operator" | "admin")
}

const AUDIT_SELECT: &str = "SELECT a.id, a.occurred_at, a.kind, a.actor_kind, a.actor_id,
        a.actor_role, a.subject_kind, a.subject_id, a.before::text AS before_text,
        a.after::text AS after_text, a.address,
        CASE WHEN aa.role IN ('operator', 'admin') THEN aa.email END AS actor_account_label,
        ad.name AS actor_device_label,
        CASE WHEN sa.role IN ('operator', 'admin') THEN sa.email END AS subject_account_label,
        sd.name AS subject_device_label
    FROM audit_log a
    LEFT JOIN accounts aa ON a.actor_kind = 'account'
        AND aa.id = (CASE WHEN a.actor_kind = 'account' THEN a.actor_id::uuid END)
    LEFT JOIN devices ad ON a.actor_kind = 'device' AND ad.id = a.actor_id
    LEFT JOIN accounts sa ON a.subject_kind = 'account'
        AND sa.id = (CASE WHEN a.subject_kind = 'account' THEN a.subject_id::uuid END)
    LEFT JOIN devices sd ON a.subject_kind = 'device' AND sd.id = a.subject_id
    WHERE TRUE";

fn item_from(row: &sqlx::postgres::PgRow) -> Result<AuditEntryItem, sqlx::Error> {
    let occurred_at: DateTime<Utc> = row.try_get("occurred_at")?;
    let kind_text: String = row.try_get("kind")?;
    let kind: SecurityEventKind = serde_json::from_value(serde_json::Value::String(kind_text))
        .map_err(|cause| sqlx::Error::Decode(Box::new(cause)))?;
    let actor_kind: String = row.try_get("actor_kind")?;
    let actor_role: Option<String> = row.try_get("actor_role")?;
    let role = actor_role.as_deref().and_then(|text| match text {
        "passenger" => Some(Role::Passenger),
        "operator" => Some(Role::Operator),
        "admin" => Some(Role::Admin),
        _ => None,
    });
    let actor_label = match actor_kind.as_str() {
        "account" => row.try_get("actor_account_label")?,
        "device" => row.try_get("actor_device_label")?,
        _ => None,
    };
    let subject = match (
        row.try_get::<Option<String>, _>("subject_kind")?,
        row.try_get::<Option<String>, _>("subject_id")?,
    ) {
        (Some(kind), Some(id)) => {
            let label = match kind.as_str() {
                "account" => row.try_get("subject_account_label")?,
                "device" => row.try_get("subject_device_label")?,
                _ => None,
            };
            Some(AuditSubject { kind, id, label })
        }
        _ => None,
    };
    let json = |column: &str| -> Result<Option<serde_json::Value>, sqlx::Error> {
        row.try_get::<Option<String>, _>(column)?
            .map(|text| serde_json::from_str(&text))
            .transpose()
            .map_err(|cause| sqlx::Error::Decode(Box::new(cause)))
    };
    let address: Option<String> = row.try_get("address")?;
    Ok(AuditEntryItem {
        id: row.try_get("id")?,
        occurred_at,
        occurred_at_local: local_time(occurred_at),
        kind,
        actor: AuditActor {
            kind: actor_kind,
            id: row.try_get("actor_id")?,
            role,
            label: actor_label,
        },
        subject,
        before: json("before_text")?,
        after: json("after_text")?,
        // The table already refuses an address on a row that is not staff made; this keeps the
        // response to the same rule even for a row written some other way.
        address: address.filter(|_| actor_role.as_deref().is_some_and(staff_role)),
    })
}

/// `GET /api/v1/admin/audit`: newest first, filtered and paged (AUD-007 to AUD-009). The
/// access table already restricts it to administrators (AUD-008).
pub async fn list_audit(
    State(state): State<AppState>,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let query = match parse_query(&pairs) {
        Ok(query) => query,
        Err(message) => return invalid_request(&message),
    };
    let mut sql = QueryBuilder::<Postgres>::new(AUDIT_SELECT);
    if let Some(actor) = &query.actor {
        sql.push(" AND a.actor_id = ").push_bind(actor.clone());
    }
    if let Some(subject) = &query.subject {
        sql.push(" AND a.subject_id = ").push_bind(subject.clone());
    }
    if let Some(kind) = query.kind {
        sql.push(" AND a.kind = ").push_bind(kind_name(kind));
    }
    if let Some(from) = query.from {
        sql.push(" AND a.occurred_at >= ").push_bind(from);
    }
    if let Some(to) = query.to {
        sql.push(" AND a.occurred_at < ").push_bind(to);
    }
    if let Some(id) = query.before_id {
        sql.push(" AND a.id < ").push_bind(id);
    }
    // One more than asked for tells whether another page follows.
    sql.push(" ORDER BY a.id DESC LIMIT ")
        .push_bind(i64::from(query.limit) + 1);

    let rows = match sql.build().fetch_all(&state.db).await {
        Ok(rows) => rows,
        Err(cause) => return database_unavailable(&cause),
    };
    let mut items = Vec::with_capacity(rows.len());
    for row in &rows {
        match item_from(row) {
            Ok(item) => items.push(item),
            Err(cause) => {
                tracing::error!(error = %cause, "cannot read an audit entry");
                return internal_error();
            }
        }
    }
    let next_cursor = if items.len() > query.limit as usize {
        items.truncate(query.limit as usize);
        items.last().map(|item| encode_cursor(item.id))
    } else {
        None
    };
    Json(AuditPage { items, next_cursor }).into_response()
}

/// The most fingerprints the gate remembers; like the limiter, it drops what it no longer
/// needs and never grows without bound.
const MAX_GATE_KEYS: usize = 100_000;

pub type AuditClock = Box<dyn Fn() -> DateTime<Utc> + Send + Sync>;

/// Stops a flood of rate-limited sign-ins from turning into one database write per refusal
/// (AUD-014, research R7): it says "first" once per fingerprint per window. It is memory only.
/// The unique dedupe key in the table is what keeps the rule correct across restarts and
/// concurrent requests.
pub struct ThrottleGate {
    clock: AuditClock,
    last_bucket: Mutex<HashMap<String, i64>>,
}

impl ThrottleGate {
    pub fn new() -> Self {
        Self::with_clock(Box::new(Utc::now))
    }

    /// For tests that move time from one window to the next.
    pub fn with_clock(clock: AuditClock) -> Self {
        Self {
            clock,
            last_bucket: Mutex::default(),
        }
    }

    /// `Some(now)` the first time `fingerprint` is seen in the current window, `None` after.
    pub fn first_in_bucket(&self, fingerprint: &str) -> Option<DateTime<Utc>> {
        let now = (self.clock)();
        let bucket = throttle_bucket(now);
        let mut seen = self
            .last_bucket
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if seen.get(fingerprint) == Some(&bucket) {
            return None;
        }
        if seen.len() >= MAX_GATE_KEYS && !seen.contains_key(fingerprint) {
            seen.retain(|_, kept| *kept == bucket);
            if seen.len() >= MAX_GATE_KEYS {
                seen.clear();
            }
        }
        seen.insert(fingerprint.to_owned(), bucket);
        Some(now)
    }

    /// Lets the next refusal in this window try again, after an entry could not be stored.
    fn forget(&self, fingerprint: &str) {
        self.last_bucket
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(fingerprint);
    }
}

impl Default for ThrottleGate {
    fn default() -> Self {
        Self::new()
    }
}

/// Records `sign_in_throttled` the first time `fingerprint` is refused by the rate limit in a
/// window, in a short transaction of its own. Nothing here can change the caller's answer: the
/// refusal is `429` whether or not the entry is stored, and a failure is logged and retried by
/// the next refusal (AUD-014, research R7).
pub async fn record_throttled(state: &AppState, fingerprint: &str, account: Option<Uuid>) {
    let Some(at) = state.throttle.first_in_bucket(fingerprint) else {
        return;
    };
    let event = SecurityEvent::sign_in_throttled(fingerprint, account).at(at);
    let result = async {
        let mut tx = state.db.begin().await?;
        emit_event(state.events.as_ref(), &mut tx, event).await?;
        tx.commit().await
    }
    .await;
    if let Err(cause) = result {
        state.throttle.forget(fingerprint);
        tracing::error!(error = %cause, "cannot record a throttled sign-in");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use contracts::auth::Role;
    use std::sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    };
    use uuid::Uuid;

    const SECRET: &[u8] = b"a-test-audit-secret-of-at-least-32-bytes";

    #[test]
    fn a_fingerprint_is_the_prefix_and_32_hex_characters() {
        let value = email_fingerprint(SECRET, "someone@example.com");
        assert_eq!(value.len(), FINGERPRINT_PREFIX.len() + 32);
        assert!(value.starts_with("email#"));
        assert!(
            value["email#".len()..]
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
    }

    #[test]
    fn the_same_email_always_gives_the_same_fingerprint() {
        assert_eq!(
            email_fingerprint(SECRET, "a@b.c"),
            email_fingerprint(SECRET, "a@b.c")
        );
    }

    #[test]
    fn different_emails_and_different_secrets_give_different_fingerprints() {
        assert_ne!(
            email_fingerprint(SECRET, "a@b.c"),
            email_fingerprint(SECRET, "a@b.d")
        );
        assert_ne!(
            email_fingerprint(SECRET, "a@b.c"),
            email_fingerprint(b"another-secret-that-is-long-enough!!", "a@b.c")
        );
    }

    #[test]
    fn a_fingerprint_never_contains_the_input() {
        for input in ["someone@example.com", "hunter2-my-password", "x"] {
            let value = email_fingerprint(SECRET, input);
            assert!(!value.contains(input), "{input}");
            assert!(!value.contains('@'), "{input}");
        }
    }

    #[test]
    fn the_actor_kind_follows_the_event() {
        let id = Uuid::from_u128(1);
        assert_eq!(
            actor_kind(&SecurityEvent::sign_in(id, Role::Passenger)),
            "account"
        );
        assert_eq!(
            actor_kind(&SecurityEvent::sign_in_failed("email#00", None)),
            "email_fingerprint"
        );
        assert_eq!(
            actor_kind(&SecurityEvent::sign_in_throttled("email#00", None)),
            "email_fingerprint"
        );
        assert_eq!(
            actor_kind(&SecurityEvent::account_created(None, id, Role::Admin)),
            "system"
        );
    }

    #[test]
    fn the_subject_kind_follows_the_event_kind() {
        use SecurityEventKind::*;
        for kind in [
            SignIn,
            SignInFailed,
            SignInThrottled,
            PasswordChanged,
            AccountCreated,
            AccountDisabled,
            StaffPasswordSet,
        ] {
            assert_eq!(subject_kind(kind), "account", "{kind:?}");
        }
        assert_eq!(subject_kind(DeviceRegistered), "device");
        assert_eq!(subject_kind(DeviceDisabled), "device");
        assert_eq!(subject_kind(BusCapacityChanged), "device");
        assert_eq!(subject_kind(TicketTypeCreated), "ticket_type");
        assert_eq!(subject_kind(TicketTypeEdited), "ticket_type");
        assert_eq!(subject_kind(TicketVoided), "ticket");
        assert_eq!(subject_kind(DeviceKeyIssued), "device_key");
        assert_eq!(subject_kind(DeviceKeyRevoked), "device_key");
        for kind in [
            DisruptionCreated,
            DisruptionEdited,
            DisruptionClosed,
            DisruptionDismissed,
        ] {
            assert_eq!(subject_kind(kind), "disruption", "{kind:?}");
        }
    }

    #[test]
    fn a_network_edit_takes_its_subject_kind_from_its_summary() {
        use contracts::auth::{NetworkEditSummary, NetworkItemKind};
        let summary = |item_kind| NetworkEditSummary {
            item_kind,
            edit_id: 1,
            fields: vec!["name".into()],
            sha256: String::new(),
        };
        let id = Uuid::from_u128(1);
        for (item_kind, expected) in [
            (NetworkItemKind::Line, "line"),
            (NetworkItemKind::Stop, "stop"),
            (NetworkItemKind::Variant, "variant"),
            (NetworkItemKind::Timetable, "timetable"),
            (NetworkItemKind::Trip, "trip"),
        ] {
            let event =
                SecurityEvent::network_item_edited(id, Role::Operator, "x", &summary(item_kind));
            assert_eq!(subject_kind_of(&event), expected);
        }
    }

    #[test]
    fn the_throttle_bucket_is_the_epoch_aligned_limiter_window() {
        assert_eq!(DEFAULT_WINDOW_SECONDS, 900);
        let at = |seconds| Utc.timestamp_opt(seconds, 0).unwrap();
        assert_eq!(throttle_bucket(at(0)), 0);
        assert_eq!(throttle_bucket(at(899)), 0);
        assert_eq!(throttle_bucket(at(900)), 1);
        assert_eq!(throttle_bucket(at(1_800_000_000)), 2_000_000);
    }

    #[test]
    fn only_a_throttled_event_has_a_dedupe_key_and_it_names_the_window() {
        let at = Utc.timestamp_opt(1_800_000_123, 0).unwrap();
        let throttled = SecurityEvent::sign_in_throttled("email#abc", None).at(at);
        assert_eq!(
            dedupe_key(&throttled).as_deref(),
            Some("throttled:email#abc:2000000")
        );
        let later_in_window = SecurityEvent::sign_in_throttled("email#abc", None)
            .at(Utc.timestamp_opt(1_800_000_123 + 100, 0).unwrap());
        assert_eq!(dedupe_key(&later_in_window), dedupe_key(&throttled));
        let next_window = SecurityEvent::sign_in_throttled("email#abc", None)
            .at(Utc.timestamp_opt(1_800_000_900, 0).unwrap());
        assert_ne!(dedupe_key(&next_window), dedupe_key(&throttled));
        assert_eq!(
            dedupe_key(&SecurityEvent::sign_in_failed("email#abc", None).at(at)),
            None
        );
    }

    fn gate_at(seconds: &Arc<AtomicI64>) -> ThrottleGate {
        let seconds = Arc::clone(seconds);
        ThrottleGate::with_clock(Box::new(move || {
            Utc.timestamp_opt(seconds.load(Ordering::SeqCst), 0)
                .unwrap()
        }))
    }

    #[test]
    fn the_gate_says_first_once_per_fingerprint_per_window() {
        let clock = Arc::new(AtomicI64::new(1_800_000_000));
        let gate = gate_at(&clock);
        assert_eq!(
            gate.first_in_bucket("email#a").map(|at| at.timestamp()),
            Some(1_800_000_000)
        );
        assert_eq!(gate.first_in_bucket("email#a"), None);
        clock.store(1_800_000_899, Ordering::SeqCst);
        assert_eq!(gate.first_in_bucket("email#a"), None);
        // Another fingerprint is independent.
        assert!(gate.first_in_bucket("email#b").is_some());
        // The next window says first again.
        clock.store(1_800_000_900, Ordering::SeqCst);
        assert!(gate.first_in_bucket("email#a").is_some());
        assert_eq!(gate.first_in_bucket("email#a"), None);
    }

    #[test]
    fn a_forgotten_fingerprint_may_try_again_in_the_same_window() {
        let clock = Arc::new(AtomicI64::new(1_800_000_000));
        let gate = gate_at(&clock);
        assert!(gate.first_in_bucket("email#a").is_some());
        gate.forget("email#a");
        assert!(gate.first_in_bucket("email#a").is_some());
    }

    #[test]
    fn the_gate_never_remembers_more_than_its_bound() {
        let clock = Arc::new(AtomicI64::new(1_800_000_000));
        let gate = gate_at(&clock);
        let size = |gate: &ThrottleGate| gate.last_bucket.lock().unwrap().len();
        for n in 0..MAX_GATE_KEYS {
            gate.first_in_bucket(&format!("email#{n}"));
        }
        assert_eq!(size(&gate), MAX_GATE_KEYS);
        // Same window: nothing is stale, so a new fingerprint empties the map and is kept.
        assert!(gate.first_in_bucket("email#new").is_some());
        assert_eq!(size(&gate), 1);
    }

    #[test]
    fn a_full_gate_drops_what_an_earlier_window_left_behind() {
        let clock = Arc::new(AtomicI64::new(1_800_000_000));
        let gate = gate_at(&clock);
        let size = |gate: &ThrottleGate| gate.last_bucket.lock().unwrap().len();
        for n in 0..MAX_GATE_KEYS {
            gate.first_in_bucket(&format!("email#{n}"));
        }
        clock.store(1_800_000_900, Ordering::SeqCst);
        // Everything is from the earlier window, so only the new one survives.
        assert!(gate.first_in_bucket("email#later").is_some());
        assert_eq!(size(&gate), 1);
        assert_eq!(gate.first_in_bucket("email#later"), None);
    }
}

#[cfg(test)]
mod read_tests {
    use super::*;
    use chrono::TimeZone;

    fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
        items
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    fn refused(items: &[(&str, &str)]) -> String {
        parse_query(&pairs(items)).expect_err("must be refused")
    }

    #[test]
    fn no_filters_means_the_default_page_of_everything() {
        let query = parse_query(&[]).unwrap();
        assert_eq!(
            query,
            AuditQuery {
                limit: AUDIT_PAGE_DEFAULT_LIMIT,
                ..AuditQuery::default()
            }
        );
        assert_eq!(query.limit, 50);
    }

    #[test]
    fn every_filter_is_read() {
        let query = parse_query(&pairs(&[
            ("actor", "email#00ff"),
            ("subject", "bus-01"),
            ("kind", "device_key_revoked"),
            ("from", "2026-11-12T09:00:00Z"),
            ("to", "2026-11-12T11:00:00+01:00"),
            ("limit", "20"),
            ("cursor", &encode_cursor(77)),
        ]))
        .unwrap();
        assert_eq!(query.actor.as_deref(), Some("email#00ff"));
        assert_eq!(query.subject.as_deref(), Some("bus-01"));
        assert_eq!(query.kind, Some(SecurityEventKind::DeviceKeyRevoked));
        assert_eq!(
            query.from,
            Some(Utc.with_ymd_and_hms(2026, 11, 12, 9, 0, 0).unwrap())
        );
        assert_eq!(
            query.to,
            Some(Utc.with_ymd_and_hms(2026, 11, 12, 10, 0, 0).unwrap())
        );
        assert_eq!(query.limit, 20);
        assert_eq!(query.before_id, Some(77));
    }

    #[test]
    fn a_plus_that_arrived_as_a_space_is_read_as_the_offset_it_was() {
        let query = parse_query(&pairs(&[("from", "2026-11-12T09:00:00 01:00")])).unwrap();
        assert_eq!(
            query.from,
            Some(Utc.with_ymd_and_hms(2026, 11, 12, 8, 0, 0).unwrap())
        );
    }

    #[test]
    fn every_invalid_filter_names_its_parameter() {
        for (items, name) in [
            (vec![("kind", "made_up")], "kind"),
            (vec![("kind", "")], "kind"),
            (vec![("from", "yesterday")], "from"),
            (vec![("from", "2026-11-12T09:00:00")], "from"),
            (vec![("to", "2026-11-12")], "to"),
            (vec![("limit", "0")], "limit"),
            (vec![("limit", "201")], "limit"),
            (vec![("limit", "-1")], "limit"),
            (vec![("limit", "ten")], "limit"),
            (vec![("limit", "")], "limit"),
            (vec![("actor", "")], "actor"),
            (vec![("subject", "")], "subject"),
            (vec![("cursor", "!!!")], "cursor"),
            (vec![("cursor", "MQ==")], "cursor"),
            (vec![("colour", "red")], "colour"),
        ] {
            let message = refused(&items);
            assert!(message.contains(name), "{items:?}: {message}");
        }
        let long = "x".repeat(AUDIT_FILTER_MAX_LENGTH + 1);
        assert!(refused(&[("actor", &long)]).contains("actor"));
        assert!(refused(&[("subject", &long)]).contains("subject"));
        let longest = "x".repeat(AUDIT_FILTER_MAX_LENGTH);
        assert!(parse_query(&pairs(&[("actor", &longest)])).is_ok());
    }

    #[test]
    fn the_limit_bounds_are_inclusive() {
        assert_eq!(parse_query(&pairs(&[("limit", "1")])).unwrap().limit, 1);
        assert_eq!(parse_query(&pairs(&[("limit", "200")])).unwrap().limit, 200);
    }

    #[test]
    fn a_repeated_filter_is_refused() {
        let message = refused(&[("kind", "sign_in"), ("kind", "sign_in_failed")]);
        assert!(message.contains("kind"), "{message}");
    }

    #[test]
    fn to_must_be_later_than_from() {
        let message = refused(&[
            ("from", "2026-11-12T10:00:00Z"),
            ("to", "2026-11-12T10:00:00Z"),
        ]);
        assert!(message.contains("to"), "{message}");
        let message = refused(&[
            ("from", "2026-11-12T10:00:00Z"),
            ("to", "2026-11-12T09:59:59Z"),
        ]);
        assert!(message.contains("later"), "{message}");
        assert!(
            parse_query(&pairs(&[
                ("from", "2026-11-12T10:00:00Z"),
                ("to", "2026-11-12T10:00:01Z")
            ]))
            .is_ok()
        );
    }

    #[test]
    fn a_cursor_round_trips_and_only_the_server_spelling_is_accepted() {
        for id in [1_i64, 9, 1042, i64::MAX] {
            assert_eq!(decode_cursor(&encode_cursor(id)), Ok(id));
        }
        assert_eq!(encode_cursor(1041), "MTA0MQ");
        assert!(decode_cursor("").is_err());
        assert!(decode_cursor("MA").is_err(), "0 is not an id");
        assert!(decode_cursor(&URL_SAFE_NO_PAD.encode("-5")).is_err());
        assert!(decode_cursor(&URL_SAFE_NO_PAD.encode("12abc")).is_err());
        assert!(
            decode_cursor(&URL_SAFE_NO_PAD.encode("007")).is_err(),
            "not the canonical spelling"
        );
        assert!(decode_cursor(&URL_SAFE_NO_PAD.encode("99999999999999999999")).is_err());
    }

    #[test]
    fn local_time_carries_the_lisbon_offset_in_force_at_that_instant() {
        let at = |y, mo, d, h, mi, s| Utc.with_ymd_and_hms(y, mo, d, h, mi, s).unwrap();
        // Winter is UTC+0, summer is UTC+1; the changes are at 01:00 UTC on the last Sundays
        // of March and October.
        assert_eq!(
            local_time(at(2026, 11, 12, 9, 31, 7)),
            "2026-11-12T09:31:07+00:00"
        );
        assert_eq!(
            local_time(at(2026, 7, 1, 10, 0, 0)),
            "2026-07-01T11:00:00+01:00"
        );
        assert_eq!(
            local_time(at(2026, 3, 29, 0, 59, 59)),
            "2026-03-29T00:59:59+00:00"
        );
        assert_eq!(
            local_time(at(2026, 3, 29, 1, 0, 0)),
            "2026-03-29T02:00:00+01:00"
        );
        assert_eq!(
            local_time(at(2026, 10, 25, 0, 59, 59)),
            "2026-10-25T01:59:59+01:00"
        );
        assert_eq!(
            local_time(at(2026, 10, 25, 1, 0, 0)),
            "2026-10-25T01:00:00+00:00"
        );
    }
}
