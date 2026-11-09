//! Authorization layer (AUTH-008, AUTH-010): turns request credentials into a [`Principal`]
//! and checks it against the route's [`Access`] rule. Every refusal of a credential is the
//! same `401` so a caller cannot tell a wrong token from a disabled account.

use std::sync::Arc;

use axum::{
    Json,
    extract::{FromRequestParts, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header, request::Parts},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::MethodRouter,
};
use contracts::{
    api::ApiError,
    auth::{
        AUTHORIZATION_SCHEME, Access, DEVICE_KEY_HEADER, Principal, Role, SERVICE_TOKEN_HEADER,
        SessionClaims, VerifyKeyResponse, error,
    },
};
use futures::future::BoxFuture;
use uuid::Uuid;

use super::{
    device_cache::{Clock, DeviceKeyVerifier, system_clock},
    session::SessionVerifier,
};

/// Longest accepted `Authorization` header value and device key.
const MAX_AUTHORIZATION_BYTES: usize = 4096;
const MAX_DEVICE_KEY_BYTES: usize = 256;

/// The store behind a credential could not be read; the request fails closed with `503`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unavailable;

/// Resolves verified credentials to a principal. `None` means "not acceptable" (disabled
/// account, unknown or revoked key) and becomes the generic `401`.
pub trait PrincipalResolver: Send + Sync + 'static {
    /// `claims` already passed signature, expiry, issuer and role checks.
    fn account(
        &self,
        claims: SessionClaims,
    ) -> BoxFuture<'_, Result<Option<Principal>, Unavailable>>;

    fn device(&self, key: &str) -> BoxFuture<'_, Result<Option<Principal>, Unavailable>>;
}

/// For services other than `core-api`: sessions by signature alone, device keys through the
/// core's verify endpoint when one is configured.
pub struct SignatureResolver {
    devices: Option<DeviceKeyVerifier>,
}

impl SignatureResolver {
    pub fn sessions_only() -> Self {
        Self { devices: None }
    }

    pub fn with_device_verifier(verifier: DeviceKeyVerifier) -> Self {
        Self {
            devices: Some(verifier),
        }
    }
}

impl PrincipalResolver for SignatureResolver {
    fn account(
        &self,
        claims: SessionClaims,
    ) -> BoxFuture<'_, Result<Option<Principal>, Unavailable>> {
        Box::pin(async move {
            Ok(Some(Principal::Account {
                id: claims.sub,
                role: claims.role,
            }))
        })
    }

    fn device(&self, key: &str) -> BoxFuture<'_, Result<Option<Principal>, Unavailable>> {
        let key = key.to_owned();
        Box::pin(async move {
            let Some(verifier) = &self.devices else {
                return Ok(None);
            };
            Ok(match verifier.verify(&key).await {
                Ok(VerifyKeyResponse::Valid {
                    device_id,
                    device_type,
                }) => Some(Principal::Device {
                    id: device_id,
                    device_type,
                }),
                _ => None,
            })
        })
    }
}

/// Everything the layer needs; cheap to clone.
#[derive(Clone)]
pub struct AuthState {
    verifier: Arc<SessionVerifier>,
    resolver: Arc<dyn PrincipalResolver>,
    service_token: Option<Arc<str>>,
    clock: Clock,
}

impl AuthState {
    pub fn new(verifier: SessionVerifier, resolver: impl PrincipalResolver) -> Self {
        Self {
            verifier: Arc::new(verifier),
            resolver: Arc::new(resolver),
            service_token: None,
            clock: system_clock(),
        }
    }

    /// Token that `Access::Service` routes require in `X-Service-Token`.
    pub fn with_service_token(mut self, token: &str) -> Self {
        self.service_token = Some(Arc::from(token));
        self
    }

    pub fn with_clock(mut self, clock: Clock) -> Self {
        self.clock = clock;
        self
    }
}

/// Protects one route: `authorize(get(handler), state, Access::Account)`.
pub fn authorize<S>(route: MethodRouter<S>, state: AuthState, access: Access) -> MethodRouter<S>
where
    S: Clone + Send + Sync + 'static,
{
    route.layer(middleware::from_fn_with_state(
        Guard { state, access },
        guard,
    ))
}

#[derive(Clone)]
struct Guard {
    state: AuthState,
    access: Access,
}

