//! Virtual payment provider (D-04, FR-19..22). No real money is processed.

use std::{
    future,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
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
use platform::{BoxError, Readiness, env_or, error};
use sqlx::{Connection, FromRow, PgPool};
use tokio::time::timeout;
use uuid::Uuid;

const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(3);
const DATABASE_OPERATION_TIMEOUT: Duration = Duration::from_secs(5);
const SLOW_CARD_DELAY: Duration = Duration::from_secs(5);
const DEFAULT_DATABASE_URL: &str = "postgres://metro:metro@127.0.0.1:5432/payment_mock";
const MAX_POOL_CONNECTIONS: u32 = 10;

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

#[derive(Clone)]
struct AppState {
    pool: PgPool,
    migrations_ready: Arc<AtomicBool>,
}

#[derive(Debug, FromRow)]
struct PaymentRequestRow {
    idempotency_key: Uuid,
    amount_cents: i64,
    currency: String,
    card_number: String,
    description: String,
    state: String,
    charge_id: Option<Uuid>,
    result_status: Option<String>,
    decline_reason: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
enum ChargeOutcome {
    Conflict,
    Invalid(&'static str),
    TimedOut,
    Recorded {
        response: ChargeResponse,
        created: bool,
    },
}

#[derive(Debug)]
enum DatabaseFailure {
    OperationTimeout,
    Sqlx(sqlx::Error),
}

impl std::fmt::Display for DatabaseFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::OperationTimeout => formatter.write_str("database operation timed out"),
            Self::Sqlx(cause) => write!(formatter, "{cause}"),
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), BoxError> {
    platform::init_tracing();
    let pool = platform::connect_db_with_max_connections(
        &env_or("DATABASE_URL", DEFAULT_DATABASE_URL),
        configured_pool_size()?,
    )?;
    let migrations_ready = Arc::new(AtomicBool::new(false));
    tokio::spawn(migrate_until_ready(pool.clone(), migrations_ready.clone()));

    let migration_check = migrations_ready.clone();
    let app = Router::new()
        .route("/api/v1/charges", post(charge))
        .route("/api/v1/charges/{idempotency_key}", get(find))
        .with_state(AppState {
            pool: pool.clone(),
            migrations_ready,
        });

    platform::serve(
        "payment-mock",
        8085,
        app,
        Readiness::new().db(pool).extra(
            "migrations",
            Arc::new(move || {
                if migration_check.load(Ordering::Acquire) {
                    Ok(())
                } else {
                    Err("database migrations have not completed".into())
                }
            }),
        ),
    )
    .await
}

fn configured_pool_size() -> Result<u32, BoxError> {
    let value = env_or("PAYMENT_MOCK_DB_MAX_CONNECTIONS", "10");
    parse_pool_size(&value).map_err(Into::into)
}

fn parse_pool_size(value: &str) -> Result<u32, String> {
    let size = value
        .parse::<u32>()
        .map_err(|_| "PAYMENT_MOCK_DB_MAX_CONNECTIONS must be an integer".to_owned())?;
    if !(1..=MAX_POOL_CONNECTIONS).contains(&size) {
        return Err(format!(
            "PAYMENT_MOCK_DB_MAX_CONNECTIONS must be between 1 and {MAX_POOL_CONNECTIONS}"
        ));
    }
    Ok(size)
}

async fn migrate_until_ready(pool: PgPool, migrations_ready: Arc<AtomicBool>) {
    loop {
        match timeout(
            DATABASE_OPERATION_TIMEOUT,
            platform::run_migrations(&pool, &MIGRATOR),
        )
        .await
        {
            Ok(Ok(())) => {
                tracing::info!("payment-mock database migrations applied");
                migrations_ready.store(true, Ordering::Release);
                return;
            }
            Ok(Err(cause)) => {
                tracing::warn!(error = %cause, "payment-mock migrations failed; retrying")
            }
            Err(_) => tracing::warn!("payment-mock migrations timed out; retrying"),
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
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

impl PaymentRequestRow {
    fn matches(&self, request: &ChargeRequest) -> bool {
        self.idempotency_key == request.idempotency_key
            && self.amount_cents == request.amount_cents
            && self.currency == request.currency
            && self.card_number == request.card_number
            && self.description == request.description
    }

    fn outcome(
        &self,
        request: &ChargeRequest,
        created: bool,
    ) -> Result<ChargeOutcome, sqlx::Error> {
        if !self.matches(request) {
            return Ok(ChargeOutcome::Conflict);
        }
        match self.stored_response()? {
            Some(response) => Ok(ChargeOutcome::Recorded { response, created }),
            None => Ok(ChargeOutcome::TimedOut),
        }
    }

    fn charge_response(&self) -> Result<Option<ChargeResponse>, sqlx::Error> {
        self.stored_response()
    }

    fn stored_response(&self) -> Result<Option<ChargeResponse>, sqlx::Error> {
        if self.state == "timeout_reserved" {
            return Ok(None);
        }
        if self.state != "completed" {
            return Err(sqlx::Error::Protocol("request has an invalid state".into()));
        }

        let charge_id = self
            .charge_id
            .ok_or_else(|| sqlx::Error::Protocol("completed request has no charge id".into()))?;
        let status = match self.result_status.as_deref() {
            Some("approved") => ChargeStatus::Approved,
            Some("declined") => ChargeStatus::Declined,
            _ => {
                return Err(sqlx::Error::Protocol(
                    "completed request has an invalid result status".into(),
                ));
            }
        };
        Ok(Some(ChargeResponse {
            charge_id,
            status,
            decline_reason: self.decline_reason.clone(),
        }))
    }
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

async fn persist_charge(
    pool: &PgPool,
    request: &ChargeRequest,
) -> Result<ChargeOutcome, DatabaseFailure> {
    let mut connection = timeout(ACQUIRE_TIMEOUT, pool.acquire())
        .await
        .map_err(|_| DatabaseFailure::OperationTimeout)?
        .map_err(DatabaseFailure::Sqlx)?;

    let operation = timeout(
        DATABASE_OPERATION_TIMEOUT,
        persist_charge_with_connection(&mut connection, request),
    )
    .await
    .map_err(|_| DatabaseFailure::OperationTimeout)?;
    let result = operation.map_err(DatabaseFailure::Sqlx);
    drop(connection);
    result
}

async fn persist_charge_with_connection(
    connection: &mut sqlx::pool::PoolConnection<sqlx::Postgres>,
    request: &ChargeRequest,
) -> Result<ChargeOutcome, sqlx::Error> {
    let mut transaction = connection.begin().await?;
    let existing = sqlx::query_as::<_, PaymentRequestRow>(
        "SELECT idempotency_key, amount_cents, currency, card_number, description, state, \
         charge_id, result_status, decline_reason \
         FROM payment_requests WHERE idempotency_key = $1",
    )
    .bind(request.idempotency_key)
    .fetch_optional(&mut *transaction)
    .await?;

    if let Some(existing) = existing {
        let outcome = existing.outcome(request, false)?;
        transaction.commit().await?;
        return Ok(outcome);
    }

    if let Err(message) = validate_request(request) {
        transaction.commit().await?;
        return Ok(ChargeOutcome::Invalid(message));
    }

    let response = (request.card_number != CARD_TIMEOUT).then(|| decide(request));
    let state = if response.is_some() {
        "completed"
    } else {
        "timeout_reserved"
    };
    let (charge_id, result_status, decline_reason) = response
        .as_ref()
        .map(|response| {
            (
                Some(response.charge_id),
                Some(match response.status {
                    ChargeStatus::Approved => "approved",
                    ChargeStatus::Declined => "declined",
                }),
                response.decline_reason.as_deref(),
            )
        })
        .unwrap_or((None, None, None));

    let inserted = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO payment_requests \
         (idempotency_key, amount_cents, currency, card_number, description, state, \
          charge_id, result_status, decline_reason) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
         ON CONFLICT (idempotency_key) DO NOTHING \
         RETURNING idempotency_key",
    )
    .bind(request.idempotency_key)
    .bind(request.amount_cents)
    .bind(&request.currency)
    .bind(&request.card_number)
    .bind(&request.description)
    .bind(state)
    .bind(charge_id)
    .bind(result_status)
    .bind(decline_reason)
    .fetch_optional(&mut *transaction)
    .await?
    .is_some();

    let outcome = if inserted {
        match response {
            Some(response) => ChargeOutcome::Recorded {
                response,
                created: true,
            },
            None => ChargeOutcome::TimedOut,
        }
    } else {
        let winner = sqlx::query_as::<_, PaymentRequestRow>(
            "SELECT idempotency_key, amount_cents, currency, card_number, description, state, \
             charge_id, result_status, decline_reason \
             FROM payment_requests WHERE idempotency_key = $1",
        )
        .bind(request.idempotency_key)
        .fetch_one(&mut *transaction)
        .await?;
        winner.outcome(request, false)?
    };
    transaction.commit().await?;
    Ok(outcome)
}

async fn lookup_charge(
    pool: &PgPool,
    key: Uuid,
) -> Result<Option<ChargeResponse>, DatabaseFailure> {
    let mut connection = timeout(ACQUIRE_TIMEOUT, pool.acquire())
        .await
        .map_err(|_| DatabaseFailure::OperationTimeout)?
        .map_err(DatabaseFailure::Sqlx)?;
    let operation = timeout(DATABASE_OPERATION_TIMEOUT, async {
        let row = sqlx::query_as::<_, PaymentRequestRow>(
            "SELECT idempotency_key, amount_cents, currency, card_number, description, state, \
             charge_id, result_status, decline_reason \
             FROM payment_requests WHERE idempotency_key = $1",
        )
        .bind(key)
        .fetch_optional(&mut *connection)
        .await?;
        row.map(|row| row.charge_response())
            .transpose()
            .map(Option::flatten)
    })
    .await
    .map_err(|_| DatabaseFailure::OperationTimeout)?;
    let result = operation.map_err(DatabaseFailure::Sqlx);
    drop(connection);
    result
}

fn storage_unavailable(cause: impl std::fmt::Display) -> Response {
    tracing::warn!(error = %cause, "payment ledger unavailable");
    error(
        StatusCode::SERVICE_UNAVAILABLE,
        "storage_unavailable",
        "Payment storage temporarily unavailable",
    )
}

fn service_not_ready() -> Response {
    error(
        StatusCode::SERVICE_UNAVAILABLE,
        "storage_unavailable",
        "Payment storage is not ready",
    )
}

async fn charge(State(state): State<AppState>, Json(request): Json<ChargeRequest>) -> Response {
    if !state.migrations_ready.load(Ordering::Acquire) {
        return service_not_ready();
    }
    let outcome = match persist_charge(&state.pool, &request).await {
        Ok(outcome) => outcome,
        Err(cause) => return storage_unavailable(cause),
    };

    match outcome {
        ChargeOutcome::Conflict => error(
            StatusCode::CONFLICT,
            "idempotency_conflict",
            "Idempotency key reused with a different request",
        ),
        ChargeOutcome::Invalid(message) => {
            error(StatusCode::UNPROCESSABLE_ENTITY, "invalid_request", message)
        }
        ChargeOutcome::TimedOut => future::pending().await,
        ChargeOutcome::Recorded { response, created } => {
            if created {
                match request.card_number.as_str() {
                    CARD_SLOW => tokio::time::sleep(SLOW_CARD_DELAY).await,
                    CARD_RESPONSE_LOST => return future::pending().await,
                    _ => {}
                }
            }
            Json(response).into_response()
        }
    }
}

async fn find(State(state): State<AppState>, Path(key): Path<Uuid>) -> Response {
    if !state.migrations_ready.load(Ordering::Acquire) {
        return service_not_ready();
    }
    match lookup_charge(&state.pool, key).await {
        Ok(Some(response)) => Json(response).into_response(),
        Ok(None) => error(StatusCode::NOT_FOUND, "not_found", "No charge for this key"),
        Err(cause) => storage_unavailable(cause),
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

    #[test]
    fn test_cards_decide_the_outcome() {
        assert_eq!(
            decide(&request(CARD_APPROVED)).status,
            ChargeStatus::Approved
        );
        let declined = decide(&request(CARD_DECLINED));
        assert_eq!(declined.status, ChargeStatus::Declined);
        assert_eq!(declined.decline_reason.as_deref(), Some("card_declined"));
    }

    #[test]
    fn request_validation_accepts_only_supported_cards_and_eur_amounts() {
        assert!(validate_request(&request(CARD_APPROVED)).is_ok());
        assert_eq!(
            validate_request(&request("5555555555554444")),
            Err("Unsupported test card")
        );
        let mut invalid = request(CARD_APPROVED);
        invalid.amount_cents = 0;
        assert_eq!(
            validate_request(&invalid),
            Err("amount_cents must be greater than zero")
        );
        let mut invalid = request(CARD_APPROVED);
        invalid.currency = "USD".into();
        assert_eq!(
            validate_request(&invalid),
            Err("Only EUR charges are supported")
        );
    }

    #[test]
    fn request_body_comparison_includes_every_field() {
        let original = request(CARD_APPROVED);
        let row = PaymentRequestRow {
            idempotency_key: original.idempotency_key,
            amount_cents: original.amount_cents,
            currency: original.currency.clone(),
            card_number: original.card_number.clone(),
            description: original.description.clone(),
            state: "completed".into(),
            charge_id: Some(Uuid::new_v4()),
            result_status: Some("approved".into()),
            decline_reason: None,
        };
        assert!(row.matches(&original));
        let mut changed = original.clone();
        changed.description.push('!');
        assert!(!row.matches(&changed));
        let mut changed = original.clone();
        changed.card_number = CARD_DECLINED.into();
        assert!(!row.matches(&changed));
        let mut changed = original.clone();
        changed.amount_cents += 1;
        assert!(!row.matches(&changed));
        let mut changed = original.clone();
        changed.currency = "USD".into();
        assert!(!row.matches(&changed));
    }

    #[test]
    fn pool_configuration_is_bounded_to_ten_connections() {
        assert_eq!(parse_pool_size("1").unwrap(), 1);
        assert_eq!(parse_pool_size("10").unwrap(), 10);
        assert!(parse_pool_size("0").is_err());
        assert!(parse_pool_size("11").is_err());
        assert!(parse_pool_size("not-a-number").is_err());
    }

    fn ready_state(pool: PgPool) -> AppState {
        AppState {
            pool,
            migrations_ready: Arc::new(AtomicBool::new(true)),
        }
    }

    async fn row_count(pool: &PgPool, key: Uuid) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM payment_requests WHERE idempotency_key = $1")
            .bind(key)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    async fn wait_for_row(pool: &PgPool, key: Uuid) {
        timeout(Duration::from_secs(2), async {
            while row_count(pool, key).await == 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("charge handler did not commit its idempotency row");
    }

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn concurrent_identical_requests_create_one_stable_charge(pool: PgPool) {
        let request = request(CARD_APPROVED);
        let key = request.idempotency_key;
        let mut tasks = tokio::task::JoinSet::new();
        for _ in 0..16 {
            let pool = pool.clone();
            let request = request.clone();
            tasks.spawn(async move { persist_charge(&pool, &request).await.unwrap() });
        }

        let mut responses = Vec::new();
        while let Some(result) = tasks.join_next().await {
            match result.unwrap() {
                ChargeOutcome::Recorded { response, .. } => responses.push(response),
                outcome => panic!("unexpected duplicate result: {outcome:?}"),
            }
        }
        assert_eq!(responses.len(), 16);
        assert!(responses.iter().all(|response| response == &responses[0]));
        assert_eq!(row_count(&pool, key).await, 1);
        pool.close().await;
    }

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn concurrent_changed_bodies_are_arbitrated_by_the_idempotency_key(pool: PgPool) {
        let base = request(CARD_APPROVED);
        let key = base.idempotency_key;
        let mut tasks = tokio::task::JoinSet::new();
        for index in 0..16 {
            let pool = pool.clone();
            let mut request = base.clone();
            request.description = format!("single ride {index}");
            tasks.spawn(async move { persist_charge(&pool, &request).await.unwrap() });
        }

        let mut created = 0;
        let mut conflicts = 0;
        while let Some(result) = tasks.join_next().await {
            match result.unwrap() {
                ChargeOutcome::Recorded { created: true, .. } => created += 1,
                ChargeOutcome::Conflict => conflicts += 1,
                outcome => panic!("unexpected changed-body result: {outcome:?}"),
            }
        }
        assert_eq!(created, 1);
        assert_eq!(conflicts, 15);
        assert_eq!(row_count(&pool, key).await, 1);
        pool.close().await;
    }

    #[sqlx::test]
    async fn database_errors_return_storage_unavailable_for_post_and_get() {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .connect_lazy("postgres://metro:metro@127.0.0.1:1/payment_mock")
            .unwrap();
        pool.close().await;
        let state = ready_state(pool);

        let post = charge(State(state.clone()), Json(request(CARD_APPROVED))).await;
        assert_eq!(post.status(), StatusCode::SERVICE_UNAVAILABLE);
        let body = axum::body::to_bytes(post.into_body(), 1024).await.unwrap();
        assert!(
            std::str::from_utf8(&body)
                .unwrap()
                .contains("storage_unavailable")
        );
        let get = find(State(state), Path(Uuid::new_v4())).await;
        assert_eq!(get.status(), StatusCode::SERVICE_UNAVAILABLE);
        let body = axum::body::to_bytes(get.into_body(), 1024).await.unwrap();
        assert!(
            std::str::from_utf8(&body)
                .unwrap()
                .contains("storage_unavailable")
        );
    }

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn hanging_cards_release_a_one_connection_pool_before_waiting(test_pool: PgPool) {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .acquire_timeout(ACQUIRE_TIMEOUT)
            .connect_with((*test_pool.connect_options()).clone())
            .await
            .unwrap();
        let state = ready_state(pool.clone());

        let timeout_request = request(CARD_TIMEOUT);
        let timeout_key = timeout_request.idempotency_key;
        let timeout_task =
            tokio::spawn(charge(State(state.clone()), Json(timeout_request.clone())));
        wait_for_row(&pool, timeout_key).await;
        let timeout_lookup = timeout(
            Duration::from_secs(2),
            find(State(state.clone()), Path(timeout_key)),
        )
        .await
        .expect("timeout reservation lookup was blocked by the hanging POST");
        assert_eq!(timeout_lookup.status(), StatusCode::NOT_FOUND);
        let mut unrelated = request(CARD_APPROVED);
        unrelated.idempotency_key = Uuid::new_v4();
        let unrelated_response = timeout(
            Duration::from_secs(2),
            charge(State(state.clone()), Json(unrelated)),
        )
        .await
        .expect("valid charge was blocked by the hanging timeout-card POST");
        assert_eq!(unrelated_response.status(), StatusCode::OK);

        let lost_request = request(CARD_RESPONSE_LOST);
        let lost_key = lost_request.idempotency_key;
        let lost_task = tokio::spawn(charge(State(state.clone()), Json(lost_request.clone())));
        wait_for_row(&pool, lost_key).await;
        let lost_lookup = timeout(
            Duration::from_secs(2),
            find(State(state.clone()), Path(lost_key)),
        )
        .await
        .expect("response-lost lookup was blocked by the hanging POST");
        assert_eq!(lost_lookup.status(), StatusCode::OK);
        let retry = timeout(
            Duration::from_secs(2),
            charge(State(state), Json(lost_request)),
        )
        .await
        .expect("response-lost retry was blocked by the hanging POST");
        assert_eq!(retry.status(), StatusCode::OK);

        timeout_task.abort();
        lost_task.abort();
        pool.close().await;
    }

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn posting_all_supported_cards_persists_the_documented_results(pool: PgPool) {
        let state = ready_state(pool.clone());

        let approved_request = request(CARD_APPROVED);
        let approved = charge(State(state.clone()), Json(approved_request.clone())).await;
        assert_eq!(approved.status(), StatusCode::OK);
        assert_eq!(
            find(State(state.clone()), Path(approved_request.idempotency_key))
                .await
                .status(),
            StatusCode::OK
        );

        let declined_request = request(CARD_DECLINED);
        let declined = charge(State(state.clone()), Json(declined_request.clone())).await;
        assert_eq!(declined.status(), StatusCode::OK);
        let declined_body = axum::body::to_bytes(declined.into_body(), 1024)
            .await
            .unwrap();
        let declined_json: serde_json::Value = serde_json::from_slice(&declined_body).unwrap();
        assert_eq!(declined_json["status"], "declined");
        assert_eq!(declined_json["decline_reason"], "card_declined");
        assert_eq!(
            find(State(state.clone()), Path(declined_request.idempotency_key))
                .await
                .status(),
            StatusCode::OK
        );

        let timeout_request = request(CARD_TIMEOUT);
        let timeout_key = timeout_request.idempotency_key;
        let mut timeout_task = tokio::spawn(charge(State(state.clone()), Json(timeout_request)));
        wait_for_row(&pool, timeout_key).await;
        assert_eq!(
            find(State(state.clone()), Path(timeout_key)).await.status(),
            StatusCode::NOT_FOUND
        );
        assert!(
            timeout(Duration::from_millis(100), &mut timeout_task)
                .await
                .is_err(),
            "timeout card POST should remain unanswered"
        );
        timeout_task.abort();

        let slow_request = request(CARD_SLOW);
        let slow_key = slow_request.idempotency_key;
        let slow_start = std::time::Instant::now();
        let mut slow_task = tokio::spawn(charge(State(state.clone()), Json(slow_request)));
        wait_for_row(&pool, slow_key).await;
        assert_eq!(
            find(State(state.clone()), Path(slow_key)).await.status(),
            StatusCode::OK
        );
        assert!(
            timeout(Duration::from_millis(100), &mut slow_task)
                .await
                .is_err(),
            "slow card should delay its first response"
        );
        assert_eq!(slow_task.await.unwrap().status(), StatusCode::OK);
        assert!(slow_start.elapsed() >= SLOW_CARD_DELAY);

        let response_lost_request = request(CARD_RESPONSE_LOST);
        let response_lost_key = response_lost_request.idempotency_key;
        let response_lost_task = tokio::spawn(charge(
            State(state.clone()),
            Json(response_lost_request.clone()),
        ));
        wait_for_row(&pool, response_lost_key).await;
        let recorded = find(State(state.clone()), Path(response_lost_key)).await;
        assert_eq!(recorded.status(), StatusCode::OK);
        let recorded_body = axum::body::to_bytes(recorded.into_body(), 1024)
            .await
            .unwrap();
        let recorded_json: serde_json::Value = serde_json::from_slice(&recorded_body).unwrap();
        let replay = charge(State(state), Json(response_lost_request)).await;
        assert_eq!(replay.status(), StatusCode::OK);
        let replay_body = axum::body::to_bytes(replay.into_body(), 1024)
            .await
            .unwrap();
        let replay_json: serde_json::Value = serde_json::from_slice(&replay_body).unwrap();
        assert_eq!(replay_json, recorded_json);
        response_lost_task.abort();
        pool.close().await;
    }
}
