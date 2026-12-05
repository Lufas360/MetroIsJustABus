//! Shared helpers for the database-backed tests. Each test gets its own database from
//! `#[sqlx::test]`, so tests never see each other's rows.
#![allow(dead_code)] // Each test file uses a different subset.

pub mod fake_payment;
pub mod live;
pub mod network;

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Router,
    body::Body,
    http::{HeaderMap, HeaderName, HeaderValue, Method, Request, StatusCode},
};
use contracts::auth::{DeviceType, Role, SecurityEvent};
use core_api::{
    AppState, access,
    bootstrap::{
        AuthConfig, DEV_FINGERPRINT_SECRET, DEV_SERVICE_TOKEN, DEV_SESSION_SECRET, PurchaseConfig,
    },
    devices::key_hash,
    passwords::Passwords,
    security_events::SecurityEventSink,
};
use futures::future::BoxFuture;
use http_body_util::BodyExt;
use platform::auth::issue_session;
use serde_json::Value;
use sqlx::{PgConnection, PgPool};
use tower::ServiceExt;
use uuid::Uuid;

pub const SERVICE_TOKEN: &str = DEV_SERVICE_TOKEN;

/// The request fingerprint under the development secret, as `purchase_state` configures it.
pub fn fingerprint(account: Uuid, ticket_type_id: &str, card_number: &str) -> Vec<u8> {
    core_api::purchase::saga::fingerprint(
        DEV_FINGERPRINT_SECRET.as_bytes(),
        account,
        ticket_type_id,
        card_number,
    )
}

/// Records every event so tests can assert what was emitted.
#[derive(Clone, Default)]
pub struct Recorder(pub Arc<Mutex<Vec<SecurityEvent>>>);

impl SecurityEventSink for Recorder {
    fn record<'a>(
        &'a self,
        _conn: &'a mut PgConnection,
        event: SecurityEvent,
    ) -> BoxFuture<'a, Result<(), sqlx::Error>> {
        self.0.lock().unwrap().push(event);
        Box::pin(async { Ok(()) })
    }
}

pub fn state(pool: PgPool) -> AppState {
    AppState::new(pool, AuthConfig::from_lookup(|_| None)).expect("development secret is valid")
}

pub struct Reply {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub json: Value,
}

#[derive(Clone)]
pub struct Api {
    pub app: Router,
}

impl Api {
    pub fn new(state: AppState) -> Self {
        Self {
            app: access::router(state),
        }
    }

