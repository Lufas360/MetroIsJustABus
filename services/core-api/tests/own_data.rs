//! AUTH-009: a handler gets the account id from the verified principal only, so account A
//! cannot read account B's data by naming B's id. The route below is a stand-in for the
//! own-data routes that features 006 and 011 add.

mod common;

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use common::{Api, bearer, insert_account, insert_device, insert_key, state};
use contracts::auth::{Access, Role};
use core_api::AppState;
use platform::auth::{Caller, PrincipalExt, authorize};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

/// Returns the email of the signed-in account. The id in the path is deliberately unused.
async fn profile(
    State(state): State<AppState>,
    Caller(principal): Caller,
    Path(_requested): Path<Uuid>,
) -> Response {
    let Some(id) = principal.account_id() else {
        return StatusCode::FORBIDDEN.into_response();
    };
    let email: String = sqlx::query_scalar("SELECT email FROM accounts WHERE id = $1")
        .bind(id)
        .fetch_one(&state.db)
        .await
        .unwrap();
    Json(json!({ "id": id, "email": email })).into_response()
}

fn api(pool: PgPool) -> Api {
    let state = state(pool);
    let route = authorize(get(profile), state.auth.clone(), Access::Account);
    Api {
        app: Router::new()
            .route("/accounts/{id}/profile", route)
            .with_state(state),
    }
}

#[sqlx::test]
async fn naming_another_accounts_id_never_returns_that_accounts_data(pool: PgPool) {
    let a = insert_account(&pool, "a@example.com", Role::Passenger, "a long password").await;
    let b = insert_account(&pool, "b@example.com", Role::Passenger, "a long password").await;
    let api = api(pool);

    let own = api
        .get(
            &format!("/accounts/{a}/profile"),
            &[("authorization", &bearer(a, Role::Passenger))],
        )
        .await;
    assert_eq!(own.json["email"], "a@example.com");

    let asking_for_b = api
        .get(
            &format!("/accounts/{b}/profile"),
            &[("authorization", &bearer(a, Role::Passenger))],
        )
        .await;
    assert_eq!(asking_for_b.status, StatusCode::OK);
    assert_eq!(
        asking_for_b.json["email"], "a@example.com",
        "still A's own data"
    );
    assert_ne!(asking_for_b.json["id"], json!(b));
    assert!(!asking_for_b.json.to_string().contains("b@example.com"));
}

#[sqlx::test]
async fn a_device_or_anonymous_caller_gets_no_account_data(pool: PgPool) {
    let a = insert_account(&pool, "a@example.com", Role::Passenger, "a long password").await;
    insert_device(&pool, "bus-test", contracts::auth::DeviceType::Bus).await;
    insert_key(&pool, "bus-test", "mk_bus-test-key").await;
    let api = api(pool);
    let path = format!("/accounts/{a}/profile");

    assert_eq!(api.get(&path, &[]).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        api.get(&path, &[("x-device-key", "mk_bus-test-key")])
            .await
            .status,
        StatusCode::FORBIDDEN
    );
}