async fn guard(State(guard): State<Guard>, mut request: Request, next: Next) -> Response {
    match decide(&guard, request.headers()).await {
        Ok(principal) => {
            request.extensions_mut().insert(principal);
            next.run(request).await
        }
        Err(refusal) => refusal.into_response(),
    }
}

enum Refusal {
    Unauthenticated,
    Forbidden,
    InvalidRequest(&'static str),
    DatabaseUnavailable,
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        let (status, code, message) = match self {
            Self::Unauthenticated => (
                StatusCode::UNAUTHORIZED,
                error::UNAUTHENTICATED,
                "authentication required",
            ),
            Self::Forbidden => (StatusCode::FORBIDDEN, error::FORBIDDEN, "not allowed"),
            Self::InvalidRequest(message) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                error::INVALID_REQUEST,
                message,
            ),
            Self::DatabaseUnavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                error::DATABASE_UNAVAILABLE,
                "service temporarily unavailable",
            ),
        };
        let body = Json(ApiError {
            error: code.to_owned(),
            message: message.to_owned(),
            requirement: None,
        });
        let mut response = (status, body).into_response();
        if status == StatusCode::UNAUTHORIZED {
            response.headers_mut().insert(
                header::WWW_AUTHENTICATE,
                HeaderValue::from_static(AUTHORIZATION_SCHEME),
            );
        }
        response
    }
}

/// A credential presented by the caller, before verification.
enum Credential<'a> {
    None,
    Bearer(&'a str),
    DeviceKey(&'a str),
}

async fn decide(guard: &Guard, headers: &HeaderMap) -> Result<Principal, Refusal> {
    match guard.access {
        Access::Public => return Ok(Principal::Anonymous),
        Access::Service => return check_service_token(&guard.state, headers),
        _ => {}
    }

    let principal = match credential(headers)? {
        Credential::None => return Err(Refusal::Unauthenticated),
        Credential::Bearer(token) => {
            let now = (guard.state.clock)();
            let claims = guard
                .state
                .verifier
                .verify(token, now)
                .map_err(|_| Refusal::Unauthenticated)?;
            guard.state.resolver.account(claims).await
        }
        Credential::DeviceKey(key) => guard.state.resolver.device(key).await,
    }
    .map_err(|_: Unavailable| Refusal::DatabaseUnavailable)?
    .ok_or(Refusal::Unauthenticated)?;

    if permits(guard.access, &principal) {
        Ok(principal)
    } else {
        Err(Refusal::Forbidden)
    }
}

fn credential(headers: &HeaderMap) -> Result<Credential<'_>, Refusal> {
    let mut authorization = headers.get_all(header::AUTHORIZATION).iter();
    let bearer = authorization.next();
    let device = headers.get(DEVICE_KEY_HEADER);
    if authorization.next().is_some() || headers.get_all(DEVICE_KEY_HEADER).iter().count() > 1 {
        return Err(Refusal::Unauthenticated);
    }
    match (bearer, device) {
        (Some(_), Some(_)) => Err(Refusal::InvalidRequest(
            "send either a bearer token or a device key, not both",
        )),
        (Some(value), None) => {
            let text = text_of(value, MAX_AUTHORIZATION_BYTES)?;
            let (scheme, token) = text.split_once(' ').ok_or(Refusal::Unauthenticated)?;
            if !scheme.eq_ignore_ascii_case(AUTHORIZATION_SCHEME) || token.is_empty() {
                return Err(Refusal::Unauthenticated);
            }
            Ok(Credential::Bearer(token))
        }
        (None, Some(value)) => Ok(Credential::DeviceKey(text_of(value, MAX_DEVICE_KEY_BYTES)?)),
        (None, None) => Ok(Credential::None),
    }
}

fn text_of(value: &HeaderValue, max_bytes: usize) -> Result<&str, Refusal> {
    if value.len() > max_bytes {
        return Err(Refusal::Unauthenticated);
    }
    value
        .to_str()
        .ok()
        .filter(|text| !text.is_empty())
        .ok_or(Refusal::Unauthenticated)
}

fn check_service_token(state: &AuthState, headers: &HeaderMap) -> Result<Principal, Refusal> {
    let expected = state
        .service_token
        .as_deref()
        .ok_or(Refusal::Unauthenticated)?;
    let presented = headers
        .get(SERVICE_TOKEN_HEADER)
        .ok_or(Refusal::Unauthenticated)?;
    if constant_time_eq(presented.as_bytes(), expected.as_bytes()) {
        Ok(Principal::Anonymous)
    } else {
        Err(Refusal::Unauthenticated)
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |diff, (x, y)| diff | (x ^ y)) == 0
}

