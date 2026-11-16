//! Accounts: registration, sign-in, own identity and own password (AUTH-001..005, 020), and
//! the resolver the access layer uses to read an account on every request (AUTH-003, 018).

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use contracts::auth::{
    ChangePasswordRequest, CreateStaffRequest, LoginRequest, LoginResponse, MeResponse, Principal,
    RegisterRequest, Role, SESSION_LIFETIME_SECONDS, SecurityEvent, SessionClaims,
    SetStaffPasswordRequest, StaffItem, error,
};
use platform::auth::{Caller, PrincipalExt, Unavailable, issue_session};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    AppState,
    audit::email_fingerprint,
    http::{
        ApiJson, client_address, conflict, database_unavailable, invalid_credentials,
        invalid_request, is_unique_violation, no_content, not_found, rate_limited, unauthenticated,
        weak_password,
    },
    passwords::check_rules,
    security_events::emit_event,
};

/// Advisory lock taken by every transaction that counts or changes the active administrators
/// (disable, bootstrap), so the count cannot go stale between check and update (AUTH-021).
pub const ADMIN_LOCK_KEY: i64 = 0x6d65_7472_6f01;

/// Longest accepted email address (RFC 5321 path limit).
const MAX_EMAIL_LENGTH: usize = 254;
/// Longer passwords are not hashed at sign-in; they cannot match any stored password.
const MAX_SIGN_IN_PASSWORD_BYTES: usize = 1024;

/// `(email as entered but trimmed, lookup key)`; `None` when it is not an email address.
pub fn normalize_email(raw: &str) -> Option<(String, String)> {
    let email = raw.trim();
    if email.is_empty() || email.len() > MAX_EMAIL_LENGTH {
        return None;
    }
    if email.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let (local, domain) = email.split_once('@')?;
    let valid_domain = domain.contains('.')
        && !domain.contains('@')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains("..");
    if local.is_empty() || !valid_domain {
        return None;
    }
    Some((email.to_owned(), email.to_lowercase()))
}

pub fn parse_role(text: &str) -> Option<Role> {
    match text {
        "passenger" => Some(Role::Passenger),
        "operator" => Some(Role::Operator),
        "admin" => Some(Role::Admin),
        _ => None,
    }
}

pub fn role_name(role: Role) -> &'static str {
    match role {
        Role::Passenger => "passenger",
        Role::Operator => "operator",
        Role::Admin => "admin",
    }
}

fn now_seconds() -> u64 {
    (platform::auth::device_cache::system_clock())()
}

pub fn internal_error() -> Response {
    platform::error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal_error",
        "unexpected error",
    )
}

/// Reads the account behind a verified session on every request. A disabled or unknown
/// account is refused; a database error fails the request closed.
pub async fn resolve_account(
    db: &PgPool,
    claims: SessionClaims,
) -> Result<Option<Principal>, Unavailable> {
    let row = sqlx::query_as::<_, (String, Option<DateTime<Utc>>)>(
        "SELECT role, disabled_at FROM accounts WHERE id = $1",
    )
    .bind(claims.sub)
    .fetch_optional(db)
    .await
    .map_err(|cause| {
        tracing::warn!(error = %cause, "cannot read account");
        Unavailable
    })?;
    Ok(match row {
        Some((role, None)) => parse_role(&role).map(|role| Principal::Account {
            id: claims.sub,
            role,
        }),
        _ => None,
    })
}

/// An account about to be inserted by [`insert_account`].
pub struct NewAccount<'a> {
    pub id: Uuid,
    pub email: &'a str,
    pub email_key: &'a str,
    pub password_hash: &'a str,
    pub role: Role,
}

