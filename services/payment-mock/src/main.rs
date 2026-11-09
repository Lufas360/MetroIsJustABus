//! Virtual payment provider (D-04, FR-19..22). No real money. Charges are idempotent on
//! `idempotency_key` and kept in memory: a restart forgets them, which is acceptable for
//! a mock but means core must reconcile by key, not by charge id (FR-21).

use std::{collections::HashMap, future, sync::Arc, time::Duration};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use contracts::payment::{
    CARD_APPROVED, CARD_DECLINED, CARD_RESPONSE_LOST, CARD_SLOW, CARD_TIMEOUT, ChargeRequest,
    ChargeResponse, ChargeStatus,
};
use platform::{BoxError, Readiness, error};
use tokio::sync::Mutex;
use uuid::Uuid;

#[derive(Clone, Default)]
struct Ledger(Arc<Mutex<LedgerState>>);

#[derive(Default)]
struct LedgerState {
    requests: HashMap<Uuid, ChargeRequest>,
    charges: HashMap<Uuid, ChargeResponse>,
}

enum Lookup {
    Missing,
    TimedOut,
    Recorded(ChargeResponse),
}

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
    let declined = request.card_number == CARD_DECLINED;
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
    async fn lookup(&self, request: &ChargeRequest) -> Result<Lookup, ()> {
        let state = self.0.lock().await;
        let Some(original) = state.requests.get(&request.idempotency_key) else {
            return Ok(Lookup::Missing);
        };
        if original != request {
            return Err(());
        }

        Ok(match state.charges.get(&request.idempotency_key) {
            Some(response) => Lookup::Recorded(response.clone()),
            None => Lookup::TimedOut,
        })
    }

    async fn reserve_timeout(&self, request: ChargeRequest) -> Result<(), ()> {
        let mut state = self.0.lock().await;
        if let Some(original) = state.requests.get(&request.idempotency_key) {
            return (*original == request).then_some(()).ok_or(());
        }
        state.requests.insert(request.idempotency_key, request);
        Ok(())
    }

    async fn record(&self, request: ChargeRequest) -> Result<(ChargeResponse, bool), ()> {
        let mut state = self.0.lock().await;
        if let Some(original) = state.requests.get(&request.idempotency_key) {
            if *original != request {
                return Err(());
            }
            return state
                .charges
                .get(&request.idempotency_key)
                .cloned()
                .map(|response| (response, false))
                .ok_or(());
        }

        let response = decide(&request);
        state
            .requests
            .insert(request.idempotency_key, request.clone());
        state
            .charges
            .insert(request.idempotency_key, response.clone());
        Ok((response, true))
    }
}

async fn charge(State(ledger): State<Ledger>, Json(request): Json<ChargeRequest>) -> Response {
    match ledger.lookup(&request).await {
        Ok(Lookup::Recorded(response)) => return Json(response).into_response(),
        Ok(Lookup::TimedOut) => return future::pending().await,
        Ok(Lookup::Missing) => {}
        Err(()) => {
            return error(
                StatusCode::CONFLICT,
                "idempotency_conflict",
                "Idempotency key reused with a different request",
            );
        }
    }

    if let Err(message) = validate_request(&request) {
        return error(StatusCode::UNPROCESSABLE_ENTITY, "invalid_request", message);
    }

    if request.card_number == CARD_TIMEOUT {
        if ledger.reserve_timeout(request).await.is_err() {
            return error(
                StatusCode::CONFLICT,
                "idempotency_conflict",
                "Idempotency key reused with a different request",
            );
        }
        return future::pending().await;
    }

    let (response, created) = match ledger.record(request.clone()).await {
        Ok(result) => result,
        Err(()) => {
            return error(
                StatusCode::CONFLICT,
                "idempotency_conflict",
                "Idempotency key reused with a different request",
            );
        }
    };

    if created {
        match request.card_number.as_str() {
            CARD_SLOW => tokio::time::sleep(Duration::from_secs(5)).await,
            CARD_RESPONSE_LOST => return future::pending().await,
            _ => {}
        }
    }

    Json(response).into_response()
}

fn validate_request(request: &ChargeRequest) -> Result<(), &'static str> {
    let supported_card = matches!(
        request.card_number.as_str(),
        CARD_APPROVED | CARD_DECLINED | CARD_TIMEOUT | CARD_SLOW | CARD_RESPONSE_LOST
    );
    if !supported_card {
        return Err("Unsupported test card");
    }
    if request.amount_cents <= 0 {
        return Err("amount_cents must be greater than zero");
    }
    if request.currency != "EUR" {
        return Err("Only EUR charges are supported");
    }
    Ok(())
}

async fn find(State(ledger): State<Ledger>, Path(key): Path<Uuid>) -> Response {
    match ledger.0.lock().await.charges.get(&key) {
        Some(response) => Json(response.clone()).into_response(),
        None => error(StatusCode::NOT_FOUND, "not_found", "No charge for this key"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let original = request(CARD_APPROVED);
        let key = original.idempotency_key;
        let (first, created) = ledger.record(original).await.unwrap();
        assert!(created);

        let mut repeat = request(CARD_APPROVED);
        repeat.idempotency_key = key;
        assert_eq!(ledger.record(repeat.clone()).await.unwrap().0, first);
        repeat.amount_cents = 999;
        assert!(ledger.record(repeat).await.is_err());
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

    #[tokio::test]
    async fn timeout_card_does_not_record_even_after_same_key_retry() {
        let ledger = Ledger::default();
        let request = request(CARD_TIMEOUT);
        let key = request.idempotency_key;

        for _ in 0..2 {
            assert!(
                tokio::time::timeout(
                    Duration::from_millis(10),
                    charge(State(ledger.clone()), Json(request.clone()))
                )
                .await
                .is_err()
            );
        }

        let state = ledger.0.lock().await;
        assert!(state.charges.is_empty());
        assert!(state.requests.contains_key(&key));
    }

    #[tokio::test]
    async fn lost_response_can_be_reconciled_and_retried_by_key() {
        let ledger = Ledger::default();
        let request = request(CARD_RESPONSE_LOST);
        let key = request.idempotency_key;

        assert!(
            tokio::time::timeout(
                Duration::from_millis(10),
                charge(State(ledger.clone()), Json(request.clone()))
            )
            .await
            .is_err()
        );
        assert_eq!(
            find(State(ledger.clone()), Path(key)).await.status(),
            StatusCode::OK
        );

        let retry = charge(State(ledger.clone()), Json(request)).await;
        assert_eq!(retry.status(), StatusCode::OK);
        assert_eq!(ledger.0.lock().await.charges.len(), 1);
    }

    #[tokio::test]
    async fn unsupported_card_is_a_client_error() {
        let ledger = Ledger::default();
        let response = charge(State(ledger.clone()), Json(request("5555555555554444"))).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert!(ledger.0.lock().await.charges.is_empty());
    }
}
