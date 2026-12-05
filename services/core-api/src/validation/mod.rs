//! Ticket validation (feature 007; QRV-001 to QRV-015). The decision is pure ([`decide`]); the
//! transaction that locks the ticket, decides and records is [`store`]; this module holds the
//! handlers. See `specs/007-qr-validation/contracts/validation-api.md`.
//!
//! A handler takes the validator from the verified principal only, and the bus from that
//! validator's link in the device registry, never from the request (QRV-008). The token, the
//! signing secret and the `X-Device-Key` header are never logged (QRV-015).

pub mod decide;
pub mod read;
pub mod store;

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use chrono::DateTime;
use contracts::{
    api::IDEMPOTENCY_CONFLICT,
    auth::Principal,
    validation::{QrResponse, VALIDATOR_NOT_LINKED, ValidationRequest, ValidationResponse},
};
use platform::auth::Caller;
use uuid::Uuid;

use crate::{
    AppState,
    http::{ApiJson, conflict, database_unavailable, invalid_request, not_found, unauthenticated},
    purchase::idempotency_key,
    qr,
};

/// `GET /api/v1/tickets/{id}/qr` (QRV-001): the signed token of the caller's own ticket.
/// Another account's ticket, a missing one and a malformed id are all `404`.
pub async fn ticket_qr(
    State(state): State<AppState>,
    Caller(principal): Caller,
    Path(id): Path<String>,
) -> Response {
    let Some(account_id) = platform::auth::PrincipalExt::account_id(&principal) else {
        return unauthenticated();
    };
    let Ok(ticket_id) = Uuid::parse_str(&id) else {
        return not_found("no such ticket");
    };
    let issued_at = sqlx::query_scalar::<_, DateTime<chrono::Utc>>(
        "SELECT issued_at FROM tickets WHERE id = $1 AND account_id = $2",
    )
    .bind(ticket_id)
    .bind(account_id)
    .fetch_optional(&state.db)
    .await;
    match issued_at {
        Err(error) => database_unavailable(&error),
        Ok(None) => not_found("no such ticket"),
        Ok(Some(issued_at)) => {
            // Whole seconds, as the token carries them, so the client sees one value.
            let seconds = issued_at.timestamp();
            let token = qr::sign(state.config.qr_secret.as_bytes(), ticket_id, seconds);
            let body = QrResponse {
                ticket_id,
                token,
                issued_at: DateTime::from_timestamp(seconds, 0).unwrap_or(issued_at),
            };
            ([(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
        }
    }
}

/// `POST /api/v1/validations` (QRV-003 to QRV-012): idempotent on the `Idempotency-Key`
/// header. A rejection is a decided answer (`200`); only "cannot decide" is an error.
pub async fn validate(
    State(state): State<AppState>,
    Caller(principal): Caller,
    headers: HeaderMap,
    ApiJson(body): ApiJson<ValidationRequest>,
) -> Response {
    let Principal::Device { id: validator, .. } = principal else {
        return unauthenticated();
    };
    let Some(key) = idempotency_key(&headers) else {
        return invalid_request("Idempotency-Key header must be a UUID");
    };
    let bus =
        sqlx::query_scalar::<_, Option<String>>("SELECT bus_device_id FROM devices WHERE id = $1")
            .bind(&validator)
            .fetch_optional(&state.db)
            .await;
    let bus = match bus {
        Err(error) => return database_unavailable(&error),
        Ok(Some(Some(bus))) => bus,
        Ok(_) => {
            return platform::error(
                StatusCode::FORBIDDEN,
                VALIDATOR_NOT_LINKED,
                "this validator is not linked to a bus",
            );
        }
    };
    match store::validate(&state, &validator, &bus, key, &body.token).await {
        Err(error) => database_unavailable(&error),
        Ok(store::Answer::Conflict) => conflict(
            IDEMPOTENCY_CONFLICT,
            "this Idempotency-Key was used with a different token",
        ),
        Ok(store::Answer::Decided(response)) => {
            log_decision(&validator, &response);
            Json(response).into_response()
        }
    }
}

/// One line per decided request. It names the validator, the kind or reason and the validation
/// id, and nothing that could identify a passenger or reproduce a token (QRV-015).
fn log_decision(validator: &str, response: &ValidationResponse) {
    match response {
        ValidationResponse::Accepted {
            kind,
            validation_id,
            ..
        } => tracing::info!(
            validator,
            validation_id,
            ?kind,
            "validation decided: accepted"
        ),
        ValidationResponse::Rejected {
            reason,
            validation_id,
            ..
        } => tracing::info!(
            validator,
            validation_id,
            ?reason,
            "validation decided: rejected"
        ),
    }
}