/// Inserts an account and records `account_created` in one transaction. A unique violation
/// on `email_key` (not a prior lookup) is what reports `email_taken` (AUTH-005).
///
/// `created_by` is the administrator creating a staff account; `None` is a passenger
/// registering themselves. `address` is the request's network address, kept on the entry
/// only when an administrator made it (AUD-015).
pub async fn insert_account(
    state: &AppState,
    account: &NewAccount<'_>,
    created_by: Option<Uuid>,
    address: &str,
) -> Result<DateTime<Utc>, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    let created_at = sqlx::query_scalar::<_, DateTime<Utc>>(
        "INSERT INTO accounts (id, email, email_key, password_hash, role, created_by)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING created_at",
    )
    .bind(account.id)
    .bind(account.email)
    .bind(account.email_key)
    .bind(account.password_hash)
    .bind(role_name(account.role))
    .bind(created_by)
    .fetch_one(&mut *tx)
    .await?;
    let actor = match created_by {
        Some(admin) => (admin, Role::Admin),
        None => (account.id, Role::Passenger),
    };
    let event =
        SecurityEvent::account_created(Some(actor), account.id, account.role).with_address(address);
    emit_event(state.events.as_ref(), &mut tx, event).await?;
    tx.commit().await?;
    Ok(created_at)
}

/// `POST /api/v1/auth/register`: always a passenger; a `role` in the body is ignored.
pub async fn register(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<RegisterRequest>,
) -> Response {
    let Some((email, email_key)) = normalize_email(&body.email) else {
        return invalid_request("a valid email address is required");
    };
    if let Err(rule) = check_rules(&body.password, &email) {
        return weak_password(rule.message());
    }
    let Ok(hash) = state.passwords.hash(body.password).await else {
        return internal_error();
    };
    let id = Uuid::new_v4();
    let account = NewAccount {
        id,
        email: &email,
        email_key: &email_key,
        password_hash: &hash,
        role: Role::Passenger,
    };
    match insert_account(&state, &account, None, &client_address(&headers)).await {
        Ok(_) => (
            StatusCode::CREATED,
            Json(MeResponse {
                id,
                email,
                role: Role::Passenger,
            }),
        )
            .into_response(),
        Err(cause) if is_unique_violation(&cause) => conflict(
            error::EMAIL_TAKEN,
            "an account with this email already exists",
        ),
        Err(cause) => database_unavailable(&cause),
    }
}

/// Key under which sign-in failures for `raw` are counted.
fn limiter_key(raw: &str) -> String {
    raw.trim()
        .to_lowercase()
        .chars()
        .take(MAX_EMAIL_LENGTH)
        .collect()
}

/// `POST /api/v1/auth/login`: one failure body for an unknown email, a wrong password and a
/// disabled account; the unknown-email path does the same hashing work (AUTH-004).
pub async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<LoginRequest>,
) -> Response {
    let key = limiter_key(&body.email);
    let address = client_address(&headers);
    if let Err(retry_after) = state.limiter.check(&key, &address) {
        record_throttled(&state, &key, None).await;
        return rate_limited(retry_after);
    }

    let row = sqlx::query_as::<_, (Uuid, String, String, Option<DateTime<Utc>>)>(
        "SELECT id, role, password_hash, disabled_at FROM accounts WHERE email_key = $1",
    )
    .bind(&key)
    .fetch_optional(&state.db)
    .await;
    let row = match row {
        Ok(row) => row,
        Err(cause) => return database_unavailable(&cause),
    };
    let active = row
        .as_ref()
        .filter(|(_, _, _, disabled_at)| disabled_at.is_none());
    let stored_hash = active.map(|(_, _, hash, _)| hash.clone());
    let verified = body.password.len() <= MAX_SIGN_IN_PASSWORD_BYTES
        && state.passwords.verify(body.password, stored_hash).await;

    let account = active.and_then(|(id, role, _, _)| Some((*id, parse_role(role)?)));
    let (Some((id, role)), true) = (account, verified) else {
        // The account is named even when it is disabled; it was already loaded above, so a
        // failed attempt on an unknown email does no extra work (AUTH-004).
        let known = row.as_ref().map(|(id, _, _, _)| *id);
        return sign_in_failed(&state, &key, &address, known).await;
    };
    state.limiter.clear_email(&key);
    let Ok(token) = issue_session(
        state.config.session_secret.as_bytes(),
        id,
        role,
        now_seconds(),
    ) else {
        return internal_error();
    };
    if let Err(response) = record_sign_in(&state, id, role, &address).await {
        return response;
    }
    Json(LoginResponse {
        access_token: token,
        token_type: contracts::auth::AUTHORIZATION_SCHEME.to_owned(),
        expires_in: SESSION_LIFETIME_SECONDS,
    })
    .into_response()
}

