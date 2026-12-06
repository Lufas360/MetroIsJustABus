use std::{convert::Infallible, sync::atomic::Ordering, time::Duration};

use axum::{
    Json, Router,
    extract::{
        Path, Query, State,
        rejection::{JsonRejection, QueryRejection},
    },
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{
        IntoResponse, Response,
        sse::{Event as SseEvent, KeepAlive, Sse},
    },
    routing::{delete, get, post},
};
use chrono::{DateTime, Utc};
use contracts::{api::ApiError, auth::Role};
use futures::{StreamExt, stream};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use tokio::{
    sync::broadcast,
    time::{Instant, timeout_at},
};
use uuid::Uuid;

use crate::{AppState, InboxItem, LiveNotification, cursor, migration_error, unix_now};

#[derive(Debug, FromRow, Serialize)]
struct Subscription {
    id: Uuid,
    target_kind: String,
    target_id: String,
    created_at: DateTime<Utc>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateSubscription {
    target_kind: String,
    target_id: String,
}

#[derive(Deserialize)]
struct ListQuery {
    since: Option<String>,
    limit: Option<u32>,
}

#[derive(Serialize)]
struct InboxPage {
    items: Vec<InboxItem>,
    next_since: Option<String>,
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route(
            "/api/v1/subscriptions",
            get(list_subscriptions).post(create_subscription),
        )
        .route("/api/v1/subscriptions/{id}", delete(delete_subscription))
        .route("/api/v1/notifications", get(list_notifications))
        .route("/api/v1/notifications/{id}/read", post(mark_read))
        .route("/api/v1/notifications/stream", get(notification_stream))
        .with_state(state)
}

fn api_error(status: StatusCode, code: &'static str, message: &'static str) -> Response {
    let body = Json(ApiError {
        error: code.to_owned(),
        message: message.to_owned(),
        requirement: None,
    });
    let mut response = (status, body).into_response();
    if status == StatusCode::UNAUTHORIZED {
        response
            .headers_mut()
            .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    }
    response
}

enum RequestFailure {
    Unauthenticated,
    Forbidden,
    MigrationsNotReady,
}

impl RequestFailure {
    fn response(self) -> Response {
        match self {
            Self::Unauthenticated => api_error(
                StatusCode::UNAUTHORIZED,
                "unauthenticated",
                "authentication required",
            ),
            Self::Forbidden => api_error(StatusCode::FORBIDDEN, "forbidden", "not allowed"),
            Self::MigrationsNotReady => migration_error(),
        }
    }
}

fn authenticate(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<contracts::auth::SessionClaims, RequestFailure> {
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let value = values.next().ok_or(RequestFailure::Unauthenticated)?;
    if values.next().is_some() {
        return Err(RequestFailure::Unauthenticated);
    }
    let value = value
        .to_str()
        .ok()
        .filter(|value| value.len() <= 4096)
        .ok_or(RequestFailure::Unauthenticated)?;
    let (scheme, token) = value
        .split_once(' ')
        .ok_or(RequestFailure::Unauthenticated)?;
    if !scheme.eq_ignore_ascii_case("Bearer") || token.is_empty() {
        return Err(RequestFailure::Unauthenticated);
    }
    let now = unix_now();
    let claims = state
        .session_verifier
        .verify(token, now)
        .map_err(|_| RequestFailure::Unauthenticated)?;
    if now >= claims.exp {
        return Err(RequestFailure::Unauthenticated);
    }
    if claims.role != Role::Passenger {
        return Err(RequestFailure::Forbidden);
    }
    Ok(claims)
}

fn data_ready(state: &AppState) -> Result<(), RequestFailure> {
    if state.migrations_ready.load(Ordering::Acquire) {
        Ok(())
    } else {
        Err(RequestFailure::MigrationsNotReady)
    }
}

async fn list_subscriptions(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let claims = match authenticate(&state, &headers) {
        Ok(claims) => claims,
        Err(failure) => return failure.response(),
    };
    if let Err(failure) = data_ready(&state) {
        return failure.response();
    }
    match sqlx::query_as::<_, Subscription>(
        "SELECT id, target_kind, target_id, created_at FROM subscriptions \
         WHERE account_id = $1 ORDER BY created_at, id",
    )
    .bind(claims.sub)
    .fetch_all(&state.db)
    .await
    {
        Ok(subscriptions) => Json(subscriptions).into_response(),
        Err(error) => {
            tracing::warn!(%error, "cannot list subscriptions");
            api_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "database_unavailable",
                "service temporarily unavailable",
            )
        }
    }
}

async fn create_subscription(
    State(state): State<AppState>,
    headers: HeaderMap,
    payload: Result<Json<CreateSubscription>, JsonRejection>,
) -> Response {
    let claims = match authenticate(&state, &headers) {
        Ok(claims) => claims,
        Err(failure) => return failure.response(),
    };
    if let Err(failure) = data_ready(&state) {
        return failure.response();
    }
    let Json(request) = match payload {
        Ok(payload) => payload,
        Err(_) => {
            return api_error(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_request",
                "invalid subscription request",
            );
        }
    };
    if !matches!(request.target_kind.as_str(), "line" | "stop" | "trip")
        || request.target_id.trim().is_empty()
        || request.target_id.len() > 512
    {
        return api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_request",
            "invalid subscription target",
        );
    }
    let inserted = sqlx::query_as::<_, Subscription>(
        "INSERT INTO subscriptions (id, account_id, target_kind, target_id) \
         VALUES ($1, $2, $3, $4) \
         ON CONFLICT (account_id, target_kind, target_id) DO NOTHING \
         RETURNING id, target_kind, target_id, created_at",
    )
    .bind(Uuid::new_v4())
    .bind(claims.sub)
    .bind(&request.target_kind)
    .bind(&request.target_id)
    .fetch_optional(&state.db)
    .await;
    match inserted {
        Ok(Some(subscription)) => (StatusCode::CREATED, Json(subscription)).into_response(),
        Ok(None) => match sqlx::query_as::<_, Subscription>(
            "SELECT id, target_kind, target_id, created_at FROM subscriptions \
             WHERE account_id = $1 AND target_kind = $2 AND target_id = $3",
        )
        .bind(claims.sub)
        .bind(&request.target_kind)
        .bind(&request.target_id)
        .fetch_one(&state.db)
        .await
        {
            Ok(subscription) => (StatusCode::OK, Json(subscription)).into_response(),
            Err(error) => {
                tracing::warn!(%error, "cannot return existing subscription");
                api_error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "database_unavailable",
                    "service temporarily unavailable",
                )
            }
        },
        Err(error) => {
            tracing::warn!(%error, "cannot create subscription");
            api_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "database_unavailable",
                "service temporarily unavailable",
            )
        }
    }
}

