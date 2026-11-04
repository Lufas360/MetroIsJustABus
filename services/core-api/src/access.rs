//! The single route table (AUTH-008). The router is built only from [`TABLE`], so an endpoint
//! without an access rule cannot exist. The table mirrors
//! `specs/002-auth-roles-devices/contracts/access-matrix.md`; a later feature that implements
//! a scaffolded route replaces its stub here and keeps (or tightens) the rule.

use axum::{
    Router,
    routing::{MethodRouter, delete, get, post},
};
use contracts::auth::{Access, DeviceType, Principal, Role, SessionClaims};
use futures::future::BoxFuture;
use platform::{
    auth::{PrincipalResolver, Unavailable, authorize},
    error, not_implemented,
};

use crate::{AppState, routes};

pub struct Entry {
    pub method: &'static str,
    pub path: &'static str,
    pub access: Access,
    pub route: fn() -> MethodRouter<AppState>,
}

const fn entry(
    method: &'static str,
    path: &'static str,
    access: Access,
    route: fn() -> MethodRouter<AppState>,
) -> Entry {
    Entry {
        method,
        path,
        access,
        route,
    }
}

/// `501` handler naming the requirement that will implement the route.
macro_rules! todo_route {
    (get, $requirement:literal) => {
        || get(|| async { not_implemented($requirement) })
    };
    (post, $requirement:literal) => {
        || post(|| async { not_implemented($requirement) })
    };
    (delete, $requirement:literal) => {
        || delete(|| async { not_implemented($requirement) })
    };
}

const PASSENGER: Access = Access::Roles(&[Role::Passenger]);
const STAFF: Access = Access::Roles(&[Role::Operator, Role::Admin]);
const ADMIN: Access = Access::Roles(&[Role::Admin]);
const VALIDATOR: Access = Access::Device(&[DeviceType::Validator]);