/// Fingerprint of the attempted email, keyed with the audit secret (AUD-013). The typed
/// text is never recorded.
fn attempted_email(state: &AppState, key: &str) -> String {
    email_fingerprint(state.config.audit_secret.as_bytes(), key)
}

/// Counts the failure and records `sign_in_failed` in a short transaction of its own, then
/// answers with the uniform refusal. `account` is the account the email belongs to, if any.
async fn sign_in_failed(
    state: &AppState,
    key: &str,
    address: &str,
    account: Option<Uuid>,
) -> Response {
    state.limiter.record_failure(key, address);
    let event = SecurityEvent::sign_in_failed(&attempted_email(state, key), account);
    match record_in_own_transaction(state, event).await {
        Ok(()) => invalid_credentials(),
        Err(cause) => database_unavailable(&cause),
    }
}

/// Records `sign_in_throttled` the first time a fingerprint is refused by the rate limit in
/// a window (AUD-014). The refusal is the answer either way: a failure to store the entry is
/// logged, never turned into a different response (research R7).
async fn record_throttled(state: &AppState, key: &str, account: Option<Uuid>) {
    let fingerprint = attempted_email(state, key);
    crate::audit::record_throttled(state, &fingerprint, account).await;
}

/// Records a successful sign-in. Entries made by staff carry the network address (AUD-015).
async fn record_sign_in(
    state: &AppState,
    account: Uuid,
    role: Role,
    address: &str,
) -> Result<(), Response> {
    let event = SecurityEvent::sign_in(account, role).with_address(address);
    record_in_own_transaction(state, event)
        .await
        .map_err(|cause| database_unavailable(&cause))
}

/// Records one event in a short transaction of its own (sign-in paths).
async fn record_in_own_transaction(
    state: &AppState,
    event: SecurityEvent,
) -> Result<(), sqlx::Error> {
    let mut tx = state.db.begin().await?;
    emit_event(state.events.as_ref(), &mut tx, event).await?;
    tx.commit().await
}