async fn delete_subscription(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let claims = match authenticate(&state, &headers) {
        Ok(claims) => claims,
        Err(failure) => return failure.response(),
    };
    let Ok(id) = Uuid::parse_str(&id) else {
        return api_error(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "id must be a UUID",
        );
    };
    if let Err(failure) = data_ready(&state) {
        return failure.response();
    }
    match sqlx::query("DELETE FROM subscriptions WHERE id = $1 AND account_id = $2")
        .bind(id)
        .bind(claims.sub)
        .execute(&state.db)
        .await
    {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => {
            tracing::warn!(%error, "cannot delete subscription");
            api_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "database_unavailable",
                "service temporarily unavailable",
            )
        }
    }
}

async fn list_notifications(
    State(state): State<AppState>,
    headers: HeaderMap,
    query: Result<Query<ListQuery>, QueryRejection>,
) -> Response {
    let claims = match authenticate(&state, &headers) {
        Ok(claims) => claims,
        Err(failure) => return failure.response(),
    };
    let Query(query) = match query {
        Ok(query) => query,
        Err(_) => {
            return api_error(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "invalid query parameters",
            );
        }
    };
    if let Err(failure) = data_ready(&state) {
        return failure.response();
    }
    let limit = query.limit.unwrap_or(50);
    if !(1..=100).contains(&limit) {
        return api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_request",
            "limit must be between 1 and 100",
        );
    }
    let after = match query.since {
        Some(value) => match cursor::decode(&value, claims.sub, &state.cursor_secret) {
            Ok(sequence) => sequence,
            Err(_) => {
                return api_error(
                    StatusCode::BAD_REQUEST,
                    "invalid_cursor",
                    "invalid inbox cursor",
                );
            }
        },
        None => 0,
    };
    let rows = match sqlx::query_as::<_, InboxItem>(
        "SELECT id, title, body, created_at, read_at, delivery_sequence \
         FROM notifications WHERE account_id = $1 AND delivery_sequence > $2 \
         ORDER BY delivery_sequence ASC LIMIT $3",
    )
    .bind(claims.sub)
    .bind(after)
    .bind(i64::from(limit))
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::warn!(%error, "cannot list notifications");
            return api_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "database_unavailable",
                "service temporarily unavailable",
            );
        }
    };
    let next_since = rows
        .last()
        .map(|row| cursor::encode(claims.sub, row.delivery_sequence, &state.cursor_secret));
    Json(InboxPage {
        items: rows,
        next_since,
    })
    .into_response()
}

