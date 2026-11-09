//! Answer states shared by the consultation routes (NET-020, NET-026, R9, R14, R19).

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
};
use contracts::network::error;
use sqlx::{PgPool, Postgres, Transaction};

use crate::http;

pub fn invalid_date() -> Response {
    platform::error(
        StatusCode::BAD_REQUEST,
        error::INVALID_DATE,
        "date must be a real date written as YYYY-MM-DD",
    )
}

pub fn invalid_query() -> Response {
    platform::error(
        StatusCode::BAD_REQUEST,
        error::INVALID_QUERY,
        "give exactly one of line and stop",
    )
}

pub fn trip_out_of_service() -> Response {
    platform::error(
        StatusCode::GONE,
        error::TRIP_OUT_OF_SERVICE,
        "this planned trip was removed from service",
    )
}

pub fn network_not_loaded() -> Response {
    platform::error(
        StatusCode::SERVICE_UNAVAILABLE,
        error::NETWORK_NOT_LOADED,
        "network data has not been loaded yet",
    )
}

/// An answer other than success. Boxed because a response is large.
pub struct Fail(Box<Response>);

pub type Answer<T> = Result<T, Fail>;

impl IntoResponse for Fail {
    fn into_response(self) -> Response {
        *self.0
    }
}

impl From<Response> for Fail {
    fn from(response: Response) -> Self {
        Self(Box::new(response))
    }
}

impl From<sqlx::Error> for Fail {
    fn from(cause: sqlx::Error) -> Self {
        http::database_unavailable(&cause).into()
    }
}

/// Opens the transaction of one consultation: every statement sees the same snapshot (R9),
/// and a stuck query ends within the time limit (R19).
pub async fn begin_read(pool: &PgPool) -> Answer<Transaction<'static, Postgres>> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL statement_timeout = '3s'")
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}

/// Answers `network_not_loaded` before the first load, so an empty database never reads as
/// "no service". A database error stays `database_unavailable` (NET-026).
pub async fn require_loaded(tx: &mut Transaction<'static, Postgres>) -> Answer<()> {
    let loaded = sqlx::query_scalar::<_, bool>("SELECT true FROM network_snapshot")
        .fetch_optional(&mut **tx)
        .await?;
    match loaded {
        Some(_) => Ok(()),
        None => Err(network_not_loaded().into()),
    }
}