/// `GET /api/v1/auth/me`: the identity comes from the verified principal only.
pub async fn me(State(state): State<AppState>, Caller(principal): Caller) -> Response {
    let Some(id) = principal.account_id() else {
        return unauthenticated();
    };
    let row = sqlx::query_as::<_, (String, String)>(
        "SELECT email, role FROM accounts WHERE id = $1 AND disabled_at IS NULL",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await;
    match row {
        Ok(Some((email, role))) => match parse_role(&role) {
            Some(role) => Json(MeResponse { id, email, role }).into_response(),
            None => internal_error(),
        },
        Ok(None) => unauthenticated(),
        Err(cause) => database_unavailable(&cause),
    }
}

/// `POST /api/v1/auth/password`: needs the current password, counts wrong ones toward the
/// sign-in limit and applies the same rules as registration (AUTH-020).
pub async fn change_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    Caller(principal): Caller,
    ApiJson(body): ApiJson<ChangePasswordRequest>,
) -> Response {
    let (Some(id), Some(role)) = (principal.account_id(), principal.role()) else {
        return unauthenticated();
    };
    let row = sqlx::query_as::<_, (String, String, String)>(
        "SELECT email, email_key, password_hash FROM accounts
         WHERE id = $1 AND disabled_at IS NULL",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await;
    let (email, email_key, stored_hash) = match row {
        Ok(Some(row)) => row,
        Ok(None) => return unauthenticated(),
        Err(cause) => return database_unavailable(&cause),
    };

    let address = client_address(&headers);
    if let Err(retry_after) = state.limiter.check(&email_key, &address) {
        record_throttled(&state, &email_key, Some(id)).await;
        return rate_limited(retry_after);
    }
    let verified = body.current_password.len() <= MAX_SIGN_IN_PASSWORD_BYTES
        && state
            .passwords
            .verify(body.current_password, Some(stored_hash))
            .await;
    if !verified {
        return sign_in_failed(&state, &email_key, &address, Some(id)).await;
    }
    state.limiter.clear_email(&email_key);

    if let Err(rule) = check_rules(&body.new_password, &email) {
        return weak_password(rule.message());
    }
    let Ok(new_hash) = state.passwords.hash(body.new_password).await else {
        return internal_error();
    };
    let result = async {
        let mut tx = state.db.begin().await?;
        sqlx::query(
            "UPDATE accounts SET password_hash = $2, password_changed_at = now() WHERE id = $1",
        )
        .bind(id)
        .bind(&new_hash)
        .execute(&mut *tx)
        .await?;
        let event = SecurityEvent::password_changed(id, role).with_address(&address);
        emit_event(state.events.as_ref(), &mut tx, event).await?;
        tx.commit().await
    }
    .await;
    match result {
        Ok(()) => no_content(),
        Err(cause) => database_unavailable(&cause),
    }
}

type StaffRow = (Uuid, String, String, Option<DateTime<Utc>>, DateTime<Utc>);

fn staff_item((id, email, role, disabled_at, created_at): StaffRow) -> Option<StaffItem> {
    Some(StaffItem {
        id,
        email,
        role: parse_role(&role)?,
        disabled: disabled_at.is_some(),
        created_at,
    })
}

/// `GET /api/v1/admin/staff`
pub async fn list_staff(State(state): State<AppState>) -> Response {
    let rows = sqlx::query_as::<_, StaffRow>(
        "SELECT id, email, role, disabled_at, created_at FROM accounts
         WHERE role IN ('operator', 'admin') ORDER BY created_at, email_key",
    )
    .fetch_all(&state.db)
    .await;
    match rows {
        Ok(rows) => {
            Json(rows.into_iter().filter_map(staff_item).collect::<Vec<_>>()).into_response()
        }
        Err(cause) => database_unavailable(&cause),
    }
}

/// `POST /api/v1/admin/staff`: an operator or an administrator with an initial password.
pub async fn create_staff(
    State(state): State<AppState>,
    headers: HeaderMap,
    Caller(principal): Caller,
    ApiJson(body): ApiJson<CreateStaffRequest>,
) -> Response {
    let Some(admin) = principal.account_id() else {
        return unauthenticated();
    };
    if body.role == Role::Passenger {
        return invalid_request("role must be operator or admin");
    }
    let Some((email, email_key)) = normalize_email(&body.email) else {
        return invalid_request("a valid email address is required");
    };
    if let Err(rule) = check_rules(&body.initial_password, &email) {
        return weak_password(rule.message());
    }
    let Ok(hash) = state.passwords.hash(body.initial_password).await else {
        return internal_error();
    };
    let id = Uuid::new_v4();
    let account = NewAccount {
        id,
        email: &email,
        email_key: &email_key,
        password_hash: &hash,
        role: body.role,
    };
    match insert_account(&state, &account, Some(admin), &client_address(&headers)).await {
        Ok(created_at) => (
            StatusCode::CREATED,
            Json(StaffItem {
                id,
                email,
                role: body.role,
                disabled: false,
                created_at,
            }),
        )
            .into_response(),
        Err(cause) if is_unique_violation(&cause) => conflict(
            error::EMAIL_TAKEN,
            "an account with this email already exists",
        ),
        Err(cause) => database_unavailable(&cause),
    }
}

/// `POST /api/v1/admin/staff/{id}/disable`: refused for the last active administrator. The
/// advisory lock makes two concurrent disables take turns, so one of them sees the other's
/// result when it counts (AUTH-021). Repeating it is `204`.
pub async fn disable_staff(
    State(state): State<AppState>,
    headers: HeaderMap,
    Caller(principal): Caller,
    Path(target): Path<String>,
) -> Response {
    let Some(admin) = principal.account_id() else {
        return unauthenticated();
    };
    let Ok(target) = Uuid::parse_str(&target) else {
        return not_found("no such staff account");
    };
    let address = client_address(&headers);
    enum Outcome {
        Done,
        Missing,
        LastAdmin,
    }
    let result = async {
        let mut tx = state.db.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(ADMIN_LOCK_KEY)
            .execute(&mut *tx)
            .await?;
        let row = sqlx::query_as::<_, (String, Option<DateTime<Utc>>)>(
            "SELECT role, disabled_at FROM accounts
             WHERE id = $1 AND role IN ('operator', 'admin')",
        )
        .bind(target)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((role, disabled_at)) = row else {
            return Ok(Outcome::Missing);
        };
        if disabled_at.is_some() {
            return Ok(Outcome::Done);
        }
        if role == "admin" {
            let active_admins = sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM accounts WHERE role = 'admin' AND disabled_at IS NULL",
            )
            .fetch_one(&mut *tx)
            .await?;
            if active_admins <= 1 {
                return Ok(Outcome::LastAdmin);
            }
        }
        sqlx::query("UPDATE accounts SET disabled_at = now() WHERE id = $1")
            .bind(target)
            .execute(&mut *tx)
            .await?;
        let event = SecurityEvent::account_disabled(admin, target).with_address(&address);
        emit_event(state.events.as_ref(), &mut tx, event).await?;
        tx.commit().await?;
        Ok::<_, sqlx::Error>(Outcome::Done)
    }
    .await;
    match result {
        Ok(Outcome::Done) => no_content(),
        Ok(Outcome::Missing) => not_found("no such staff account"),
        Ok(Outcome::LastAdmin) => conflict(
            error::LAST_ADMIN,
            "the last active administrator cannot be disabled",
        ),
        Err(cause) => database_unavailable(&cause),
    }
}

