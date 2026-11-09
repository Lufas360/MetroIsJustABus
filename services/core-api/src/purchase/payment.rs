//! Client of the payment provider (feature 006b contract, FR-19, FR-21). The purchase flow
//! talks to the provider only through [`PaymentClient`], so tests inject a fake and the
//! service starts without the provider. A timeout or an unreachable provider is
//! [`ChargeOutcome::Unknown`], never a failure: the charge may already be recorded.

use std::time::Duration;

use contracts::payment::{ChargeRequest, ChargeResponse, ChargeStatus};
use futures::future::BoxFuture;
use uuid::Uuid;

/// Result of `POST /api/v1/charges`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChargeOutcome {
    Approved {
        charge_id: Uuid,
    },
    Declined,
    /// `409`: the key was already used by the provider with a different request.
    Conflict,
    /// `422`: the provider refused the request itself. A fault of this service, not of the
    /// passenger's card.
    Rejected,
    /// Timeout, connection error, `5xx` or an unreadable answer. The outcome is not known.
    Unknown,
}

/// Result of `GET /api/v1/charges/{key}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LookupOutcome {
    Approved {
        charge_id: Uuid,
    },
    Declined,
    /// `404`: the provider has no charge for the key (never charged, or its in-memory
    /// ledger was lost).
    NotRecorded,
    Unknown,
}

pub trait PaymentClient: Send + Sync + 'static {
    fn charge<'a>(&'a self, request: &'a ChargeRequest) -> BoxFuture<'a, ChargeOutcome>;
    fn lookup(&self, key: Uuid) -> BoxFuture<'_, LookupOutcome>;
}

/// The real provider over HTTP. The request is never logged: it holds the card number.
pub struct HttpPaymentClient {
    http: reqwest::Client,
    base: String,
}

impl HttpPaymentClient {
    /// `base` is the provider's base URL, for example `http://payment-mock:8080`.
    pub fn new(base: &str, timeout: Duration) -> Self {
        let http = reqwest::Client::builder()
            .timeout(timeout)
            .build()
            .expect("HTTP client configuration is valid");
        Self {
            http,
            base: base.trim_end_matches('/').to_owned(),
        }
    }
}

impl PaymentClient for HttpPaymentClient {
    fn charge<'a>(&'a self, request: &'a ChargeRequest) -> BoxFuture<'a, ChargeOutcome> {
        Box::pin(async move {
            let url = format!("{}/api/v1/charges", self.base);
            let response = match self.http.post(url).json(request).send().await {
                Ok(response) => response,
                Err(error) => {
                    // Only the kind of failure is logged; reqwest errors can embed the URL.
                    tracing::warn!(
                        order_id = %request.idempotency_key,
                        timeout = error.is_timeout(),
                        connect = error.is_connect(),
                        "payment provider did not answer"
                    );
                    return ChargeOutcome::Unknown;
                }
            };
            let status = response.status();
            tracing::debug!(order_id = %request.idempotency_key, status = status.as_u16(), "charge answered");
            match status.as_u16() {
                200 => match response.json::<ChargeResponse>().await {
                    Ok(body) => match body.status {
                        ChargeStatus::Approved => ChargeOutcome::Approved {
                            charge_id: body.charge_id,
                        },
                        ChargeStatus::Declined => ChargeOutcome::Declined,
                    },
                    Err(_) => ChargeOutcome::Unknown,
                },
                409 => ChargeOutcome::Conflict,
                422 => ChargeOutcome::Rejected,
                _ => ChargeOutcome::Unknown,
            }
        })
    }

