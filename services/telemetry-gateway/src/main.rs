//! Telemetry gateway process (FR-09, FR-12, FR-17).

use std::{sync::Arc, time::Duration};

use async_nats::jetstream;
use contracts::TELEMETRY_STREAM;
use platform::{
    BoxError, Readiness,
    auth::{AuthState, DeviceKeyVerifier, SessionVerifier, SignatureResolver},
    env_or, messaging,
};
use telemetry_gateway::{JetStreamPublisher, router};

#[tokio::main]
async fn main() -> Result<(), BoxError> {
    platform::init_tracing();
    let secret = env_or(
        "AUTH_SESSION_SECRET",
        "dev-only-session-secret-do-not-use-in-production",
    );
    let service_token = env_or("AUTH_SERVICE_TOKEN", "dev-only-service-token");
    if env_or("APP_ENV", "development") == "production"
        && (secret == "dev-only-session-secret-do-not-use-in-production"
            || service_token == "dev-only-service-token"
            || service_token.is_empty())
    {
        return Err("production requires explicit non-development auth secrets".into());
    }
    let auth = AuthState::new(
        SessionVerifier::new(secret.as_bytes())?,
        SignatureResolver::with_device_verifier(DeviceKeyVerifier::new(
            &env_or("CORE_API_URL", "http://127.0.0.1:8080"),
            &service_token,
        )),
    );
    let nats = messaging::connect(&env_or("NATS_URL", "nats://127.0.0.1:4222")).await?;
    let js = jetstream::new(nats.clone());
    let stream_js = js.clone();
    tokio::spawn(async move {
        messaging::ensure_stream_with_retry(
            &stream_js,
            TELEMETRY_STREAM,
            &["telemetry.v1.>"],
            Duration::from_secs(24 * 3600),
        )
        .await;
    });
    let app = router(auth, Arc::new(JetStreamPublisher(js)));
    platform::serve("telemetry-gateway", 8083, app, Readiness::new().nats(nats)).await
}