fn permits(access: Access, principal: &Principal) -> bool {
    match (access, principal) {
        (Access::Account, Principal::Account { .. }) => true,
        (Access::Roles(roles), Principal::Account { role, .. }) => roles.contains(role),
        (Access::Device(types), Principal::Device { device_type, .. }) => {
            types.contains(device_type)
        }
        _ => false,
    }
}

/// Handler extractor for the verified principal. Only present behind [`authorize`].
pub struct Caller(pub Principal);

impl<S: Send + Sync> FromRequestParts<S> for Caller {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<Principal>()
            .cloned()
            .map(Caller)
            .ok_or_else(|| Refusal::Unauthenticated.into_response())
    }
}

/// Own-data helpers for handlers (AUTH-009).
pub trait PrincipalExt {
    /// The account id of a signed-in account, from the verified principal only.
    fn account_id(&self) -> Option<Uuid>;
    fn role(&self) -> Option<Role>;
}

impl PrincipalExt for Principal {
    fn account_id(&self) -> Option<Uuid> {
        match self {
            Self::Account { id, .. } => Some(*id),
            _ => None,
        }
    }

    fn role(&self) -> Option<Role> {
        match self {
            Self::Account { role, .. } => Some(*role),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;
    use crate::auth::issue_session;
    use axum::{
        Router,
        body::Body,
        http::{Method, Request},
        routing::{get, post},
    };
    use contracts::auth::DeviceType;
    use http_body_util::BodyExt;
    use serde_json::{Value, json};
    use tower::ServiceExt;

    const SECRET: &[u8] = b"0123456789abcdef0123456789abcdef";
    const NOW: u64 = 1_700_000_000;

    fn account_id() -> Uuid {
        Uuid::parse_str("6f0c1a52-27c1-4d5b-9a8e-0b6a0e7b5f11").unwrap()
    }

    /// Accepts the keys `bus-key` and `validator-key`, and refuses the account
    /// `disabled_id`; everything else is a database outage when `down`.
    struct Fixed {
        down: bool,
    }

    impl PrincipalResolver for Fixed {
        fn account(
            &self,
            c: SessionClaims,
        ) -> BoxFuture<'_, Result<Option<Principal>, Unavailable>> {
            let down = self.down;
            Box::pin(async move {
                if down {
                    return Err(Unavailable);
                }
                Ok(Some(Principal::Account {
                    id: c.sub,
                    role: c.role,
                }))
            })
        }

        fn device(&self, key: &str) -> BoxFuture<'_, Result<Option<Principal>, Unavailable>> {
            let key = key.to_owned();
            Box::pin(async move {
                Ok(match key.as_str() {
                    "bus-key" => Some(Principal::Device {
                        id: "bus-01".into(),
                        device_type: DeviceType::Bus,
                    }),
                    "validator-key" => Some(Principal::Device {
                        id: "validator-01".into(),
                        device_type: DeviceType::Validator,
                    }),
                    _ => None,
                })
            })
        }
    }

    fn state(down: bool) -> AuthState {
        let now = Arc::new(AtomicU64::new(NOW + 10));
        AuthState::new(SessionVerifier::new(SECRET).unwrap(), Fixed { down })
            .with_service_token("svc-token")
            .with_clock(Arc::new(move || now.load(Ordering::SeqCst)))
    }

    async fn whoami(Caller(principal): Caller) -> Json<Value> {
        Json(json!({ "principal": format!("{principal:?}") }))
    }

    async fn echo(Json(body): Json<Value>) -> Json<Value> {
        Json(body)
    }

    fn app(down: bool) -> Router {
        let s = state(down);
        Router::new()
            .route("/public", authorize(get(whoami), s.clone(), Access::Public))
            .route(
                "/account",
                authorize(get(whoami), s.clone(), Access::Account),
            )
            .route(
                "/admin",
                authorize(get(whoami), s.clone(), Access::Roles(&[Role::Admin])),
            )
            .route(
                "/validator",
                authorize(
                    get(whoami),
                    s.clone(),
                    Access::Device(&[DeviceType::Validator]),
                ),
            )
            .route(
                "/internal",
                authorize(get(whoami), s.clone(), Access::Service),
            )
            .route(
                "/echo",
                authorize(post(echo), s, Access::Roles(&[Role::Passenger])),
            )
    }