    fn lookup(&self, key: Uuid) -> BoxFuture<'_, LookupOutcome> {
        Box::pin(async move {
            let url = format!("{}/api/v1/charges/{key}", self.base);
            let response = match self.http.get(url).send().await {
                Ok(response) => response,
                Err(error) => {
                    tracing::warn!(
                        order_id = %key,
                        timeout = error.is_timeout(),
                        connect = error.is_connect(),
                        "payment provider did not answer a lookup"
                    );
                    return LookupOutcome::Unknown;
                }
            };
            match response.status().as_u16() {
                200 => match response.json::<ChargeResponse>().await {
                    Ok(body) => match body.status {
                        ChargeStatus::Approved => LookupOutcome::Approved {
                            charge_id: body.charge_id,
                        },
                        ChargeStatus::Declined => LookupOutcome::Declined,
                    },
                    Err(_) => LookupOutcome::Unknown,
                },
                404 => LookupOutcome::NotRecorded,
                _ => LookupOutcome::Unknown,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use axum::{
        Json, Router,
        extract::Path,
        http::StatusCode,
        routing::{get, post},
    };
    use contracts::payment::CARD_APPROVED;
    use tokio::net::TcpListener;

    use super::*;

    const KEY: Uuid = Uuid::from_u128(7);
    const CHARGE: Uuid = Uuid::from_u128(9);

    fn request() -> ChargeRequest {
        ChargeRequest {
            idempotency_key: KEY,
            amount_cents: 150,
            currency: "EUR".into(),
            card_number: CARD_APPROVED.into(),
            description: "ticket single-ride".into(),
        }
    }

    fn charge_body(status: ChargeStatus) -> ChargeResponse {
        ChargeResponse {
            charge_id: CHARGE,
            status,
            decline_reason: None,
        }
    }

    /// Serves `app` on a free local port and returns a client for it.
    async fn client_for(app: Router, timeout: Duration) -> HttpPaymentClient {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        HttpPaymentClient::new(&format!("http://{address}/"), timeout)
    }

    async fn charge_with(status: StatusCode, body: serde_json::Value) -> ChargeOutcome {
        let app = Router::new().route(
            "/api/v1/charges",
            post(move || {
                let body = body.clone();
                async move { (status, Json(body)) }
            }),
        );
        client_for(app, Duration::from_secs(2))
            .await
            .charge(&request())
            .await
    }

    #[tokio::test]
    async fn a_charge_answer_maps_to_an_outcome() {
        let approved = serde_json::to_value(charge_body(ChargeStatus::Approved)).unwrap();
        let declined = serde_json::to_value(charge_body(ChargeStatus::Declined)).unwrap();
        let error = serde_json::json!({ "error": "x", "message": "y" });
        assert_eq!(
            charge_with(StatusCode::OK, approved).await,
            ChargeOutcome::Approved { charge_id: CHARGE }
        );
        assert_eq!(
            charge_with(StatusCode::OK, declined).await,
            ChargeOutcome::Declined
        );
        assert_eq!(
            charge_with(StatusCode::CONFLICT, error.clone()).await,
            ChargeOutcome::Conflict
        );
        assert_eq!(
            charge_with(StatusCode::UNPROCESSABLE_ENTITY, error.clone()).await,
            ChargeOutcome::Rejected
        );
        assert_eq!(
            charge_with(StatusCode::BAD_GATEWAY, error.clone()).await,
            ChargeOutcome::Unknown
        );
        assert_eq!(
            charge_with(StatusCode::OK, serde_json::json!({ "unexpected": true })).await,
            ChargeOutcome::Unknown
        );
    }

    #[tokio::test]
    async fn a_hung_provider_is_unknown_within_the_timeout() {
        let app = Router::new().route("/api/v1/charges", post(std::future::pending::<StatusCode>));
        let client = client_for(app, Duration::from_millis(200)).await;
        let started = Instant::now();
        assert_eq!(client.charge(&request()).await, ChargeOutcome::Unknown);
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[tokio::test]
    async fn an_unreachable_provider_is_unknown() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        drop(listener);
        let client = HttpPaymentClient::new(&format!("http://{address}"), Duration::from_secs(1));
        assert_eq!(client.charge(&request()).await, ChargeOutcome::Unknown);
        assert_eq!(client.lookup(KEY).await, LookupOutcome::Unknown);
    }

    #[tokio::test]
    async fn a_lookup_answer_maps_to_an_outcome() {
        let app = Router::new().route(
            "/api/v1/charges/{key}",
            get(|Path(key): Path<Uuid>| async move {
                match key.as_u128() {
                    1 => (
                        StatusCode::OK,
                        Json(serde_json::to_value(charge_body(ChargeStatus::Approved)).unwrap()),
                    ),
                    2 => (
                        StatusCode::OK,
                        Json(serde_json::to_value(charge_body(ChargeStatus::Declined)).unwrap()),
                    ),
                    3 => (
                        StatusCode::NOT_FOUND,
                        Json(serde_json::json!({ "error": "not_found", "message": "none" })),
                    ),
                    _ => (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(serde_json::json!({})),
                    ),
                }
            }),
        );
        let client = client_for(app, Duration::from_secs(2)).await;
        assert_eq!(
            client.lookup(Uuid::from_u128(1)).await,
            LookupOutcome::Approved { charge_id: CHARGE }
        );
        assert_eq!(
            client.lookup(Uuid::from_u128(2)).await,
            LookupOutcome::Declined
        );
        assert_eq!(
            client.lookup(Uuid::from_u128(3)).await,
            LookupOutcome::NotRecorded
        );
        assert_eq!(
            client.lookup(Uuid::from_u128(4)).await,
            LookupOutcome::Unknown
        );
    }
}
