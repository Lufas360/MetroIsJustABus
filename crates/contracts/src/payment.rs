//! core-api -> payment-mock HTTP contract (FR-19..22).
//!
//! `POST /api/v1/charges` is idempotent on `idempotency_key`: repeating a request returns
//! the original result; reusing a key with a different body returns `409 Conflict`.
//!
//! Test cards:
//! - `4242424242424242` approved
//! - `4000000000000002` declined
//! - `4000000000000119` never answers in time (client must time out and retry)
//! - `4000000000003063` approved after a 5 s delay

use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const CARD_APPROVED: &str = "4242424242424242";
pub const CARD_DECLINED: &str = "4000000000000002";
pub const CARD_TIMEOUT: &str = "4000000000000119";
pub const CARD_SLOW: &str = "4000000000003063";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChargeRequest {
    pub idempotency_key: Uuid,
    pub amount_cents: i64,
    pub currency: String,
    pub card_number: String,
    pub description: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChargeStatus {
    Approved,
    Declined,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChargeResponse {
    pub charge_id: Uuid,
    pub status: ChargeStatus,
    pub decline_reason: Option<String>,
}
