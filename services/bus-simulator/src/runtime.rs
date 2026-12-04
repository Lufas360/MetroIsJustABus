//! Simulator process API and independent schedule, engine and delivery loops.
use crate::{
    engine,
    model::{FaultRequest, stop_arrival},
    network::Schedule,
    store::{ControlError, MIGRATOR, Store},
};
use axum::{
    Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::Utc;
use contracts::auth::Access;
use platform::{
    BoxError, Readiness,
    auth::{AuthState, SessionVerifier, SignatureResolver, authorize},
    env_or, error,
};
use serde_json::json;
use sqlx::postgres::PgPoolOptions;
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::RwLock;
use uuid::Uuid;

#[derive(Clone)]
pub struct AppState {
    pub store: Store,
    pub keys: Arc<BTreeMap<String, String>>,
    pub schedule: Arc<RwLock<Schedule>>,
    pub initialized: Arc<AtomicBool>,
    pub schedule_ready: Arc<AtomicBool>,
}
pub fn router(state: AppState, auth: AuthState) -> Router {
    Router::new()
        .route(
            "/api/v1/vehicles",
            authorize(get(list), auth.clone(), Access::Service),
        )
        .route(
            "/api/v1/vehicles/{id}/faults",
            authorize(post(control), auth, Access::Service),
        )
        .with_state(state)
}
async fn list(State(s): State<AppState>) -> Response {
    if !s.initialized.load(Ordering::SeqCst) {
        return unavailable();
    }
    let mut out = Vec::new();
    let now = Utc::now();
    let snapshot = s.schedule.read().await;
    let sources = snapshot.attributions.clone();
    let assigned = match s.store.assigned().await {
        Ok(ids) => ids,
        Err(_) => return unavailable(),
    };
    let unassigned = if s.schedule_ready.load(Ordering::SeqCst) {
        Some(
            snapshot
                .journeys
                .iter()
                .filter(|j| {
                    stop_arrival(&j.trip.stop_times[0]) <= now
                        && j.trip
                            .stop_times
                            .last()
                            .is_some_and(|stop| stop.expected_at > now)
                        && !assigned.contains(&j.trip.dated_trip_id)
                })
                .count(),
        )
    } else {
        None
    };
    drop(snapshot);
    for id in s.keys.keys() {
        let v = match s.store.state(id).await {
            Ok(v) => v,
            Err(_) => return unavailable(),
        };
        let pending = match s.store.pending(id).await {
            Ok(n) => n,
            Err(_) => return unavailable(),
        };
        let fault = v.active_fault(now);
        let state = match fault.map(|f| &f.request) {
            Some(FaultRequest::Offline { .. }) => "offline",
            Some(FaultRequest::Breakdown { .. }) => "breakdown",
            _ if v.journey.is_some() => "running",
            _ if !s.schedule_ready.load(Ordering::SeqCst) => "unavailable",
            _ => "idle",
        };
        out.push(json!({"vehicle_id":id,"state":state,"trip_id":v.journey.as_ref().map(|j|&j.trip.dated_trip_id),"lat":v.lat,"lon":v.lon,"recorded_at":v.recorded_at,"last_send_ok":v.last_send_ok,"last_sequence":v.sequence,"unassigned_trip_count":unassigned,"pending_count":pending,"timetable_kind":v.journey.as_ref().map(|j|j.trip.timetable_kind),"fault":fault.map(|f|json!({"id":f.id,"kind":f.request.kind(),"expires_at":f.expires_at})),"attributions":sources,"schedule_loaded":s.schedule_ready.load(Ordering::SeqCst)}));
    }
    Json(out).into_response()
}
async fn control(
    State(s): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Result<Json<FaultRequest>, JsonRejection>,
) -> Response {
    if !s.initialized.load(Ordering::SeqCst) {
        return unavailable();
    }
    if !s.keys.contains_key(&id) {
        return error(StatusCode::NOT_FOUND, "not_found", "unknown vehicle");
    }
    let Some(key) = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| Uuid::parse_str(v).ok())
    else {
        return error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_request",
            "Idempotency-Key must be a UUID",
        );
    };
    let Ok(Json(request)) = body else {
        return error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_request",
            "invalid fault request",
        );
    };
    match s.store.control(&id, key, request, Utc::now()).await {
        Ok(result) => Json(result).into_response(),
        Err(ControlError::NotFound) => error(StatusCode::NOT_FOUND, "not_found", "unknown vehicle"),
        Err(ControlError::Conflict) => error(
            StatusCode::CONFLICT,
            "idempotency_conflict",
            "key reused with different request",
        ),
        Err(ControlError::Active) => error(
            StatusCode::CONFLICT,
            "fault_active",
            "reset the active fault first",
        ),
        Err(ControlError::NoMessage) => error(
            StatusCode::CONFLICT,
            "no_message_to_duplicate",
            "no acknowledged message",
        ),
        Err(ControlError::Invalid) => error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_request",
            "duration must be 1..3600 seconds",
        ),
        Err(ControlError::Storage(_)) => unavailable(),
    }
}
fn unavailable() -> Response {
    error(
        StatusCode::SERVICE_UNAVAILABLE,
        "storage_unavailable",
        "simulator store unavailable",
    )
}
fn credentials(raw: &str) -> Result<BTreeMap<String, String>, BoxError> {
    let mut keys = BTreeMap::new();
    for pair in raw.split(',').filter(|p| !p.is_empty()) {
        let (id, key) = pair
            .split_once(':')
            .ok_or("invalid simulator DEVICE_KEYS entry")?;
        let (id, key) = (id.trim(), key.trim());
        if !(2..=63).contains(&id.len())
            || !id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            || id.starts_with('-')
            || key.is_empty()
            || keys.insert(id.into(), key.into()).is_some()
        {
            return Err("invalid or duplicate simulator vehicle credential".into());
        }
    }
    if keys.is_empty() {
        return Err("simulator requires at least one configured bus".into());
    }
    Ok(keys)
}
pub async fn run() -> Result<(), BoxError> {
    platform::init_tracing();
    let secret = env_or(
        "AUTH_SESSION_SECRET",
        "dev-only-session-secret-do-not-use-in-production",
    );
    let token = env_or("AUTH_SERVICE_TOKEN", "dev-only-service-token");
    if env_or("APP_ENV", "development") == "production"
        && (secret == "dev-only-session-secret-do-not-use-in-production"
            || token == "dev-only-service-token"
            || token.is_empty())
    {
        return Err("production requires explicit non-development auth secrets".into());
    }
    let auth = AuthState::new(
        SessionVerifier::new(secret.as_bytes())?,
        SignatureResolver::sessions_only(),
    )
    .with_service_token(&token);
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(Duration::from_secs(3))
        .after_connect(|c, _| {
            Box::pin(async move {
                sqlx::query("SET statement_timeout='5s'")
                    .execute(&mut *c)
                    .await?;
                sqlx::query("SET lock_timeout='4s'").execute(c).await?;
                Ok(())
            })
        })
        .connect_lazy(&env_or(
            "DATABASE_URL",
            "postgres://metro:metro@127.0.0.1:5432/simulator",
        ))?;
    let state = AppState {
        store: Store(pool.clone()),
        keys: Arc::new(credentials(&env_or(
            "DEVICE_KEYS",
            "bus-01:dev-key-01,bus-02:dev-key-02,bus-03:dev-key-03",
        ))?),
        schedule: Arc::new(RwLock::new(Schedule::default())),
        initialized: Arc::new(AtomicBool::new(false)),
        schedule_ready: Arc::new(AtomicBool::new(false)),
    };
    let init = state.clone();
    let core = env_or("CORE_API_URL", "http://127.0.0.1:8080");
    let gateway = env_or("GATEWAY_URL", "http://127.0.0.1:8083");
    tokio::spawn(async move {
        loop {
            let ready = async {
                MIGRATOR
                    .run(&init.store.0)
                    .await
                    .map_err(|e| e.to_string())?;
                for id in init.keys.keys() {
                    init.store
                        .register_at(id, Utc::now().timestamp_millis())
                        .await
                        .map_err(|e| e.to_string())?;
                }
                Ok::<_, String>(())
            }
            .await;
            if ready.is_ok() {
                break;
            }
            tracing::warn!("simulator storage initialization failed; retrying");
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
        init.initialized.store(true, Ordering::SeqCst);
        tokio::spawn(refresh(init.clone(), core));
        tokio::spawn(drive(init.clone()));
        for (id, key) in init.keys.iter() {
            tokio::spawn(deliver(
                init.clone(),
                id.clone(),
                key.clone(),
                gateway.clone(),
            ));
        }
    });
    let initialized = state.initialized.clone();
    let loaded = state.schedule_ready.clone();
    let readiness = Readiness::new().db(pool).extra(
        "simulator",
        Arc::new(move || {
            if initialized.load(Ordering::SeqCst) && loaded.load(Ordering::SeqCst) {
                Ok(())
            } else {
                Err("store or schedules not initialized".into())
            }
        }),
    );
    platform::serve("bus-simulator", 8084, router(state, auth), readiness).await
}
async fn refresh(s: AppState, base: String) {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(2))
        .build()
        .expect("HTTP client");
    loop {
        let wait = match Schedule::load(&client, &base, Utc::now()).await {
            Ok(schedule) => {
                *s.schedule.write().await = schedule;
                s.schedule_ready.store(true, Ordering::SeqCst);
                Duration::from_secs(30)
            }
            Err(_) => {
                s.schedule_ready.store(false, Ordering::SeqCst);
                tracing::warn!("schedule refresh failed; active assignments retained");
                Duration::from_secs(2)
            }
        };
        tokio::time::sleep(wait).await;
    }
}
async fn drive(s: AppState) {
    let mut interval = tokio::time::interval(Duration::from_secs(5));
    loop {
        interval.tick().await;
        let now = Utc::now();
        let mut assigned = match s.store.assigned().await {
            Ok(ids) => ids,
            Err(_) => continue,
        };
        let schedule = if s.schedule_ready.load(Ordering::SeqCst) {
            s.schedule.read().await.clone()
        } else {
            Schedule::default()
        };
        for id in s.keys.keys() {
            let candidate = match s.store.state(id).await {
                Ok(v) if v.journey.is_none() => {
                    schedule.candidates(now, &assigned).into_iter().next()
                }
                Ok(_) => None,
                Err(_) => continue,
            };
            let selected = candidate.as_ref().map(|j| j.trip.dated_trip_id.clone());
            match s
                .store
                .tick(id, now, |v, last| {
                    engine::advance(v, id, last, now, candidate)
                })
                .await
            {
                Ok(true) => {
                    if let Some(trip) = selected {
                        assigned.push(trip)
                    }
                }
                Ok(false) => {}
                Err(_) => {
                    tracing::warn!(vehicle_id=%id,"simulation step paused; store or backlog unavailable")
                }
            }
        }
    }
}
async fn deliver(s: AppState, id: String, key: String, base: String) {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .expect("HTTP client");
    loop {
        let message = match s.store.claim(&id, Utc::now()).await {
            Ok(Some(m)) => m,
            _ => {
                tokio::time::sleep(Duration::from_millis(250)).await;
                continue;
            }
        };
        let ok = client
            .post(format!("{}/api/v1/telemetry", base.trim_end_matches('/')))
            .header("x-device-key", &key)
            .json(&message)
            .send()
            .await
            .is_ok_and(|r| r.status() == StatusCode::ACCEPTED);
        if s.store
            .delivered(&id, &message, ok, Utc::now())
            .await
            .is_err()
        {
            tracing::warn!(vehicle_id=%id,"delivery acknowledgement not recorded; original message retained");
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }
}
