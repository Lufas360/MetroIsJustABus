//! HTTP DTOs shared between services and mirrored in `web/src/api/types.ts`.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Error body returned by every service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiError {
    pub error: String,
    pub message: String,
    /// Requirement the endpoint belongs to, for scaffolded `501` routes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requirement: Option<String>,
}

/// `GET /api/v1/lines` item (FR-01).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineSummary {
    pub id: String,
    pub code: String,
    pub name: String,
    pub color: String,
}

/// `GET /api/v1/vehicles` item: latest known position (FR-13, FR-15).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VehicleSnapshot {
    pub vehicle_id: String,
    pub trip_id: Option<String>,
    pub lat: f64,
    pub lon: f64,
    pub recorded_at: DateTime<Utc>,
    /// No report for more than 30 s: show "position unknown" (FR-13).
    pub stale: bool,
}

/// Header carrying the purchase idempotency key (a UUID). The key is the order id and the
/// payment charge key (FR-19).
pub const IDEMPOTENCY_KEY_HEADER: &str = "idempotency-key";
/// `409` error value: the key was used with different content or belongs to another account.
pub const IDEMPOTENCY_CONFLICT: &str = "idempotency_conflict";

/// Order state (FR-19). `issued` and `failed` are final for the order's key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderState {
    Pending,
    Paid,
    Issued,
    Failed,
}

/// Why an order is `failed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureReason {
    CardDeclined,
    /// No charge was recorded by the provider after the pending limit (FR-21).
    PaymentNotRecorded,
}

/// `POST /api/v1/orders` body. There is no price: it comes from the ticket type. The card
/// number goes to the payment provider and is never stored or logged.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrderRequest {
    pub ticket_type_id: String,
    pub card_number: String,
}

// Not derived: keeps the card number out of any `{:?}` output.
impl std::fmt::Debug for OrderRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OrderRequest")
            .field("ticket_type_id", &self.ticket_type_id)
            .field("card_number", &"<redacted>")
            .finish()
    }
}

/// An order as returned by `POST /api/v1/orders` and `GET /api/v1/orders/{id}` (FR-19).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderResponse {
    /// The idempotency key.
    pub order_id: Uuid,
    pub state: OrderState,
    pub ticket_type_id: String,
    pub amount_cents: i64,
    pub currency: String,
    /// Set only when `state` is `issued`.
    pub ticket_id: Option<Uuid>,
    /// Set only when `state` is `failed`.
    pub failure_reason: Option<FailureReason>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// `GET /api/v1/tickets` item (FR-03). Validity and use state are added by feature 007.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TicketResponse {
    pub ticket_id: Uuid,
    pub order_id: Uuid,
    pub ticket_type_id: String,
    pub issued_at: DateTime<Utc>,
}

/// `GET /api/v1/ticket-types` item (FR-18). Prices are in cents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TicketTypeResponse {
    pub id: String,
    pub name: String,
    pub price_cents: i64,
    pub currency: String,
}
