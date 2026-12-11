//! The single route table (AUTH-008). The router is built only from [`TABLE`], so an endpoint
//! without an access rule cannot exist. The table mirrors
//! `specs/002-auth-roles-devices/contracts/access-matrix.md`; a later feature that implements
//! a scaffolded route replaces its stub here and keeps (or tightens) the rule.

use axum::{
    Router, middleware,
    routing::{MethodRouter, delete, get, post, put},
};
use contracts::{
    auth::{Access, DeviceType, Principal, Role, SessionClaims},
    network_edit::{LineValues, StopValues, TimetableValues, TripValues, VariantValues},
};
use futures::future::BoxFuture;
use platform::{
    auth::{PrincipalResolver, Unavailable, authorize},
    error,
};

use crate::{
    AppState, accounts, audit, devices, disruptions, live, network, occupancy, passes, purchase,
    ticket_admin, validation,
};

pub struct Entry {
    pub method: &'static str,
    pub path: &'static str,
    pub access: Access,
    pub route: fn() -> MethodRouter<AppState>,
    no_store: bool,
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
        no_store: false,
    }
}

const fn staff_search(path: &'static str, route: fn() -> MethodRouter<AppState>) -> Entry {
    Entry {
        no_store: true,
        ..entry("GET", path, STAFF, route)
    }
}

const PASSENGER: Access = Access::Roles(&[Role::Passenger]);
const STAFF: Access = Access::Roles(&[Role::Operator, Role::Admin]);
const ADMIN: Access = Access::Roles(&[Role::Admin]);
const VALIDATOR: Access = Access::Device(&[DeviceType::Validator]);