    fn token(role: Role) -> String {
        issue_session(SECRET, account_id(), role, NOW).unwrap()
    }

    async fn call(
        app: &Router,
        path: &str,
        headers: Vec<(&str, HeaderValue)>,
    ) -> (StatusCode, HeaderMap, Value) {
        let mut request = Request::builder().method(Method::GET).uri(path);
        for (name, value) in headers {
            request = request.header(name, value);
        }
        send(app, request.body(Body::empty()).unwrap()).await
    }

    async fn send(app: &Router, request: Request<Body>) -> (StatusCode, HeaderMap, Value) {
        let response = app.clone().oneshot(request).await.unwrap();
        let (parts, body) = response.into_parts();
        let bytes = body.collect().await.unwrap().to_bytes();
        let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (parts.status, parts.headers, json)
    }

    fn bearer(value: &str) -> (&'static str, HeaderValue) {
        ("authorization", HeaderValue::from_str(value).unwrap())
    }

    fn key(value: &str) -> (&'static str, HeaderValue) {
        ("x-device-key", HeaderValue::from_str(value).unwrap())
    }

    fn assert_unauthenticated(result: &(StatusCode, HeaderMap, Value)) {
        assert_eq!(result.0, StatusCode::UNAUTHORIZED, "{:?}", result.2);
        assert_eq!(result.1[header::WWW_AUTHENTICATE], "Bearer");
        assert_eq!(result.2["error"], "unauthenticated");
        assert_eq!(result.2["message"], "authentication required");
    }

    #[tokio::test]
    async fn no_credential_is_unauthenticated_on_every_protected_route() {
        let app = app(false);
        for path in ["/account", "/admin", "/validator", "/echo"] {
            assert_unauthenticated(&call(&app, path, vec![]).await);
        }
    }

