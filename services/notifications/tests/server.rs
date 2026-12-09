//! PostgreSQL-backed notification server and event-processing contracts (008, FR-32..35).

use std::{sync::atomic::Ordering, time::Duration};

use axum::{
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header},
    response::Response,
};
use contracts::{
    Event,
    auth::Role,
    core_events::{
        DisruptionChanged, DisruptionKind, DisruptionScope, DisruptionSource, DisruptionStatus,
        PassRenewal, RenewalOutcome,
    },
};
use notifications::{AppState, api, cursor};
use platform::auth::issue_session;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

const SECRET: &str = "notifications-test-session-secret-32bytes";

fn bearer(account: Uuid, role: Role) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let token = issue_session(SECRET.as_bytes(), account, role, now).unwrap();
    format!("Bearer {token}")
}

fn ready_state(pool: PgPool) -> AppState {
    let state = AppState::new(pool, SECRET.to_owned()).unwrap();
    state.migrations_ready.store(true, Ordering::Release);
    state
}

async fn call(
    state: &AppState,
    method: Method,
    path: &str,
    authorization: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let response = call_response(state, method, path, authorization, body).await;
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
    (status, json)
}

async fn call_response(
    state: &AppState,
    method: Method,
    path: &str,
    authorization: Option<&str>,
    body: Option<Value>,
) -> Response {
    let mut request = Request::builder().method(method).uri(path);
    if let Some(auth) = authorization {
        request = request.header("authorization", auth);
    }
    let body = match body {
        Some(body) => {
            request = request.header("content-type", "application/json");
            Body::from(serde_json::to_vec(&body).unwrap())
        }
        None => Body::empty(),
    };
    api::router(state.clone())
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap()
}

fn disruption_event(
    event_id: Uuid,
    status: DisruptionStatus,
    scopes: Vec<DisruptionScope>,
) -> Value {
    let event = DisruptionChanged {
        disruption_id: Uuid::new_v4(),
        dated_trip_id: None,
        scopes,
        kind: DisruptionKind::Delay,
        status,
        source: DisruptionSource::Telemetry,
        delay_minutes: Some(11),
        description: "Delayed by more than 5 minutes.".into(),
        starts_at: None,
        ends_at: None,
    };
    json!({
        "event_id": event_id,
        "event_type": DisruptionChanged::TYPE,
        "schema_version": DisruptionChanged::VERSION,
        "occurred_at": "2026-12-05T00:00:00Z",
        "data": event,
    })
}

