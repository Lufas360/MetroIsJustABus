//! Small HTTP helpers shared by the handlers.

use axum::{
    Json,
    extract::{FromRequest, Request, rejection::JsonRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use contracts::auth::error;
use serde::de::DeserializeOwned;

/// JSON body extractor whose rejection is the contract's `422 invalid_request`.
pub struct ApiJson<T>(pub T);

impl<S, T> FromRequest<S> for ApiJson<T>
where
    S: Send + Sync,
    T: DeserializeOwned,
{
    type Rejection = Response;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        match Json::<T>::from_request(request, state).await {
            Ok(Json(value)) => Ok(Self(value)),
            Err(rejection) => {
                let status = if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
                    StatusCode::PAYLOAD_TOO_LARGE
                } else {
                    StatusCode::UNPROCESSABLE_ENTITY
                };
                Err(invalid_request_with(status, &rejection))
            }
        }
    }
}

fn invalid_request_with(status: StatusCode, _rejection: &JsonRejection) -> Response {
    platform::error(status, error::INVALID_REQUEST, "malformed request body")
}

pub fn invalid_request(message: &str) -> Response {
    platform::error(
        StatusCode::UNPROCESSABLE_ENTITY,
        error::INVALID_REQUEST,
        message,
    )
}

pub fn unauthenticated() -> Response {
    let mut response = platform::error(
        StatusCode::UNAUTHORIZED,
        error::UNAUTHENTICATED,
        "authentication required",
    );
    response
        .headers_mut()
        .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    response
}

pub fn invalid_credentials() -> Response {
    platform::error(
        StatusCode::UNAUTHORIZED,
        error::INVALID_CREDENTIALS,
        "invalid email or password",
    )
}

pub fn rate_limited(retry_after_seconds: u64) -> Response {
    let mut response = platform::error(
        StatusCode::TOO_MANY_REQUESTS,
        error::RATE_LIMITED,
        "too many attempts; try again later",
    );
    if let Ok(value) = HeaderValue::from_str(&retry_after_seconds.to_string()) {
        response.headers_mut().insert(header::RETRY_AFTER, value);
    }
    response
}

pub fn weak_password(message: &str) -> Response {
    platform::error(
        StatusCode::UNPROCESSABLE_ENTITY,
        error::WEAK_PASSWORD,
        message,
    )
}

pub fn conflict(code: &str, message: &str) -> Response {
    platform::error(StatusCode::CONFLICT, code, message)
}

pub fn not_found(message: &str) -> Response {
    platform::error(StatusCode::NOT_FOUND, error::NOT_FOUND, message)
}

/// Logs the cause and answers `503`; callers never echo database errors.
pub fn database_unavailable(cause: &sqlx::Error) -> Response {
    tracing::warn!(error = %cause, "database error");
    platform::error(
        StatusCode::SERVICE_UNAVAILABLE,
        error::DATABASE_UNAVAILABLE,
        "service temporarily unavailable",
    )
}

pub fn no_content() -> Response {
    StatusCode::NO_CONTENT.into_response()
}

/// Address used for the per-address failure limit. nginx overwrites `X-Forwarded-For` with
/// the peer address, so the last entry is the one the proxy saw.
pub fn client_address(headers: &HeaderMap) -> String {
    headers
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok())
        .and_then(|list| list.rsplit(',').next())
        .map(str::trim)
        .filter(|address| !address.is_empty() && address.len() <= 64)
        .unwrap_or("unknown")
        .to_owned()
}

/// True for a PostgreSQL unique-constraint violation.
pub fn is_unique_violation(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .is_some_and(|db| db.code().as_deref() == Some("23505"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_forwarded_address_is_used() {
        let mut headers = HeaderMap::new();
        assert_eq!(client_address(&headers), "unknown");
        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static("1.1.1.1, 2.2.2.2"),
        );
        assert_eq!(client_address(&headers), "2.2.2.2");
        headers.insert("x-forwarded-for", HeaderValue::from_static("  "));
        assert_eq!(client_address(&headers), "unknown");
    }
}
