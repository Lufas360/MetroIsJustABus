//! Virtual payment provider (D-04, FR-19..22). No real money. Charges are idempotent on
//! `idempotency_key` and kept in memory: a restart forgets them, which is acceptable for
//! a mock but means core must reconcile by key, not by charge id (FR-21).

use std::{collections::HashMap, sync::Arc, time::Duration};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use contracts::payment::{
    CARD_DECLINED, CARD_SLOW, CARD_TIMEOUT, ChargeRequest, ChargeResponse, ChargeStatus,
};
use platform::{BoxError, Readiness, error};
use tokio::sync::Mutex;
use uuid::Uuid;

#[derive(Clone, Default)]
struct Ledger(Arc<Mutex<HashMap<Uuid, (ChargeRequest, ChargeResponse)>>>);

#[tokio::main]
async fn main() -> Result<(), BoxError> {
    platform::init_tracing();
    let app = Router::new()
        .route("/api/v1/charges", post(charge))
        .route("/api/v1/charges/{idempotency_key}", get(find))
        .with_state(Ledger::default());
    platform::serve("payment-mock", 8085, app, Readiness::new()).await
}

fn decide(request: &ChargeRequest) -> ChargeResponse {
    let declined = request.card_number == CARD_DECLINED || request.amount_cents <= 0;
    ChargeResponse {
        charge_id: Uuid::new_v4(),
        status: if declined {
            ChargeStatus::Declined
        } else {
            ChargeStatus::Approved
        },
        decline_reason: declined.then(|| "card_declined".to_owned()),
    }
}

impl Ledger {
    /// Returns the stored result for a repeated key, or `None` when the body differs.
    async fn record(&self, request: ChargeRequest) -> Option<ChargeResponse> {
        let mut charges = self.0.lock().await;
        if let Some((original, response)) = charges.get(&request.idempotency_key) {
            return (*original == request).then(|| response.clone());
        }
        let response = decide(&request);
        charges.insert(request.idempotency_key, (request, response.clone()));
        Some(response)
    }
}

async fn charge(State(ledger): State<Ledger>, Json(request): Json<ChargeRequest>) -> Response {
    match request.card_number.as_str() {
        // Longer than any sane client timeout; the charge is never recorded.
        CARD_TIMEOUT => tokio::time::sleep(Duration::from_secs(60)).await,
        CARD_SLOW => tokio::time::sleep(Duration::from_secs(5)).await,
        _ => {}
    }
    match ledger.record(request).await {
        Some(response) => Json(response).into_response(),
        None => error(
            StatusCode::CONFLICT,
            "idempotency_conflict",
            "Idempotency key reused with a different request",
        ),
    }
}

async fn find(State(ledger): State<Ledger>, Path(key): Path<Uuid>) -> Response {
    match ledger.0.lock().await.get(&key) {
        Some((_, response)) => Json(response.clone()).into_response(),
        None => error(StatusCode::NOT_FOUND, "not_found", "No charge for this key"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use contracts::payment::CARD_APPROVED;

    fn request(card: &str) -> ChargeRequest {
        ChargeRequest {
            idempotency_key: Uuid::new_v4(),
            amount_cents: 150,
            currency: "EUR".into(),
            card_number: card.into(),
            description: "single ride".into(),
        }
    }

    #[tokio::test]
    async fn repeated_key_returns_the_same_charge() {
        let ledger = Ledger::default();
        let first = ledger.record(request(CARD_APPROVED)).await.unwrap();
        let mut repeat = request(CARD_APPROVED);
        repeat.idempotency_key = ledger.0.lock().await.keys().next().copied().unwrap();
        assert_eq!(ledger.record(repeat.clone()).await.unwrap(), first);
        repeat.amount_cents = 999;
        assert!(ledger.record(repeat).await.is_none());
    }

    #[test]
    fn test_cards_decide_the_outcome() {
        assert_eq!(
            decide(&request(CARD_APPROVED)).status,
            ChargeStatus::Approved
        );
        assert_eq!(
            decide(&request(CARD_DECLINED)).status,
            ChargeStatus::Declined
        );
    }
}
