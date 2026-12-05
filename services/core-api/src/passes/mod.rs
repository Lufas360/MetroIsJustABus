//! Passes and renewal (feature 011): the 3-day pass and the auto-renewing monthly pass.
//! Pure rules live in [`period`] and [`step`]; every function that depends on time takes
//! `now` as an argument (research R12). [`cancel_renewal`] is the passenger's route.

pub mod job;
pub mod period;
pub mod step;
pub mod store;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use platform::auth::{Caller, PrincipalExt};
use uuid::Uuid;

use crate::{
    AppState,
    http::{database_unavailable, not_found, unauthenticated},
};

/// `DELETE /api/v1/tickets/{id}/renewal` (FR-22, PAS-008): the owner of a monthly pass
/// switches renewal off. The stored card is erased, no further charge is made and the pass
/// stays valid until the end of the period already paid, or of the grace period. Repeating it
/// is `204` and changes nothing. Another account's pass, a missing or malformed id, a ticket
/// that is not a monthly pass and a pass that has expired are all the same `404`
/// (AUTH-009); there is no way to switch renewal back on.
pub async fn cancel_renewal(
    State(state): State<AppState>,
    Caller(principal): Caller,
    Path(id): Path<String>,
) -> Response {
    let Some(account_id) = principal.account_id() else {
        return unauthenticated();
    };
    let Ok(ticket_id) = Uuid::parse_str(&id) else {
        return not_found("no such pass");
    };
    match store::cancel(&state.db, account_id, ticket_id).await {
        Err(error) => database_unavailable(&error),
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => not_found("no such pass"),
    }
}