    #[tokio::test]
    async fn public_routes_need_no_credential() {
        let (status, _, body) = call(&app(false), "/public", vec![]).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["principal"], "Anonymous");
    }

    #[tokio::test]
    async fn every_credential_failure_has_the_same_response() {
        let app = app(false);
        let expired = issue_session(SECRET, account_id(), Role::Admin, NOW - 7200).unwrap();
        let wrong_secret = issue_session(
            b"ffffffffffffffffffffffffffffffff",
            account_id(),
            Role::Admin,
            NOW,
        )
        .unwrap();
        let cases = [
            vec![bearer("Bearer")],
            vec![bearer("Bearer ")],
            vec![bearer("Basic abc")],
            vec![bearer("Bearer not-a-jwt")],
            vec![bearer(&format!("Bearer {expired}"))],
            vec![bearer(&format!("Bearer {wrong_secret}"))],
            vec![key("unknown-key")],
        ];
        let mut bodies = Vec::new();
        for headers in cases {
            let result = call(&app, "/account", headers).await;
            assert_unauthenticated(&result);
            bodies.push(result.2);
        }
        assert!(bodies.windows(2).all(|pair| pair[0] == pair[1]));
    }

    #[tokio::test]
    async fn a_valid_token_reaches_the_handler_with_its_principal() {
        let (status, _, body) = call(
            &app(false),
            "/account",
            vec![bearer(&format!("Bearer {}", token(Role::Passenger)))],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(body["principal"].as_str().unwrap().contains("Passenger"));
        let lower = call(
            &app(false),
            "/account",
            vec![bearer(&format!("bearer {}", token(Role::Passenger)))],
        )
        .await;
        assert_eq!(lower.0, StatusCode::OK);
    }

    #[tokio::test]
    async fn wrong_role_is_forbidden() {
        let app = app(false);
        for role in [Role::Passenger, Role::Operator] {
            let (status, headers, body) = call(
                &app,
                "/admin",
                vec![bearer(&format!("Bearer {}", token(role)))],
            )
            .await;
            assert_eq!(status, StatusCode::FORBIDDEN);
            assert_eq!(body["error"], "forbidden");
            assert!(headers.get(header::WWW_AUTHENTICATE).is_none());
        }
        let ok = call(
            &app,
            "/admin",
            vec![bearer(&format!("Bearer {}", token(Role::Admin)))],
        )
        .await;
        assert_eq!(ok.0, StatusCode::OK);
    }

    #[tokio::test]
    async fn wrong_device_type_or_credential_kind_is_forbidden() {
        let app = app(false);
        let bus_on_validator = call(&app, "/validator", vec![key("bus-key")]).await;
        assert_eq!(bus_on_validator.0, StatusCode::FORBIDDEN);
        let validator = call(&app, "/validator", vec![key("validator-key")]).await;
        assert_eq!(validator.0, StatusCode::OK);
        let device_on_account_route = call(&app, "/account", vec![key("bus-key")]).await;
        assert_eq!(device_on_account_route.0, StatusCode::FORBIDDEN);
        let account_on_device_route = call(
            &app,
            "/validator",
            vec![bearer(&format!("Bearer {}", token(Role::Admin)))],
        )
        .await;
        assert_eq!(account_on_device_route.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn both_credentials_are_an_invalid_request() {
        let headers = vec![
            bearer(&format!("Bearer {}", token(Role::Admin))),
            key("bus-key"),
        ];
        let (status, _, body) = call(&app(false), "/account", headers).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["error"], "invalid_request");
    }

    #[tokio::test]
    async fn oversized_headers_are_refused() {
        let app = app(false);
        let huge_bearer = format!("Bearer {}", "a".repeat(MAX_AUTHORIZATION_BYTES));
        assert_unauthenticated(&call(&app, "/account", vec![bearer(&huge_bearer)]).await);
        let huge_key = "k".repeat(MAX_DEVICE_KEY_BYTES + 1);
        assert_unauthenticated(&call(&app, "/validator", vec![key(&huge_key)]).await);
    }

    #[tokio::test]
    async fn non_utf8_header_bytes_are_refused() {
        let app = app(false);
        let raw = HeaderValue::from_bytes(b"Bearer \xff\xfe\x80").unwrap();
        assert_unauthenticated(&call(&app, "/account", vec![("authorization", raw)]).await);
        let raw_key = HeaderValue::from_bytes(b"\xff\xfe").unwrap();
        assert_unauthenticated(&call(&app, "/validator", vec![("x-device-key", raw_key)]).await);
    }

    #[tokio::test]
    async fn repeated_credential_headers_are_refused() {
        let app = app(false);
        let value = format!("Bearer {}", token(Role::Admin));
        let request = Request::builder()
            .uri("/account")
            .header("authorization", &value)
            .header("authorization", &value)
            .body(Body::empty())
            .unwrap();
        assert_unauthenticated(&send(&app, request).await);
    }

    #[tokio::test]
    async fn a_malformed_json_body_is_refused_without_panicking() {
        let app = app(false);
        let auth = format!("Bearer {}", token(Role::Passenger));
        for body in ["{not json", "", "\u{0}", "[1,2"] {
            let request = Request::builder()
                .method(Method::POST)
                .uri("/echo")
                .header("authorization", &auth)
                .header("content-type", "application/json")
                .body(Body::from(body.to_owned()))
                .unwrap();
            let (status, _, _) = send(&app, request).await;
            assert!(status.is_client_error(), "{body:?} gave {status}");
        }
    }

    #[tokio::test]
    async fn the_service_token_is_required_and_compared_exactly() {
        let app = app(false);
        for headers in [
            vec![],
            vec![("x-service-token", HeaderValue::from_static("wrong"))],
            vec![(
                "x-service-token",
                HeaderValue::from_static("svc-token-extra"),
            )],
            vec![("x-service-token", HeaderValue::from_static(""))],
            vec![bearer(&format!("Bearer {}", token(Role::Admin)))],
        ] {
            assert_unauthenticated(&call(&app, "/internal", headers).await);
        }
        let ok = call(
            &app,
            "/internal",
            vec![("x-service-token", HeaderValue::from_static("svc-token"))],
        )
        .await;
        assert_eq!(ok.0, StatusCode::OK);
    }

    #[tokio::test]
    async fn an_unreadable_store_fails_closed_with_503() {
        let (status, _, body) = call(
            &app(true),
            "/account",
            vec![bearer(&format!("Bearer {}", token(Role::Admin)))],
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body["error"], "database_unavailable");
        // Without a credential nothing is read, so the answer stays 401.
        assert_unauthenticated(&call(&app(true), "/account", vec![]).await);
    }

    #[test]
    fn constant_time_comparison_matches_equality() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
        assert!(constant_time_eq(b"", b""));
    }
}
