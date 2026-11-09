//! A fake payment provider for the purchase tests. It follows the 006b contract
//! (`specs/006b-payment-mock/contracts/payment-contract.md`): charges are idempotent on the
//! key, a changed body under a used key is `409`, and the five test cards approve, decline,
//! never answer and never record, answer late, or record and then never answer. The tests
//! talk to it over real HTTP through the real client. It has counters and switches the real
//! mock does not: how many requests arrived, and an outage.
#![allow(dead_code)]

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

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
use serde_json::json;
use tokio::net::TcpListener;
use uuid::Uuid;

#[derive(Default)]
struct Ledger {
    requests: HashMap<Uuid, ChargeRequest>,
    charges: HashMap<Uuid, ChargeResponse>,
}

#[derive(Clone)]
pub struct FakePayment {
    pub url: String,
    ledger: Arc<Mutex<Ledger>>,
    posts: Arc<AtomicUsize>,
    gets: Arc<AtomicUsize>,
    down: Arc<AtomicBool>,
    slow_delay: Duration,
}

enum Step {
    Conflict,
    Invalid,
    Hang,
    Answer(ChargeResponse, bool),
}

impl FakePayment {
    /// Starts the fake on a free local port. The slow card answers after 1.5 s, so a test
    /// client with a shorter timeout sees "outcome unknown" while the charge is recorded.
    pub async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let fake = Self {
            url,
            ledger: Arc::default(),
            posts: Arc::default(),
            gets: Arc::default(),
            down: Arc::default(),
            slow_delay: Duration::from_millis(1500),
        };
        let app = Router::new()
            .route("/api/v1/charges", post(charge))
            .route("/api/v1/charges/{key}", get(find))
            .with_state(fake.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        fake
    }

    /// `POST /charges` requests received, answered or not.
    pub fn posts(&self) -> usize {
        self.posts.load(Ordering::SeqCst)
    }

    /// `GET /charges/{key}` requests received.
    pub fn lookups(&self) -> usize {
        self.gets.load(Ordering::SeqCst)
    }

    /// Charges recorded with status `approved`. This is the number of times money moved.
    pub fn approved_charges(&self) -> usize {
        self.ledger
            .lock()
            .unwrap()
            .charges
            .values()
            .filter(|c| c.status == ChargeStatus::Approved)
            .count()
    }

    /// Charges recorded with status `declined`.
    pub fn declined_charges(&self) -> usize {
        self.ledger
            .lock()
            .unwrap()
            .charges
            .values()
            .filter(|c| c.status == ChargeStatus::Declined)
            .count()
    }

    /// Provider outage: every request is answered `503`.
    pub fn set_down(&self, down: bool) {
        self.down.store(down, Ordering::SeqCst);
    }

    /// Records an approval for `key` as if an earlier request had been charged, and
    /// returns its charge id. Used to set up crash cases.
    pub fn record_approved(&self, key: Uuid) -> Uuid {
        let charge_id = Uuid::new_v4();
        let mut ledger = self.ledger.lock().unwrap();
        ledger.requests.insert(
            key,
            ChargeRequest {
                idempotency_key: key,
                amount_cents: 150,
                currency: "EUR".into(),
                card_number: CARD_APPROVED.into(),
                description: "ticket single-ride".into(),
            },
        );
        ledger.charges.insert(
            key,
            ChargeResponse {
                charge_id,
                status: ChargeStatus::Approved,
                decline_reason: None,
            },
        );
        charge_id
    }

    /// Records a decline for `key`, as if an earlier request had been declined.
    pub fn record_declined(&self, key: Uuid) {
        let mut ledger = self.ledger.lock().unwrap();
        ledger.requests.insert(
            key,
            ChargeRequest {
                idempotency_key: key,
                amount_cents: 150,
                currency: "EUR".into(),
                card_number: CARD_DECLINED.into(),
                description: "ticket single-ride".into(),
            },
        );
        ledger.charges.insert(
            key,
            ChargeResponse {
                charge_id: Uuid::new_v4(),
                status: ChargeStatus::Declined,
                decline_reason: Some("card_declined".into()),
            },
        );
    }