#[sqlx::test(migrator = "notifications::MIGRATOR")]
async fn subscription_crud_is_passenger_owned_and_idempotent(pool: PgPool) {
    let state = ready_state(pool.clone());
    let account_a = Uuid::new_v4();
    let account_b = Uuid::new_v4();
    let auth_a = bearer(account_a, Role::Passenger);
    let auth_b = bearer(account_b, Role::Passenger);

    let (status, created) = call(
        &state,
        Method::POST,
        "/api/v1/subscriptions",
        Some(&auth_a),
        Some(json!({"target_kind":"line", "target_id":"U1"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let created_id = created["id"].as_str().unwrap();

    let (status, duplicate) = call(
        &state,
        Method::POST,
        "/api/v1/subscriptions",
        Some(&auth_a),
        Some(json!({"target_kind":"line", "target_id":"U1"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(created["id"], duplicate["id"]);

    let (status, list) = call(
        &state,
        Method::GET,
        "/api/v1/subscriptions",
        Some(&auth_b),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list.as_array().unwrap().len(), 0);

    let (status, _) = call(
        &state,
        Method::DELETE,
        &format!("/api/v1/subscriptions/{created_id}"),
        Some(&auth_b),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, list) = call(
        &state,
        Method::GET,
        "/api/v1/subscriptions",
        Some(&auth_a),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list.as_array().unwrap().len(), 1);

    for _ in 0..2 {
        let (status, _) = call(
            &state,
            Method::DELETE,
            &format!("/api/v1/subscriptions/{created_id}"),
            Some(&auth_a),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }
}

#[tokio::test]
async fn malformed_extractors_authenticate_before_returning_json_errors() {
    let pool = sqlx::postgres::PgPoolOptions::new()
        .connect_lazy("postgres://metro:metro@127.0.0.1:5432/notifications")
        .unwrap();
    let state = ready_state(pool);
    let malformed_requests = [
        (Method::DELETE, "/api/v1/subscriptions/not-a-uuid"),
        (Method::POST, "/api/v1/notifications/not-a-uuid/read"),
        (Method::GET, "/api/v1/notifications?limit=abc"),
    ];

    for (method, path) in malformed_requests {
        let response = call_response(&state, method.clone(), path, None, None).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(response.headers()[header::WWW_AUTHENTICATE], "Bearer");
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["error"], "unauthenticated");

        let (status, body) = call(
            &state,
            method,
            path,
            Some(&bearer(Uuid::new_v4(), Role::Passenger)),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["error"], "invalid_request");
    }

    let (status, body) = call(
        &state,
        Method::GET,
        "/api/v1/notifications?limit=101",
        Some(&bearer(Uuid::new_v4(), Role::Passenger)),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"], "invalid_request");

    for role in [Role::Operator, Role::Admin] {
        let response = call_response(
            &state,
            Method::GET,
            "/api/v1/notifications",
            Some(&bearer(Uuid::new_v4(), role)),
            None,
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["error"], "forbidden");
    }
}

/// FR-46, FR-43, AUD-010: the inbox and the subscriptions are for the passenger who owns them.
/// Every route is checked against every kind of caller, the same way `history_visibility.rs` in
/// `core-api` checks the routes it owns. A device holds a key, not a session, so it has none to
/// present here and is refused as unauthenticated.
#[sqlx::test(migrator = "notifications::MIGRATOR")]
async fn every_notification_route_is_for_passengers_only(pool: PgPool) {
    let state = ready_state(pool);
    let id = Uuid::new_v4();
    let routes = [
        (Method::GET, "/api/v1/subscriptions".to_owned()),
        (Method::POST, "/api/v1/subscriptions".to_owned()),
        (Method::DELETE, format!("/api/v1/subscriptions/{id}")),
        (Method::GET, "/api/v1/notifications".to_owned()),
        (Method::POST, format!("/api/v1/notifications/{id}/read")),
        (Method::GET, "/api/v1/notifications/stream".to_owned()),
    ];
    for (method, path) in routes {
        // No session: unauthenticated.
        let response = call_response(&state, method.clone(), &path, None, None).await;
        assert_eq!(
            response.status(),
            StatusCode::UNAUTHORIZED,
            "{method} {path}"
        );

        // A device key and no session: unauthenticated, never served.
        let request = Request::builder()
            .method(method.clone())
            .uri(&path)
            .header("x-device-key", "mk_test-device-key-000000000000000000000")
            .body(Body::empty())
            .unwrap();
        let response = api::router(state.clone()).oneshot(request).await.unwrap();
        assert_eq!(
            response.status(),
            StatusCode::UNAUTHORIZED,
            "device {method} {path}"
        );

        // Staff are signed in and refused: forbidden.
        for role in [Role::Operator, Role::Admin] {
            let response = call_response(
                &state,
                method.clone(),
                &path,
                Some(&bearer(Uuid::new_v4(), role)),
                None,
            )
            .await;
            assert_eq!(
                response.status(),
                StatusCode::FORBIDDEN,
                "{role:?} {method} {path}"
            );
        }

        // A passenger is served: the route answers for itself, with anything but a refusal.
        let response = call_response(
            &state,
            method.clone(),
            &path,
            Some(&bearer(Uuid::new_v4(), Role::Passenger)),
            None,
        )
        .await;
        assert!(
            response.status() != StatusCode::UNAUTHORIZED
                && response.status() != StatusCode::FORBIDDEN,
            "a passenger was refused {method} {path} with {}",
            response.status()
        );
    }
}

#[sqlx::test(migrator = "notifications::MIGRATOR")]
async fn disruption_and_renewal_events_are_deduplicated_and_owner_scoped(pool: PgPool) {
    let state = ready_state(pool.clone());
    let account = Uuid::new_v4();
    let other = Uuid::new_v4();

    sqlx::query(
        "INSERT INTO subscriptions (id, account_id, target_kind, target_id) VALUES ($1, $2, 'line', 'U1')",
    )
    .bind(Uuid::new_v4())
    .bind(account)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO subscriptions (id, account_id, target_kind, target_id) VALUES ($1, $2, 'stop', 'STOP-1')",
    )
    .bind(Uuid::new_v4())
    .bind(account)
    .execute(&pool)
    .await
    .unwrap();

    let event_id = Uuid::new_v4();
    let envelope = disruption_event(
        event_id,
        DisruptionStatus::Active,
        vec![
            DisruptionScope::Line("U1".into()),
            DisruptionScope::Stop("STOP-1".into()),
        ],
    );
    let payload = serde_json::to_vec(&envelope).unwrap();
    notifications::events::process_event(&state, &payload)
        .await
        .unwrap();
    notifications::events::process_event(&state, &payload)
        .await
        .unwrap();

    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE account_id = $1 AND event_id = $2",
    )
    .bind(account)
    .bind(event_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 1);

    for (outcome, should_notify) in [
        (RenewalOutcome::Renewed, true),
        (RenewalOutcome::RetryScheduled, false),
        (RenewalOutcome::Expired, true),
    ] {
        let renewal_event_id = Uuid::new_v4();
        let renewal = json!({
            "ticket_id": Uuid::new_v4(),
            "account_id": account,
            "attempt": 1,
            "outcome": outcome,
        });
        let envelope = json!({
            "event_id": renewal_event_id,
            "event_type": PassRenewal::TYPE,
            "schema_version": PassRenewal::VERSION,
            "occurred_at": "2026-12-05T00:00:00Z",
            "data": renewal,
        });
        notifications::events::process_event(&state, &serde_json::to_vec(&envelope).unwrap())
            .await
            .unwrap();
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM notifications WHERE account_id = $1 AND event_id = $2",
        )
        .bind(account)
        .bind(renewal_event_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(count, i64::from(should_notify));
    }

    for status in [DisruptionStatus::Closed, DisruptionStatus::Dismissed] {
        let closing_event_id = Uuid::new_v4();
        let closing = disruption_event(
            closing_event_id,
            status,
            vec![DisruptionScope::Line("U1".into())],
        );
        let closing_payload = serde_json::to_vec(&closing).unwrap();
        notifications::events::process_event(&state, &closing_payload)
            .await
            .unwrap();
        notifications::events::process_event(&state, &closing_payload)
            .await
            .unwrap();
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM notifications WHERE account_id = $1 AND event_id = $2",
        )
        .bind(account)
        .bind(closing_event_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(count, 1);
    }

    let auth = bearer(account, Role::Passenger);
    let other_auth = bearer(other, Role::Passenger);
    let (status, page) = call(
        &state,
        Method::GET,
        "/api/v1/notifications?limit=2",
        Some(&auth),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(page["items"].as_array().unwrap().len(), 2);

    let (status, page) = call(
        &state,
        Method::GET,
        "/api/v1/notifications",
        Some(&other_auth),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(page["items"].as_array().unwrap().len(), 0);
}

#[sqlx::test(migrator = "notifications::MIGRATOR")]
async fn inbox_cursor_and_mark_read_are_idempotent_and_owner_scoped(pool: PgPool) {
    let state = ready_state(pool.clone());
    let account_a = Uuid::new_v4();
    let account_b = Uuid::new_v4();

    let mut notification_ids = Vec::new();
    for (sequence, created_at) in [
        (1_i64, "2026-12-06T00:00:02Z"),
        (2_i64, "2026-12-06T00:00:01Z"),
    ] {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO notifications (id, account_id, event_id, title, body, delivery_sequence, created_at) \
             VALUES ($1, $2, $3, 'Title', 'Body', $4, $5::timestamptz)",
        )
        .bind(id)
        .bind(account_a)
        .bind(Uuid::new_v4())
        .bind(sequence)
        .bind(created_at)
        .execute(&pool)
        .await
        .unwrap();
        notification_ids.push(id);
        sqlx::query(
            "INSERT INTO notification_counters (account_id, last_sequence) VALUES ($1, $2) \
             ON CONFLICT (account_id) DO UPDATE SET last_sequence = GREATEST(notification_counters.last_sequence, EXCLUDED.last_sequence)",
        )
        .bind(account_a)
        .bind(sequence)
        .execute(&pool)
        .await
        .unwrap();
    }

    let auth_a = bearer(account_a, Role::Passenger);
    let auth_b = bearer(account_b, Role::Passenger);
    let (status, first) = call(
        &state,
        Method::GET,
        "/api/v1/notifications?limit=1",
        Some(&auth_a),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(first["items"].as_array().unwrap().len(), 1);
    assert_eq!(first["items"][0]["id"], notification_ids[0].to_string());
    let next_since = first["next_since"].as_str().unwrap();

    let (status, second) = call(
        &state,
        Method::GET,
        &format!("/api/v1/notifications?since={next_since}&limit=1"),
        Some(&auth_a),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(second["items"].as_array().unwrap().len(), 1);
    assert_eq!(second["items"][0]["id"], notification_ids[1].to_string());
    assert!(
        first["items"][0]["created_at"].as_str().unwrap()
            > second["items"][0]["created_at"].as_str().unwrap()
    );

    let id = first["items"][0]["id"].as_str().unwrap();
    let (status, read) = call(
        &state,
        Method::POST,
        &format!("/api/v1/notifications/{id}/read"),
        Some(&auth_a),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let read_at = read["read_at"].clone();

    let (status, repeated) = call(
        &state,
        Method::POST,
        &format!("/api/v1/notifications/{id}/read"),
        Some(&auth_a),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(repeated["read_at"], read_at);

    let (status, _) = call(
        &state,
        Method::POST,
        &format!("/api/v1/notifications/{id}/read"),
        Some(&auth_b),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, empty) = call(
        &state,
        Method::GET,
        &format!("/api/v1/notifications?since={next_since}&limit=1"),
        Some(&auth_b),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(empty["error"], "invalid_cursor");
}

#[sqlx::test(migrator = "notifications::MIGRATOR")]
async fn transaction_lock_delays_later_sequence_until_first_commit(pool: PgPool) {
    let account = Uuid::new_v4();
    let state = ready_state(pool.clone());

    sqlx::query("INSERT INTO notification_counters (account_id, last_sequence) VALUES ($1, 0)")
        .bind(account)
        .execute(&pool)
        .await
        .unwrap();

    let mut transaction_a = pool.begin().await.unwrap();
    let sequence_a = notifications::events::allocate_sequence(&mut transaction_a, account)
        .await
        .unwrap();
    assert_eq!(sequence_a, 1);

    let pool_b = pool.clone();
    let mut transaction_b = tokio::spawn(async move {
        let mut transaction = pool_b.begin().await.unwrap();
        let sequence = notifications::events::allocate_sequence(&mut transaction, account)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO notifications (id, account_id, event_id, title, body, delivery_sequence) \
             VALUES ($1, $2, $3, 'Second', 'Committed after A', $4)",
        )
        .bind(Uuid::new_v4())
        .bind(account)
        .bind(Uuid::new_v4())
        .bind(sequence)
        .execute(&mut *transaction)
        .await
        .unwrap();
        transaction.commit().await.unwrap();
        sequence
    });

    assert!(
        tokio::time::timeout(Duration::from_millis(200), &mut transaction_b)
            .await
            .is_err()
    );

    sqlx::query(
        "INSERT INTO notifications (id, account_id, event_id, title, body, delivery_sequence) \
         VALUES ($1, $2, $3, 'First', 'Committed before B', $4)",
    )
    .bind(Uuid::new_v4())
    .bind(account)
    .bind(Uuid::new_v4())
    .bind(sequence_a)
    .execute(&mut *transaction_a)
    .await
    .unwrap();
    transaction_a.commit().await.unwrap();

    let sequence_b = transaction_b.await.unwrap();
    assert_eq!(sequence_b, 2);

    let auth = bearer(account, Role::Passenger);
    let (status, page) = call(
        &state,
        Method::GET,
        &format!(
            "/api/v1/notifications?since={}",
            cursor::encode(account, sequence_a, &state.cursor_secret)
        ),
        Some(&auth),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
    assert_eq!(page["items"][0]["title"], "Second");
}

#[sqlx::test(migrator = "notifications::MIGRATOR")]
async fn invalid_events_are_quarantined_once_and_later_valid_events_are_processed(pool: PgPool) {
    let state = ready_state(pool.clone());
    let account = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO subscriptions (id, account_id, target_kind, target_id) \
         VALUES ($1, $2, 'line', 'U1')",
    )
    .bind(Uuid::new_v4())
    .bind(account)
    .execute(&pool)
    .await
    .unwrap();

    let malformed_json = b"{".to_vec();
    let malformed_envelope = serde_json::to_vec(&json!({
        "event_id": Uuid::new_v4(),
        "event_type": DisruptionChanged::TYPE,
        "schema_version": DisruptionChanged::VERSION,
        "data": {}
    }))
    .unwrap();

    let invalid_data_id = Uuid::new_v4();
    let mut invalid_data = disruption_event(
        invalid_data_id,
        DisruptionStatus::Active,
        vec![DisruptionScope::Line("U1".into())],
    );
    invalid_data["data"] = json!({"scopes":"not-an-array"});
    let invalid_data = serde_json::to_vec(&invalid_data).unwrap();

    let mut unsupported_version = disruption_event(
        Uuid::new_v4(),
        DisruptionStatus::Active,
        vec![DisruptionScope::Line("U1".into())],
    );
    unsupported_version["schema_version"] = json!(2);
    let unsupported_version = serde_json::to_vec(&unsupported_version).unwrap();

    for payload in [
        malformed_json.as_slice(),
        malformed_envelope.as_slice(),
        invalid_data.as_slice(),
        invalid_data.as_slice(),
        unsupported_version.as_slice(),
    ] {
        notifications::events::process_event(&state, payload)
            .await
            .unwrap();
    }

    let anomaly_count: i64 = sqlx::query_scalar("SELECT count(*) FROM notification_anomalies")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(anomaly_count, 4);

    let stored_event_id: Option<Uuid> =
        sqlx::query_scalar("SELECT event_id FROM notification_anomalies WHERE payload = $1")
            .bind(&malformed_envelope)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(stored_event_id.is_some());

    let stored_event_type: Option<String> =
        sqlx::query_scalar("SELECT event_type FROM notification_anomalies WHERE payload = $1")
            .bind(&invalid_data)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored_event_type.as_deref(), Some(DisruptionChanged::TYPE));

    let valid_event = disruption_event(
        Uuid::new_v4(),
        DisruptionStatus::Active,
        vec![DisruptionScope::Line("U1".into())],
    );
    notifications::events::process_event(&state, &serde_json::to_vec(&valid_event).unwrap())
        .await
        .unwrap();

    let notification_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM notifications WHERE account_id = $1")
            .bind(account)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(notification_count, 1);
}

#[sqlx::test(migrator = "notifications::MIGRATOR")]
async fn database_failures_are_returned_and_never_quarantined(pool: PgPool) {
    let state = ready_state(pool.clone());

    sqlx::query(
        "ALTER TABLE notification_anomalies \
         ADD CONSTRAINT reject_anomaly_for_test CHECK (false)",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert!(
        notifications::events::process_event(&state, b"{")
            .await
            .is_err()
    );
    sqlx::query("ALTER TABLE notification_anomalies DROP CONSTRAINT reject_anomaly_for_test")
        .execute(&pool)
        .await
        .unwrap();

    let account = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO subscriptions (id, account_id, target_kind, target_id) \
         VALUES ($1, $2, 'line', 'U1')",
    )
    .bind(Uuid::new_v4())
    .bind(account)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "ALTER TABLE notifications \
         ADD CONSTRAINT reject_notification_for_test CHECK (false)",
    )
    .execute(&pool)
    .await
    .unwrap();

    let valid_event = disruption_event(
        Uuid::new_v4(),
        DisruptionStatus::Active,
        vec![DisruptionScope::Line("U1".into())],
    );
    assert!(
        notifications::events::process_event(&state, &serde_json::to_vec(&valid_event).unwrap())
            .await
            .is_err()
    );

    let anomaly_count: i64 = sqlx::query_scalar("SELECT count(*) FROM notification_anomalies")
        .fetch_one(&pool)
        .await
        .unwrap();
    let processed_count: i64 = sqlx::query_scalar("SELECT count(*) FROM processed_events")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(anomaly_count, 0);
    assert_eq!(processed_count, 0);
}

#[sqlx::test(migrator = "notifications::MIGRATOR")]
async fn disruption_matches_only_the_exact_dated_trip_and_retains_legacy_matching(pool: PgPool) {
    let state = ready_state(pool.clone());
    let planned = "S1-out.wd.1";
    let dated = "S1-out.wd.1@2026-11-16";
    let other_date = "S1-out.wd.1@2026-11-17";
    let matching = Uuid::new_v4();
    let other = Uuid::new_v4();
    let legacy = Uuid::new_v4();

    for (account, target) in [(matching, dated), (other, other_date), (legacy, planned)] {
        let auth = bearer(account, Role::Passenger);
        let (status, _) = call(
            &state,
            Method::POST,
            "/api/v1/subscriptions",
            Some(&auth),
            Some(json!({ "target_kind": "trip", "target_id": target })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
    }

    // Test a legacy planned-only event first, then the additive v1 event twice.
    for dated_trip_id in [None, Some(dated)] {
        let event_id = Uuid::new_v4();
        let mut envelope = disruption_event(
            event_id,
            DisruptionStatus::Active,
            vec![DisruptionScope::Trip(planned.into())],
        );
        if let Some(id) = dated_trip_id {
            envelope["data"]["dated_trip_id"] = json!(id);
        }
        let payload = serde_json::to_vec(&envelope).unwrap();
        for _ in 0..2 {
            notifications::events::process_event(&state, &payload)
                .await
                .unwrap();
        }
        for (account, expected) in [
            (matching, i64::from(dated_trip_id.is_some())),
            (other, 0),
            (legacy, 1),
        ] {
            let count: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM notifications WHERE account_id = $1 AND event_id = $2",
            )
            .bind(account)
            .bind(event_id)
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(
                count, expected,
                "account {account}, dated trip {dated_trip_id:?}"
            );
        }
    }
}