/// `POST /api/v1/admin/staff/{id}/password`: for a holder who forgot theirs.
pub async fn set_staff_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    Caller(principal): Caller,
    Path(target): Path<String>,
    ApiJson(body): ApiJson<SetStaffPasswordRequest>,
) -> Response {
    let Some(admin) = principal.account_id() else {
        return unauthenticated();
    };
    let Ok(target) = Uuid::parse_str(&target) else {
        return not_found("no such staff account");
    };
    let address = client_address(&headers);
    let email = sqlx::query_scalar::<_, String>(
        "SELECT email FROM accounts WHERE id = $1 AND role IN ('operator', 'admin')",
    )
    .bind(target)
    .fetch_optional(&state.db)
    .await;
    let email = match email {
        Ok(Some(email)) => email,
        Ok(None) => return not_found("no such staff account"),
        Err(cause) => return database_unavailable(&cause),
    };
    if let Err(rule) = check_rules(&body.new_password, &email) {
        return weak_password(rule.message());
    }
    let Ok(hash) = state.passwords.hash(body.new_password).await else {
        return internal_error();
    };
    let result = async {
        let mut tx = state.db.begin().await?;
        sqlx::query(
            "UPDATE accounts SET password_hash = $2, password_changed_at = now() WHERE id = $1",
        )
        .bind(target)
        .bind(&hash)
        .execute(&mut *tx)
        .await?;
        let event = SecurityEvent::staff_password_set(admin, target).with_address(&address);
        emit_event(state.events.as_ref(), &mut tx, event).await?;
        tx.commit().await
    }
    .await;
    match result {
        Ok(()) => no_content(),
        Err(cause) => database_unavailable(&cause),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emails_are_trimmed_and_keyed_in_lower_case() {
        assert_eq!(
            normalize_email("  Alice@Example.COM "),
            Some(("Alice@Example.COM".into(), "alice@example.com".into()))
        );
    }

    #[test]
    fn things_that_are_not_emails_are_refused() {
        for bad in [
            "",
            " ",
            "plain",
            "@example.com",
            "a@",
            "a@b",
            "a@@b.c",
            "a b@c.d",
            "a@b .c",
            "a@.c.d",
            "a@c.d.",
            "a@c..d",
            "a\u{0}@b.c",
            "a@b.c\nx",
        ] {
            assert_eq!(normalize_email(bad), None, "{bad:?}");
        }
        assert_eq!(normalize_email(&format!("{}@b.cd", "a".repeat(250))), None);
    }

    #[test]
    fn roles_round_trip_through_their_database_names() {
        for role in [Role::Passenger, Role::Operator, Role::Admin] {
            assert_eq!(parse_role(role_name(role)), Some(role));
        }
        assert_eq!(parse_role("device"), None);
        assert_eq!(parse_role("Admin"), None);
    }

    #[test]
    fn limiter_keys_are_trimmed_lower_case_and_bounded() {
        assert_eq!(limiter_key("  A@B.C "), "a@b.c");
        assert_eq!(limiter_key(&"X".repeat(10_000)).len(), MAX_EMAIL_LENGTH);
    }
}