pub static TABLE: &[Entry] = &[
    // Network and schedules (FR-01, FR-02)
    entry("GET", "/api/v1/lines", Access::Public, || {
        get(routes::list_lines)
    }),
    entry(
        "GET",
        "/api/v1/lines/{id}",
        Access::Public,
        todo_route!(get, "FR-01"),
    ),
    entry(
        "GET",
        "/api/v1/stops",
        Access::Public,
        todo_route!(get, "FR-01"),
    ),
    entry(
        "GET",
        "/api/v1/trips",
        Access::Public,
        todo_route!(get, "FR-01"),
    ),
    entry(
        "GET",
        "/api/v1/disruptions",
        Access::Public,
        todo_route!(get, "FR-02"),
    ),
    // Live data (FR-13, FR-15, FR-29)
    entry("GET", "/api/v1/vehicles", Access::Public, || {
        get(routes::list_vehicles)
    }),
    entry(
        "GET",
        "/api/v1/trips/{id}/occupancy",
        Access::Public,
        todo_route!(get, "FR-29"),
    ),
    // Accounts (FR-42)
    entry(
        "POST",
        "/api/v1/auth/register",
        Access::Public,
        todo_route!(post, "FR-42"),
    ),
    entry(
        "POST",
        "/api/v1/auth/login",
        Access::Public,
        todo_route!(post, "FR-42"),
    ),
    entry(
        "GET",
        "/api/v1/auth/me",
        Access::Account,
        todo_route!(get, "FR-42"),
    ),
    entry(
        "POST",
        "/api/v1/auth/password",
        Access::Account,
        todo_route!(post, "FR-42"),
    ),
    // Tickets (FR-03, FR-18..22)
    entry(
        "GET",
        "/api/v1/ticket-types",
        Access::Public,
        todo_route!(get, "FR-18"),
    ),
    entry(
        "POST",
        "/api/v1/orders",
        PASSENGER,
        todo_route!(post, "FR-19"),
    ),
    entry(
        "GET",
        "/api/v1/tickets",
        PASSENGER,
        todo_route!(get, "FR-03"),
    ),
    entry(
        "GET",
        "/api/v1/tickets/{id}/qr",
        PASSENGER,
        todo_route!(get, "FR-23"),
    ),
    entry(
        "DELETE",
        "/api/v1/tickets/{id}/renewal",
        PASSENGER,
        todo_route!(delete, "FR-22"),
    ),
    // Validators (FR-04, FR-24..28)
    entry(
        "POST",
        "/api/v1/validations",
        VALIDATOR,
        todo_route!(post, "FR-04"),
    ),
    // Operations (FR-36..39, FR-29)
    entry(
        "POST",
        "/api/v1/admin/lines",
        STAFF,
        todo_route!(post, "FR-36"),
    ),
    entry(
        "POST",
        "/api/v1/admin/schedules",
        STAFF,
        todo_route!(post, "FR-36"),
    ),
    entry(
        "GET",
        "/api/v1/admin/disruptions",
        STAFF,
        todo_route!(get, "FR-37"),
    ),
    entry(
        "POST",
        "/api/v1/admin/disruptions",
        STAFF,
        todo_route!(post, "FR-37"),
    ),
    entry(
        "POST",
        "/api/v1/admin/ticket-types",
        STAFF,
        todo_route!(post, "FR-38"),
    ),
    entry(
        "GET",
        "/api/v1/admin/validations",
        STAFF,
        todo_route!(get, "FR-39"),
    ),
    entry(
        "GET",
        "/api/v1/admin/occupancy",
        STAFF,
        todo_route!(get, "FR-29"),
    ),
    entry(
        "GET",
        "/api/v1/admin/audit",
        ADMIN,
        todo_route!(get, "FR-41"),
    ),
    // Staff accounts (FR-42)
    entry(
        "GET",
        "/api/v1/admin/staff",
        ADMIN,
        todo_route!(get, "FR-42"),
    ),
    entry(
        "POST",
        "/api/v1/admin/staff",
        ADMIN,
        todo_route!(post, "FR-42"),
    ),
    entry(
        "POST",
        "/api/v1/admin/staff/{id}/disable",
        ADMIN,
        todo_route!(post, "FR-42"),
    ),
    entry(
        "POST",
        "/api/v1/admin/staff/{id}/password",
        ADMIN,
        todo_route!(post, "FR-42"),
    ),
    // Devices and keys (FR-40)
    entry(
        "GET",
        "/api/v1/admin/devices",
        ADMIN,
        todo_route!(get, "FR-40"),
    ),
    entry(
        "POST",
        "/api/v1/admin/devices",
        ADMIN,
        todo_route!(post, "FR-40"),
    ),
    entry(
        "POST",
        "/api/v1/admin/devices/{id}/disable",
        ADMIN,
        todo_route!(post, "FR-40"),
    ),
    entry(
        "POST",
        "/api/v1/admin/devices/{id}/keys",
        ADMIN,
        todo_route!(post, "FR-40"),
    ),
    entry(
        "POST",
        "/api/v1/admin/device-keys/{key_id}/revoke",
        ADMIN,
        todo_route!(post, "FR-40"),
    ),
    // Internal, not proxied by nginx
    entry(
        "POST",
        "/internal/v1/device-keys/verify",
        Access::Service,
        todo_route!(post, "FR-40"),
    ),
];

/// Builds the router from [`TABLE`] and nothing else. A path outside the table is `404`.
pub fn router(state: AppState) -> Router {
    let mut router = Router::new();
    for entry in TABLE {
        let route = authorize((entry.route)(), state.auth.clone(), entry.access);
        router = router.route(entry.path, route);
    }
    router
        .fallback(|| async {
            error(
                axum::http::StatusCode::NOT_FOUND,
                contracts::auth::error::NOT_FOUND,
                "no such route",
            )
        })
        .with_state(state)
}

/// Resolves verified credentials against the database; a read error fails the request
/// closed (`503`) instead of letting it through.
pub struct CoreResolver {
    #[allow(dead_code)] // Used once accounts and devices are read from the database.
    db: sqlx::PgPool,
}

impl CoreResolver {
    pub fn new(db: sqlx::PgPool) -> Self {
        Self { db }
    }
}