    /// Forgets every request and charge, like a restart of the in-memory mock.
    pub fn forget_everything(&self) {
        *self.ledger.lock().unwrap() = Ledger::default();
    }

    fn decide(&self, request: ChargeRequest) -> Step {
        let key = request.idempotency_key;
        let mut ledger = self.ledger.lock().unwrap();
        if let Some(original) = ledger.requests.get(&key) {
            if *original != request {
                return Step::Conflict;
            }
            return match ledger.charges.get(&key) {
                Some(recorded) => Step::Answer(recorded.clone(), false),
                None => Step::Hang,
            };
        }
        let supported = [
            CARD_APPROVED,
            CARD_DECLINED,
            CARD_TIMEOUT,
            CARD_SLOW,
            CARD_RESPONSE_LOST,
        ]
        .contains(&request.card_number.as_str());
        if !supported || request.amount_cents <= 0 || request.currency != "EUR" {
            return Step::Invalid;
        }
        let card = request.card_number.clone();
        ledger.requests.insert(key, request);
        if card == CARD_TIMEOUT {
            return Step::Hang;
        }
        let declined = card == CARD_DECLINED;
        let response = ChargeResponse {
            charge_id: Uuid::new_v4(),
            status: if declined {
                ChargeStatus::Declined
            } else {
                ChargeStatus::Approved
            },
            decline_reason: declined.then(|| "card_declined".to_owned()),
        };
        ledger.charges.insert(key, response.clone());
        Step::Answer(response, true)
    }
}

fn error(status: StatusCode, code: &str) -> Response {
    (status, Json(json!({ "error": code, "message": code }))).into_response()
}

async fn charge(State(fake): State<FakePayment>, Json(request): Json<ChargeRequest>) -> Response {
    fake.posts.fetch_add(1, Ordering::SeqCst);
    if fake.down.load(Ordering::SeqCst) {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let card = request.card_number.clone();
    match fake.decide(request) {
        Step::Conflict => error(StatusCode::CONFLICT, "idempotency_conflict"),
        Step::Invalid => error(StatusCode::UNPROCESSABLE_ENTITY, "invalid_request"),
        Step::Hang => std::future::pending().await,
        Step::Answer(response, created) => {
            if created {
                if card == CARD_SLOW {
                    tokio::time::sleep(fake.slow_delay).await;
                } else if card == CARD_RESPONSE_LOST {
                    return std::future::pending().await;
                }
            }
            Json(response).into_response()
        }
    }
}

async fn find(State(fake): State<FakePayment>, Path(key): Path<Uuid>) -> Response {
    fake.gets.fetch_add(1, Ordering::SeqCst);
    if fake.down.load(Ordering::SeqCst) {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let recorded = fake.ledger.lock().unwrap().charges.get(&key).cloned();
    match recorded {
        Some(response) => Json(response).into_response(),
        None => error(StatusCode::NOT_FOUND, "not_found"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(key: Uuid, card: &str) -> ChargeRequest {
        ChargeRequest {
            idempotency_key: key,
            amount_cents: 150,
            currency: "EUR".into(),
            card_number: card.into(),
            description: "ticket single-ride".into(),
        }
    }

    #[tokio::test]
    async fn the_fake_repeats_the_same_charge_for_the_same_key() {
        let fake = FakePayment::start().await;
        let key = Uuid::new_v4();
        let http = reqwest::Client::new();
        let url = format!("{}/api/v1/charges", fake.url);
        let first: ChargeResponse = http
            .post(&url)
            .json(&request(key, CARD_APPROVED))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let second: ChargeResponse = http
            .post(&url)
            .json(&request(key, CARD_APPROVED))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(first, second);
        assert_eq!(fake.approved_charges(), 1);
        let changed = http
            .post(&url)
            .json(&request(key, CARD_DECLINED))
            .send()
            .await
            .unwrap();
        assert_eq!(changed.status(), reqwest::StatusCode::CONFLICT);
        assert_eq!(fake.approved_charges(), 1);
    }
}