    pub async fn call(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: Option<Value>,
    ) -> Reply {
        let mut request = Request::builder()
            .method(Method::from_bytes(method.as_bytes()).unwrap())
            .uri(path);
        for (name, value) in headers {
            request = request.header(
                HeaderName::from_bytes(name.as_bytes()).unwrap(),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        let body = match body {
            Some(json) => {
                request = request.header("content-type", "application/json");
                Body::from(serde_json::to_vec(&json).unwrap())
            }
            None => Body::empty(),
        };
        self.send(request.body(body).unwrap()).await
    }

    pub async fn send(&self, request: Request<Body>) -> Reply {
        let response = self.app.clone().oneshot(request).await.unwrap();
        let (parts, body) = response.into_parts();
        let bytes = body.collect().await.unwrap().to_bytes();
        Reply {
            status: parts.status,
            headers: parts.headers,
            json: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        }
    }

    pub async fn get(&self, path: &str, headers: &[(&str, &str)]) -> Reply {
        self.call("GET", path, headers, None).await
    }

    pub async fn post(&self, path: &str, headers: &[(&str, &str)], body: Value) -> Reply {
        self.call("POST", path, headers, Some(body)).await
    }
}

/// `Authorization` header value for a token signed with the development secret.
pub fn bearer(id: Uuid, role: Role) -> String {
    let token = issue_session(DEV_SESSION_SECRET.as_bytes(), id, role, now()).unwrap();
    format!("Bearer {token}")
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

/// Inserts an account directly with a real Argon2id hash and returns its id.
pub async fn insert_account(pool: &PgPool, email: &str, role: Role, password: &str) -> Uuid {
    let id = Uuid::new_v4();
    let hash = Passwords::new().hash(password.to_owned()).await.unwrap();
    let role = match role {
        Role::Passenger => "passenger",
        Role::Operator => "operator",
        Role::Admin => "admin",
    };
    sqlx::query(
        "INSERT INTO accounts (id, email, email_key, password_hash, role) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(id)
    .bind(email)
    .bind(email.to_lowercase())
    .bind(hash)
    .bind(role)
    .execute(pool)
    .await
    .unwrap();
    id
}

pub async fn insert_device(pool: &PgPool, id: &str, device_type: DeviceType) {
    let kind = match device_type {
        DeviceType::Bus => "bus",
        DeviceType::Validator => "validator",
    };
    sqlx::query("INSERT INTO devices (id, device_type, name) VALUES ($1, $2, $1)")
        .bind(id)
        .bind(kind)
        .execute(pool)
        .await
        .unwrap();
}

/// Stores only the SHA-256 of `key`, like the service does; returns the key id.
pub async fn insert_key(pool: &PgPool, device_id: &str, key: &str) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO device_keys (id, device_id, key_hash, key_hint) VALUES ($1, $2, $3, $4)",
    )
    .bind(id)
    .bind(device_id)
    .bind(key_hash(key))
    .bind(key.chars().take(8).collect::<String>())
    .execute(pool)
    .await
    .unwrap();
    id
}

pub async fn count(pool: &PgPool, sql: &str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

/// One row of `audit_log`, read back for assertions (feature 013).
#[derive(Debug, Clone, PartialEq)]
pub struct AuditRow {
    pub id: i64,
    pub kind: String,
    pub actor_kind: String,
    pub actor_id: Option<String>,
    pub actor_role: Option<String>,
    pub subject_kind: Option<String>,
    pub subject_id: Option<String>,
    pub before: Option<Value>,
    pub after: Option<Value>,
    pub address: Option<String>,
}

type AuditTuple = (
    i64,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// Every audit entry, oldest first.
pub async fn audit_rows(pool: &PgPool) -> Vec<AuditRow> {
    let rows = sqlx::query_as::<_, AuditTuple>(
        "SELECT id, kind, actor_kind, actor_id, actor_role, subject_kind, subject_id,
                before::text, after::text, address
         FROM audit_log ORDER BY id",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    let json = |text: Option<String>| text.map(|t| serde_json::from_str(&t).unwrap());
    rows.into_iter()
        .map(
            |(
                id,
                kind,
                actor_kind,
                actor_id,
                actor_role,
                subject_kind,
                subject_id,
                before,
                after,
                address,
            )| {
                AuditRow {
                    id,
                    kind,
                    actor_kind,
                    actor_id,
                    actor_role,
                    subject_kind,
                    subject_id,
                    before: json(before),
                    after: json(after),
                    address,
                }
            },
        )
        .collect()
}

/// The entries of one kind, oldest first.
pub async fn audit_rows_of(pool: &PgPool, kind: &str) -> Vec<AuditRow> {
    audit_rows(pool)
        .await
        .into_iter()
        .filter(|row| row.kind == kind)
        .collect()
}

/// Every column of every entry as one text, for scans that must find no secret.
pub async fn audit_dump(pool: &PgPool) -> String {
    sqlx::query_scalar::<_, String>(
        "SELECT coalesce(string_agg(t::text, E'\\n' ORDER BY t.id), '') FROM audit_log t",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A sink that refuses every event, to prove an action fails closed when its entry cannot be
/// stored (AUD-004).
pub struct FailingSink;

impl SecurityEventSink for FailingSink {
    fn record<'a>(
        &'a self,
        _conn: &'a mut PgConnection,
        _event: SecurityEvent,
    ) -> BoxFuture<'a, Result<(), sqlx::Error>> {
        Box::pin(async { Err(sqlx::Error::Protocol("the audit log is unavailable".into())) })
    }
}

/// State wired to `fake`: the real HTTP client with a 400 ms provider timeout, a 3 s lease
/// and a 120 s stuck limit. `tweak` may change the purchase settings first.
pub fn purchase_state(
    pool: PgPool,
    fake: &fake_payment::FakePayment,
    tweak: impl FnOnce(&mut PurchaseConfig),
) -> AppState {
    let mut config = PurchaseConfig {
        payment_url: fake.url.clone(),
        payment_timeout: Duration::from_millis(400),
        order_lease: Duration::from_secs(3),
        pending_stuck: Duration::from_secs(120),
        reconcile_interval: Duration::from_secs(1),
        fingerprint_secret: DEV_FINGERPRINT_SECRET.into(),
    };
    tweak(&mut config);
    state(pool).with_purchase_config(config)
}

/// A passenger account and its `Authorization` header value.
pub async fn passenger(pool: &PgPool, email: &str) -> (Uuid, String) {
    let id = insert_account(pool, email, Role::Passenger, "a long password").await;
    (id, bearer(id, Role::Passenger))
}

/// `POST /api/v1/orders` for `ticket_type_id` with `card` under `key`.
pub async fn buy(api: &Api, token: &str, key: Uuid, ticket_type_id: &str, card: &str) -> Reply {
    api.post(
        "/api/v1/orders",
        &[
            ("authorization", token),
            ("idempotency-key", &key.to_string()),
        ],
        serde_json::json!({ "ticket_type_id": ticket_type_id, "card_number": card }),
    )
    .await
}

// Feature 007: tickets, validators and tokens for the validation tests.

/// An issued ticket, with the issue time in whole Unix seconds as the QR token carries it.
#[derive(Debug, Clone, Copy)]
pub struct Ticket {
    pub id: Uuid,
    pub issued_at: i64,
}

/// Inserts an issued single ride for `account` without going through the purchase saga.
pub async fn insert_ticket(pool: &PgPool, account: Uuid) -> Ticket {
    let order = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO orders (id, account_id, ticket_type_id, amount_cents, currency,
                             request_fingerprint, state, charge_id)
         VALUES ($1, $2, 'single-ride', 150, 'EUR', $3, 'issued', $4)",
    )
    .bind(order)
    .bind(account)
    .bind(order.as_bytes().to_vec())
    .bind(Uuid::new_v4())
    .execute(pool)
    .await
    .unwrap();
    let id = Uuid::new_v4();
    let issued_at: i64 = sqlx::query_scalar(
        "INSERT INTO tickets (id, order_id, account_id, ticket_type_id)
         VALUES ($1, $2, $3, 'single-ride')
         RETURNING floor(extract(epoch FROM issued_at))::bigint",
    )
    .bind(id)
    .bind(order)
    .bind(account)
    .fetch_one(pool)
    .await
    .unwrap();
    Ticket { id, issued_at }
}

/// A bus device (no key), if it does not exist yet.
pub async fn ensure_bus(pool: &PgPool, id: &str) {
    sqlx::query(
        "INSERT INTO devices (id, device_type, name) VALUES ($1, 'bus', $1) ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .execute(pool)
    .await
    .unwrap();
}

/// A validator linked to `bus` (created if needed) with the device key `key`.
pub async fn linked_validator(pool: &PgPool, id: &str, bus: &str, key: &str) {
    ensure_bus(pool, bus).await;
    sqlx::query(
        "INSERT INTO devices (id, device_type, name, bus_device_id) VALUES ($1, 'validator', $1, $2)",
    )
    .bind(id)
    .bind(bus)
    .execute(pool)
    .await
    .unwrap();
    insert_key(pool, id, key).await;
}

/// The token `core-api` signs for `ticket` under the development secret.
pub fn token_for(ticket: &Ticket) -> String {
    core_api::qr::sign(
        core_api::bootstrap::DEV_QR_SIGNING_SECRET.as_bytes(),
        ticket.id,
        ticket.issued_at,
    )
}

/// `POST /api/v1/validations` as the validator holding `key`.
pub async fn validate(api: &Api, key: &str, idempotency: Uuid, token: &str) -> Reply {
    api.post(
        "/api/v1/validations",
        &[
            ("x-device-key", key),
            ("idempotency-key", &idempotency.to_string()),
        ],
        serde_json::json!({ "token": token }),
    )
    .await
}

// Feature 011: monthly passes and their renewal state for the renewal tests.

/// A monthly pass inserted without going through the purchase saga: an issued order, a
/// ticket whose first period ends at `period_end(issued_at, 1)` and its renewal row, due
/// from that instant. `card` is the card kept for renewal (`None` means renewal is off).
pub async fn seed_pass(
    pool: &PgPool,
    account: Uuid,
    card: Option<&str>,
    issued_at: chrono::DateTime<chrono::Utc>,
) -> Uuid {
    let order = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO orders (id, account_id, ticket_type_id, amount_cents, currency,
                             request_fingerprint, state, charge_id)
         VALUES ($1, $2, 'monthly-pass', 3000, 'EUR', $3, 'issued', $4)",
    )
    .bind(order)
    .bind(account)
    .bind(order.as_bytes().to_vec())
    .bind(Uuid::new_v4())
    .execute(pool)
    .await
    .unwrap();
    let end = core_api::passes::period::period_end(issued_at, 1);
    let ticket = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO tickets (id, order_id, account_id, ticket_type_id, issued_at, valid_until)
         VALUES ($1, $2, $3, 'monthly-pass', $4, $5)",
    )
    .bind(ticket)
    .bind(order)
    .bind(account)
    .bind(issued_at)
    .bind(end)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO pass_renewals (ticket_id, account_id, anchor_at, period_no, period_end,
                                    status, renewal_enabled, card_number, next_attempt_at)
         VALUES ($1, $2, $3, 1, $4, 'active', $5, $6, $4)",
    )
    .bind(ticket)
    .bind(account)
    .bind(issued_at)
    .bind(end)
    .bind(card.is_some())
    .bind(card)
    .execute(pool)
    .await
    .unwrap();
    ticket
}

/// The stored renewal state of one pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassSnapshot {
    pub status: String,
    pub period_no: i32,
    pub period_end: chrono::DateTime<chrono::Utc>,
    pub attempt: i32,
    pub renewal_enabled: bool,
    pub card: Option<String>,
    pub first_failed_at: Option<chrono::DateTime<chrono::Utc>>,
    pub grace_ends_at: Option<chrono::DateTime<chrono::Utc>>,
    pub next_attempt_at: chrono::DateTime<chrono::Utc>,
    pub valid_until: Option<chrono::DateTime<chrono::Utc>>,
}

pub async fn pass_snapshot(pool: &PgPool, ticket: Uuid) -> PassSnapshot {
    let row: (
        String,
        i32,
        chrono::DateTime<chrono::Utc>,
        i32,
        bool,
        Option<String>,
        Option<chrono::DateTime<chrono::Utc>>,
        Option<chrono::DateTime<chrono::Utc>>,
        chrono::DateTime<chrono::Utc>,
        Option<chrono::DateTime<chrono::Utc>>,
    ) = sqlx::query_as(
        "SELECT p.status, p.period_no, p.period_end, p.attempt, p.renewal_enabled, p.card_number,
                p.first_failed_at, p.grace_ends_at, p.next_attempt_at, t.valid_until
         FROM pass_renewals p JOIN tickets t ON t.id = p.ticket_id WHERE p.ticket_id = $1",
    )
    .bind(ticket)
    .fetch_one(pool)
    .await
    .unwrap();
    PassSnapshot {
        status: row.0,
        period_no: row.1,
        period_end: row.2,
        attempt: row.3,
        renewal_enabled: row.4,
        card: row.5,
        first_failed_at: row.6,
        grace_ends_at: row.7,
        next_attempt_at: row.8,
        valid_until: row.9,
    }
}

/// The `core.v1.pass.renewal` envelopes in the outbox, oldest first.
pub async fn renewal_events(pool: &PgPool) -> Vec<Value> {
    sqlx::query_scalar::<_, Value>(
        "SELECT payload FROM outbox WHERE subject = 'core.v1.pass.renewal'
         ORDER BY created_at, id",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

/// The states of a pass's renewal attempts ordered by attempt, as `(period, attempt, state)`.
pub async fn attempts(pool: &PgPool, ticket: Uuid) -> Vec<(i32, i32, String)> {
    sqlx::query_as(
        "SELECT period_no, attempt, state FROM renewal_attempts WHERE ticket_id = $1
         ORDER BY period_no, attempt",
    )
    .bind(ticket)
    .fetch_all(pool)
    .await
    .unwrap()
}