#[rustfmt::skip]
pub static TABLE: &[Entry] = &[
    // Network and schedules (FR-01, FR-02)
    entry("GET", "/api/v1/lines", Access::Public, || get(network::handlers::list_lines)),
    entry("GET", "/api/v1/lines/{id}", Access::Public, || get(network::handlers::get_line)),
    entry("GET", "/api/v1/stops", Access::Public, || get(network::handlers::list_stops)),
    entry("GET", "/api/v1/stops/{id}", Access::Public, || get(network::handlers::get_stop)),
    entry("GET", "/api/v1/trips", Access::Public, || get(network::handlers::list_trips)),
    entry("GET", "/api/v1/trips/{id}", Access::Public, || get(network::handlers::get_trip)),
    entry("GET", "/api/v1/network/sources", Access::Public, || get(network::handlers::get_sources)),
    entry("GET", "/api/v1/disruptions", Access::Public, || get(disruptions::handlers::list_public)),
    // Live data (FR-13, FR-15, FR-29). Miguel approved the two trip routes (#65, 2026-11-14) and
    // /api/v1/live (#65, 2026-11-16).
    entry("GET", "/api/v1/vehicles", Access::Public, || get(live::handlers::list_vehicles)),
    entry("GET", "/api/v1/live", Access::Public, || get(live::handlers::live_stream)),
    entry("GET", "/api/v1/live/trips", Access::Public, || get(live::handlers::list_live_trips)),
    entry("GET", "/api/v1/live/trips/{dated_trip_id}", Access::Public, || get(live::handlers::live_trip_detail)),
    entry("GET", "/api/v1/trips/{id}/occupancy", Access::Public, || get(occupancy::handlers::passenger)),
    // Accounts (FR-42)
    entry("POST", "/api/v1/auth/register", Access::Public, || post(accounts::register)),
    entry("POST", "/api/v1/auth/login", Access::Public, || post(accounts::login)),
    entry("GET", "/api/v1/auth/me", Access::Account, || get(accounts::me)),
    entry("POST", "/api/v1/auth/password", Access::Account, || post(accounts::change_password)),
    // Tickets (FR-03, FR-18..22)
    entry("GET", "/api/v1/ticket-types", Access::Public, || get(purchase::list_ticket_types)),
    entry("POST", "/api/v1/orders", PASSENGER, || post(purchase::create_order)),
    entry("GET", "/api/v1/orders/{id}", PASSENGER, || get(purchase::get_order)),
    entry("GET", "/api/v1/tickets", PASSENGER, || get(purchase::list_tickets)),
    entry("GET", "/api/v1/tickets/{id}/qr", PASSENGER, || get(validation::ticket_qr)),
    // 007 QRV-018 (FR-46): a passenger's own validations; a new matrix row.
    entry("GET", "/api/v1/tickets/{id}/validations", PASSENGER, || {
        get(validation::read::own_ticket_validations)
    }),
    entry("DELETE", "/api/v1/tickets/{id}/renewal", PASSENGER, || delete(passes::cancel_renewal)),
    // Validators (FR-04, FR-24..28)
    entry("POST", "/api/v1/validations", VALIDATOR, || post(validation::validate)),
    // Operations (FR-36..39, FR-29)
    staff_search("/api/v1/admin/trips", || get(network::staff_search::trips)),
    staff_search("/api/v1/admin/timetables", || get(network::staff_search::timetables)),
    staff_search("/api/v1/admin/variants", || get(network::staff_search::variants)),
    staff_search("/api/v1/admin/stops", || get(network::staff_search::stops)),
    staff_search("/api/v1/admin/lines", || get(network::staff_search::lines)),
    // 005 network editing (contracts/network-editing.md): POST /api/v1/admin/lines replaces its
    // scaffold, POST /api/v1/admin/schedules is removed (R13); new rows pending Miguel's review.
    entry("POST", "/api/v1/admin/lines", STAFF, || post(network::handlers::staff::create::<LineValues>)),
    entry("GET", "/api/v1/admin/lines/{id}", STAFF, || get(network::handlers::staff::read::<LineValues>)),
    entry("PUT", "/api/v1/admin/lines/{id}", STAFF, || put(network::handlers::staff::update::<LineValues>)),
    entry("POST", "/api/v1/admin/lines/{id}/retire", STAFF, || post(network::handlers::staff::retire::<LineValues>)),
    entry("POST", "/api/v1/admin/stops", STAFF, || post(network::handlers::staff::create::<StopValues>)),
    entry("GET", "/api/v1/admin/stops/{id}", STAFF, || get(network::handlers::staff::read::<StopValues>)),
    entry("PUT", "/api/v1/admin/stops/{id}", STAFF, || put(network::handlers::staff::update::<StopValues>)),
    entry("POST", "/api/v1/admin/stops/{id}/retire", STAFF, || post(network::handlers::staff::retire::<StopValues>)),
    entry("POST", "/api/v1/admin/variants", STAFF, || post(network::handlers::staff::create::<VariantValues>)),
    entry("GET", "/api/v1/admin/variants/{id}", STAFF, || get(network::handlers::staff::read::<VariantValues>)),
    entry("PUT", "/api/v1/admin/variants/{id}", STAFF, || put(network::handlers::staff::update::<VariantValues>)),
    entry("POST", "/api/v1/admin/variants/{id}/retire", STAFF, || post(network::handlers::staff::retire::<VariantValues>)),
    entry("POST", "/api/v1/admin/timetables", STAFF, || post(network::handlers::staff::create::<TimetableValues>)),
    entry("GET", "/api/v1/admin/timetables/{id}", STAFF, || get(network::handlers::staff::read::<TimetableValues>)),
    entry("PUT", "/api/v1/admin/timetables/{id}", STAFF, || put(network::handlers::staff::update::<TimetableValues>)),
    entry("POST", "/api/v1/admin/timetables/{id}/retire", STAFF, || post(network::handlers::staff::retire::<TimetableValues>)),
    entry("POST", "/api/v1/admin/trips", STAFF, || post(network::handlers::staff::create::<TripValues>)),
    entry("GET", "/api/v1/admin/trips/{id}", STAFF, || get(network::handlers::staff::read::<TripValues>)),
    entry("PUT", "/api/v1/admin/trips/{id}", STAFF, || put(network::handlers::staff::update::<TripValues>)),
    entry("POST", "/api/v1/admin/trips/{id}/retire", STAFF, || post(network::handlers::staff::retire::<TripValues>)),
    entry("GET", "/api/v1/admin/disruptions", STAFF, || get(disruptions::handlers::list_staff)),
    entry("POST", "/api/v1/admin/disruptions", STAFF, || post(disruptions::handlers::create)),
    // 005 (contracts/http-api.md): new rows, pending Miguel's review (T001).
    entry("GET", "/api/v1/admin/disruptions/{id}", STAFF, || get(disruptions::handlers::get_staff)),
    entry("PUT", "/api/v1/admin/disruptions/{id}", STAFF, || put(disruptions::handlers::edit)),
    entry("POST", "/api/v1/admin/disruptions/{id}/close", STAFF, || post(disruptions::handlers::close)),
    entry("POST", "/api/v1/admin/disruptions/{id}/dismiss", STAFF, || post(disruptions::handlers::dismiss)),
    // 010f (specs/010f-admin-tickets/contracts/http-api.md): the POST replaces its scaffold.
    entry("GET", "/api/v1/admin/ticket-types", STAFF, || get(ticket_admin::list_types)),
    entry("POST", "/api/v1/admin/ticket-types", STAFF, || post(ticket_admin::create_type)),
    entry("PUT", "/api/v1/admin/ticket-types/{id}", STAFF, || put(ticket_admin::edit_type)),
    entry("POST", "/api/v1/admin/tickets/search", STAFF, || post(ticket_admin::search)),
    entry("POST", "/api/v1/admin/tickets/{id}/void", STAFF, || post(ticket_admin::void)),
    entry("GET", "/api/v1/admin/validations", STAFF, || get(validation::read::list_validations)),
    entry("GET", "/api/v1/admin/validations/stats", STAFF, || get(validation::read::validation_stats)),
    entry("GET", "/api/v1/admin/occupancy", STAFF, || get(occupancy::handlers::list_staff)),
    // 012 (specs/012-occupancy/contracts/http-api.md, OCC-019): new rows, approved with the Plan
    // gate's one approving review (H4); Miguel asked to check them (012 T001).
    entry("GET", "/api/v1/admin/occupancy/trips/{dated_trip_id}", STAFF, || get(occupancy::handlers::trip_history)),
    entry("GET", "/api/v1/admin/occupancy/report", STAFF, || get(occupancy::report::report)),
    entry("GET", "/api/v1/admin/audit", ADMIN, || get(audit::list_audit)),
    // Staff accounts (FR-42)
    entry("GET", "/api/v1/admin/staff", ADMIN, || get(accounts::list_staff)),
    entry("POST", "/api/v1/admin/staff", ADMIN, || post(accounts::create_staff)),
    entry("POST", "/api/v1/admin/staff/{id}/disable", ADMIN, || post(accounts::disable_staff)),
    entry("POST", "/api/v1/admin/staff/{id}/password", ADMIN, || post(accounts::set_staff_password)),
    // Devices and keys (FR-40)
    entry("GET", "/api/v1/admin/devices", ADMIN, || get(devices::list_devices)),
    entry("POST", "/api/v1/admin/devices", ADMIN, || post(devices::register_device)),
    entry("POST", "/api/v1/admin/devices/{id}/disable", ADMIN, || post(devices::disable_device)),
    entry("POST", "/api/v1/admin/devices/{id}/keys", ADMIN, || post(devices::issue_key)),
    entry("POST", "/api/v1/admin/device-keys/{key_id}/revoke", ADMIN, || post(devices::revoke_key)),
    // 012 bus capacity (OCC-012..OCC-014, ASM-03): new rows, see the occupancy rows above.
    entry("GET", "/api/v1/admin/devices/{id}/capacity", ADMIN, || get(occupancy::capacity::get_capacity)),
    entry("PUT", "/api/v1/admin/devices/{id}/capacity", ADMIN, || put(occupancy::capacity::put_capacity)),
    // Internal, not proxied by nginx
    entry("POST", "/internal/v1/device-keys/verify", Access::Service, || post(devices::verify_key)),
];