async fn mark_read(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let claims = match authenticate(&state, &headers) {
        Ok(claims) => claims,
        Err(failure) => return failure.response(),
    };
    let Ok(id) = Uuid::parse_str(&id) else {
        return api_error(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "id must be a UUID",
        );
    };
    if let Err(failure) = data_ready(&state) {
        return failure.response();
    }
    match sqlx::query_as::<_, InboxItem>(
        "UPDATE notifications SET read_at = COALESCE(read_at, now()) \
         WHERE id = $1 AND account_id = $2 \
         RETURNING id, title, body, created_at, read_at, delivery_sequence",
    )
    .bind(id)
    .bind(claims.sub)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(item)) => Json(item).into_response(),
        Ok(None) => api_error(StatusCode::NOT_FOUND, "not_found", "notification not found"),
        Err(error) => {
            tracing::warn!(%error, "cannot mark notification read");
            api_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "database_unavailable",
                "service temporarily unavailable",
            )
        }
    }
}

async fn notification_stream(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let claims = match authenticate(&state, &headers) {
        Ok(claims) => claims,
        Err(failure) => return failure.response(),
    };
    if let Err(failure) = data_ready(&state) {
        return failure.response();
    }
    let receiver = state.live.subscribe();
    let expiry = Instant::now() + Duration::from_secs(claims.exp.saturating_sub(unix_now()));
    let stream = stream::once(async { Ok::<_, Infallible>(SseEvent::default().comment("ready")) })
        .chain(stream::unfold(
            (receiver, expiry, false, claims.sub),
            |(mut receiver, expiry, expired, account_id): (
                broadcast::Receiver<LiveNotification>,
                Instant,
                bool,
                Uuid,
            )| async move {
                if expired {
                    return None;
                }
                loop {
                    match timeout_at(expiry, receiver.recv()).await {
                        Err(_) => {
                            let event = SseEvent::default().event("auth_expired").data("{}");
                            return Some((
                                Ok::<_, Infallible>(event),
                                (receiver, expiry, true, account_id),
                            ));
                        }
                        Ok(Err(broadcast::error::RecvError::Lagged(_))) => continue,
                        Ok(Err(broadcast::error::RecvError::Closed)) => return None,
                        Ok(Ok(notification)) if notification.account_id != account_id => continue,
                        Ok(Ok(notification)) => {
                            let Ok(data) = serde_json::to_string(&notification.item) else {
                                continue;
                            };
                            let event = SseEvent::default()
                                .event("notification")
                                .id(notification.cursor)
                                .data(data);
                            return Some((
                                Ok::<_, Infallible>(event),
                                (receiver, expiry, false, account_id),
                            ));
                        }
                    }
                }
            },
        ));
    Sse::new(stream)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request};
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    const SECRET: &str = "notifications-test-session-secret-32bytes";

    #[test]
    fn inbox_cursor_is_not_accepted_for_another_account() {
        let account = Uuid::new_v4();
        let encoded = cursor::encode(account, 5, b"secret");
        assert!(cursor::decode(&encoded, Uuid::new_v4(), b"secret").is_err());
    }

    #[tokio::test]
    async fn stream_sends_ready_and_owner_notification() {
        let pool = sqlx::PgPool::connect_lazy("postgres://unused").unwrap();
        let state = AppState::new(pool, SECRET.to_owned()).unwrap();
        state.migrations_ready.store(true, Ordering::Release);
        let account = Uuid::new_v4();
        let token =
            platform::auth::issue_session(SECRET.as_bytes(), account, Role::Passenger, unix_now())
                .unwrap();

        let response = router(state.clone())
            .oneshot(
                Request::builder()
                    .uri("/api/v1/notifications/stream")
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        let mut body = response.into_body();
        let ready = tokio::time::timeout(Duration::from_secs(1), body.frame())
            .await
            .expect("ready frame timed out")
            .unwrap()
            .unwrap()
            .into_data()
            .unwrap();
        assert!(String::from_utf8_lossy(&ready).contains("ready"));

        let foreign_account = Uuid::new_v4();
        state
            .live
            .send(crate::LiveNotification {
                account_id: foreign_account,
                cursor: cursor::encode(foreign_account, 1, &state.cursor_secret),
                item: crate::InboxItem {
                    id: Uuid::new_v4(),
                    title: "Foreign".into(),
                    body: "Must not cross accounts".into(),
                    created_at: Utc::now(),
                    read_at: None,
                    delivery_sequence: 1,
                },
            })
            .unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(100), body.frame())
                .await
                .is_err()
        );

        let item = crate::InboxItem {
            id: Uuid::new_v4(),
            title: "Title".into(),
            body: "Body".into(),
            created_at: Utc::now(),
            read_at: None,
            delivery_sequence: 1,
        };
        state
            .live
            .send(crate::LiveNotification {
                account_id: account,
                cursor: cursor::encode(account, 1, &state.cursor_secret),
                item,
            })
            .unwrap();

        let notification = tokio::time::timeout(Duration::from_secs(1), body.frame())
            .await
            .expect("notification frame timed out")
            .unwrap()
            .unwrap()
            .into_data()
            .unwrap();
        let text = String::from_utf8_lossy(&notification);
        assert!(text.contains("event: notification"));
        assert!(text.contains("data:"));
    }

    #[tokio::test]
    async fn open_stream_emits_auth_expired_and_closes() {
        let pool = sqlx::PgPool::connect_lazy("postgres://unused").unwrap();
        let state = AppState::new(pool, SECRET.to_owned()).unwrap();
        state.migrations_ready.store(true, Ordering::Release);
        let account = Uuid::new_v4();
        let token = platform::auth::issue_session(
            SECRET.as_bytes(),
            account,
            Role::Passenger,
            unix_now().saturating_sub(3599),
        )
        .unwrap();

        let response = router(state.clone())
            .oneshot(
                Request::builder()
                    .uri("/api/v1/notifications/stream")
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        let mut body = response.into_body();
        let ready = tokio::time::timeout(Duration::from_secs(1), body.frame())
            .await
            .expect("ready frame timed out")
            .unwrap()
            .unwrap()
            .into_data()
            .unwrap();
        assert!(String::from_utf8_lossy(&ready).contains("ready"));

        let mut saw_auth_expired = false;
        loop {
            let frame = tokio::time::timeout(Duration::from_secs(3), body.frame())
                .await
                .expect("auth_expired frame timed out");
            match frame {
                Some(Ok(frame)) => {
                    if let Ok(data) = frame.into_data() {
                        saw_auth_expired |= String::from_utf8_lossy(&data).contains("auth_expired");
                        if saw_auth_expired {
                            break;
                        }
                    }
                }
                Some(Err(error)) => panic!("stream frame failed: {error}"),
                None => break,
            }
        }
        assert!(saw_auth_expired, "stream closed before auth_expired");

        let closed = tokio::time::timeout(Duration::from_secs(5), body.frame())
            .await
            .expect("stream did not close in time");
        assert!(closed.is_none());
    }

    #[tokio::test]
    async fn expired_stream_token_is_rejected() {
        let pool = sqlx::PgPool::connect_lazy("postgres://unused").unwrap();
        let state = AppState::new(pool, SECRET.to_owned()).unwrap();
        state.migrations_ready.store(true, Ordering::Release);
        let account = Uuid::new_v4();
        let token =
            platform::auth::issue_session(SECRET.as_bytes(), account, Role::Passenger, 0).unwrap();

        let response = router(state)
            .oneshot(
                Request::builder()
                    .uri("/api/v1/notifications/stream")
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
}