impl PrincipalResolver for CoreResolver {
    fn account(
        &self,
        _claims: SessionClaims,
    ) -> BoxFuture<'_, Result<Option<Principal>, Unavailable>> {
        Box::pin(async { Ok(None) })
    }

    fn device(&self, _key: &str) -> BoxFuture<'_, Result<Option<Principal>, Unavailable>> {
        Box::pin(async { Ok(None) })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn letter(access: Access) -> &'static str {
        match access {
            Access::Public => "P",
            Access::Account => "A",
            Access::Roles([Role::Passenger]) => "Pa",
            Access::Roles([Role::Operator, Role::Admin]) => "Op",
            Access::Roles([Role::Admin]) => "Ad",
            Access::Device([DeviceType::Bus]) => "Dv(bus)",
            Access::Device([DeviceType::Validator]) => "Dv(validator)",
            Access::Service => "Svc",
            other => panic!("rule not in the matrix vocabulary: {other:?}"),
        }
    }

    /// Copied from access-matrix.md, not generated from [`TABLE`].
    const EXPECTED: &[(&str, &str, &str)] = &[
        ("POST", "/api/v1/auth/register", "P"),
        ("POST", "/api/v1/auth/login", "P"),
        ("GET", "/api/v1/auth/me", "A"),
        ("POST", "/api/v1/auth/password", "A"),
        ("GET", "/api/v1/admin/staff", "Ad"),
        ("POST", "/api/v1/admin/staff", "Ad"),
        ("POST", "/api/v1/admin/staff/{id}/disable", "Ad"),
        ("POST", "/api/v1/admin/staff/{id}/password", "Ad"),
        ("GET", "/api/v1/admin/devices", "Ad"),
        ("POST", "/api/v1/admin/devices", "Ad"),
        ("POST", "/api/v1/admin/devices/{id}/disable", "Ad"),
        ("POST", "/api/v1/admin/devices/{id}/keys", "Ad"),
        ("POST", "/api/v1/admin/device-keys/{key_id}/revoke", "Ad"),
        ("POST", "/internal/v1/device-keys/verify", "Svc"),
        ("GET", "/api/v1/lines", "P"),
        ("GET", "/api/v1/lines/{id}", "P"),
        ("GET", "/api/v1/stops", "P"),
        ("GET", "/api/v1/trips", "P"),
        ("GET", "/api/v1/disruptions", "P"),
        ("GET", "/api/v1/vehicles", "P"),
        ("GET", "/api/v1/ticket-types", "P"),
        ("GET", "/api/v1/trips/{id}/occupancy", "P"),
        ("POST", "/api/v1/orders", "Pa"),
        ("GET", "/api/v1/tickets", "Pa"),
        ("GET", "/api/v1/tickets/{id}/qr", "Pa"),
        ("DELETE", "/api/v1/tickets/{id}/renewal", "Pa"),
        ("POST", "/api/v1/validations", "Dv(validator)"),
        ("POST", "/api/v1/admin/lines", "Op"),
        ("POST", "/api/v1/admin/schedules", "Op"),
        ("GET", "/api/v1/admin/disruptions", "Op"),
        ("POST", "/api/v1/admin/disruptions", "Op"),
        ("POST", "/api/v1/admin/ticket-types", "Op"),
        ("GET", "/api/v1/admin/validations", "Op"),
        ("GET", "/api/v1/admin/occupancy", "Op"),
        ("GET", "/api/v1/admin/audit", "Ad"),
    ];

    #[test]
    fn the_table_matches_the_access_matrix_exactly() {
        let table: HashSet<_> = TABLE
            .iter()
            .map(|e| (e.method, e.path, letter(e.access)))
            .collect();
        let expected: HashSet<_> = EXPECTED.iter().copied().collect();
        assert_eq!(
            table.symmetric_difference(&expected).collect::<Vec<_>>(),
            Vec::<&(&str, &str, &str)>::new()
        );
    }

    #[test]
    fn no_method_and_path_is_listed_twice() {
        let mut seen = HashSet::new();
        for e in TABLE {
            assert!(
                seen.insert((e.method, e.path)),
                "{} {} twice",
                e.method,
                e.path
            );
        }
    }

    #[test]
    fn every_entry_has_a_valid_method_and_an_api_or_internal_path() {
        for e in TABLE {
            assert!(
                ["GET", "POST", "DELETE"].contains(&e.method),
                "{}",
                e.method
            );
            assert!(
                e.path.starts_with("/api/v1/") || e.path.starts_with("/internal/v1/"),
                "{}",
                e.path
            );
        }
    }

    #[test]
    fn only_the_documented_routes_are_public() {
        let public: HashSet<_> = TABLE
            .iter()
            .filter(|e| e.access == Access::Public)
            .map(|e| e.path)
            .collect();
        assert!(
            !public
                .iter()
                .any(|p| p.contains("/admin") || p.contains("/internal"))
        );
        assert!(!public.contains("/api/v1/auth/me"));
    }
}