/// Builds the router from [`TABLE`] and nothing else. A path outside the table is `404`.
pub fn router(state: AppState) -> Router {
    let mut router = Router::new();
    for entry in TABLE {
        let route = authorize((entry.route)(), state.auth.clone(), entry.access);
        let route = if entry.no_store {
            route.layer(middleware::map_response(network::staff_search::no_store))
        } else {
            route
        };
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
        claims: SessionClaims,
    ) -> BoxFuture<'_, Result<Option<Principal>, Unavailable>> {
        Box::pin(accounts::resolve_account(&self.db, claims))
    }

    fn device(&self, key: &str) -> BoxFuture<'_, Result<Option<Principal>, Unavailable>> {
        let key = key.to_owned();
        Box::pin(async move { devices::resolve_device(&self.db, &key).await })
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
        ("GET", "/api/v1/stops/{id}", "P"),
        ("GET", "/api/v1/trips", "P"),
        ("GET", "/api/v1/trips/{id}", "P"),
        ("GET", "/api/v1/network/sources", "P"),
        ("GET", "/api/v1/disruptions", "P"),
        ("GET", "/api/v1/vehicles", "P"),
        // 004 (access-matrix.md): all three rows approved by Miguel on #65.
        ("GET", "/api/v1/live", "P"),
        ("GET", "/api/v1/live/trips", "P"),
        ("GET", "/api/v1/live/trips/{dated_trip_id}", "P"),
        ("GET", "/api/v1/ticket-types", "P"),
        ("GET", "/api/v1/trips/{id}/occupancy", "P"),
        ("POST", "/api/v1/orders", "Pa"),
        ("GET", "/api/v1/orders/{id}", "Pa"),
        ("GET", "/api/v1/tickets", "Pa"),
        ("GET", "/api/v1/tickets/{id}/qr", "Pa"),
        ("GET", "/api/v1/tickets/{id}/validations", "Pa"),
        ("DELETE", "/api/v1/tickets/{id}/renewal", "Pa"),
        ("POST", "/api/v1/validations", "Dv(validator)"),
        // 005 network editing: new rows, pending Miguel's review; /admin/schedules removed.
        ("GET", "/api/v1/admin/lines", "Op"),
        ("POST", "/api/v1/admin/lines", "Op"),
        ("GET", "/api/v1/admin/lines/{id}", "Op"),
        ("PUT", "/api/v1/admin/lines/{id}", "Op"),
        ("POST", "/api/v1/admin/lines/{id}/retire", "Op"),
        ("GET", "/api/v1/admin/stops", "Op"),
        ("POST", "/api/v1/admin/stops", "Op"),
        ("GET", "/api/v1/admin/stops/{id}", "Op"),
        ("PUT", "/api/v1/admin/stops/{id}", "Op"),
        ("POST", "/api/v1/admin/stops/{id}/retire", "Op"),
        ("GET", "/api/v1/admin/variants", "Op"),
        ("POST", "/api/v1/admin/variants", "Op"),
        ("GET", "/api/v1/admin/variants/{id}", "Op"),
        ("PUT", "/api/v1/admin/variants/{id}", "Op"),
        ("POST", "/api/v1/admin/variants/{id}/retire", "Op"),
        ("GET", "/api/v1/admin/timetables", "Op"),
        ("POST", "/api/v1/admin/timetables", "Op"),
        ("GET", "/api/v1/admin/timetables/{id}", "Op"),
        ("PUT", "/api/v1/admin/timetables/{id}", "Op"),
        ("POST", "/api/v1/admin/timetables/{id}/retire", "Op"),
        ("GET", "/api/v1/admin/trips", "Op"),
        ("POST", "/api/v1/admin/trips", "Op"),
        ("GET", "/api/v1/admin/trips/{id}", "Op"),
        ("PUT", "/api/v1/admin/trips/{id}", "Op"),
        ("POST", "/api/v1/admin/trips/{id}/retire", "Op"),
        ("GET", "/api/v1/admin/disruptions", "Op"),
        ("POST", "/api/v1/admin/disruptions", "Op"),
        // 005 (access-matrix.md): new rows, pending Miguel's review.
        ("GET", "/api/v1/admin/disruptions/{id}", "Op"),
        ("PUT", "/api/v1/admin/disruptions/{id}", "Op"),
        ("POST", "/api/v1/admin/disruptions/{id}/close", "Op"),
        ("POST", "/api/v1/admin/disruptions/{id}/dismiss", "Op"),
        ("GET", "/api/v1/admin/ticket-types", "Op"),
        ("POST", "/api/v1/admin/ticket-types", "Op"),
        ("PUT", "/api/v1/admin/ticket-types/{id}", "Op"),
        ("POST", "/api/v1/admin/tickets/search", "Op"),
        ("POST", "/api/v1/admin/tickets/{id}/void", "Op"),
        ("GET", "/api/v1/admin/validations", "Op"),
        ("GET", "/api/v1/admin/validations/stats", "Op"),
        ("GET", "/api/v1/admin/occupancy", "Op"),
        ("GET", "/api/v1/admin/audit", "Ad"),
        // 012 (access-matrix.md "core-api, new routes of 012"): approved with the Plan gate's
        // one approving review (H4); Miguel asked to check them.
        ("GET", "/api/v1/admin/occupancy/trips/{dated_trip_id}", "Op"),
        ("GET", "/api/v1/admin/devices/{id}/capacity", "Ad"),
        ("PUT", "/api/v1/admin/devices/{id}/capacity", "Ad"),
        ("GET", "/api/v1/admin/occupancy/report", "Op"),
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
                ["GET", "POST", "PUT", "DELETE"].contains(&e.method),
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
