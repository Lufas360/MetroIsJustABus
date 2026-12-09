//! US4: history visibility follows the role (AUD-010, FR-46; spec clarification 2026-11-12).
//!
//! 013 does not build history routes. Each feature that produces history exposes its own, and
//! this file checks, for every producer, that its route has the access class FR-46 needs and
//! that callers of the wrong kind are refused. A producer that is not built yet is reported as
//! `pending`, never as passed, and is counted separately.
//!
//! Who flips a pending row: nobody has to edit this file. A row becomes `checked`, and the full
//! caller check applies to it, the moment its route stops answering `501`. Every producer in
//! `core-api` is built (007 validations and a passenger's own validations, 004 and 005
//! disruptions, 012 occupancy), so none is pending today; a producer added later with a `501`
//! scaffold is reported as pending again.
//!
//! The notifications routes (008) live in the notifications service, outside this crate, so they
//! cannot be checked here. `every_notification_route_is_for_passengers_only` in
//! `services/notifications/tests/server.rs` checks them against every kind of caller; that test
//! is run by `cargo test --workspace`, not by this file.
//!
//! Two-passenger isolation (one passenger never sees another's tickets or orders) is proven by
//! `own_data.rs` and `purchase_access.rs`; run them with this file:
//!   cargo test -p core-api --test history_visibility --test own_data --test purchase_access

mod common;

use axum::http::StatusCode;
use common::{Api, bearer, insert_account, insert_device, insert_key, state};
use contracts::auth::{Access, DeviceType, Role};
use core_api::access::TABLE;
use sqlx::PgPool;

struct Producer {
    feature: &'static str,
    what: &'static str,
    method: &'static str,
    path: &'static str,
    /// The access class FR-46 needs, in the vocabulary of the access matrix.
    class: &'static str,
}

const PRODUCERS: &[Producer] = &[
    Producer {
        feature: "006",
        what: "a passenger's own tickets",
        method: "GET",
        path: "/api/v1/tickets",
        class: "Pa",
    },
    Producer {
        feature: "006",
        what: "a passenger's own order",
        method: "GET",
        path: "/api/v1/orders/{id}",
        class: "Pa",
    },
    Producer {
        feature: "007",
        what: "a passenger's own validations (QRV-018)",
        method: "GET",
        path: "/api/v1/tickets/{id}/validations",
        class: "Pa",
    },
    Producer {
        feature: "007",
        what: "validation history for staff (FR-39)",
        method: "GET",
        path: "/api/v1/admin/validations",
        class: "Op",
    },
    Producer {
        feature: "004/005",
        what: "disruption history for staff (FR-37)",
        method: "GET",
        path: "/api/v1/admin/disruptions",
        class: "Op",
    },
    Producer {
        feature: "012",
        what: "occupancy history for staff (FR-29)",
        method: "GET",
        path: "/api/v1/admin/occupancy",
        class: "Op",
    },
    Producer {
        feature: "013",
        what: "the audit log, administrators only (FR-46)",
        method: "GET",
        path: "/api/v1/admin/audit",
        class: "Ad",
    },
];

/// Producers whose routes are not in `core-api`, so this crate cannot check them, and where each
/// is checked instead.
const OUTSIDE_CORE: &[(&str, &str)] = &[(
    "008",
    "a passenger's own notifications and subscriptions, checked by \
     every_notification_route_is_for_passengers_only in services/notifications/tests/server.rs",
)];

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

/// Who may reach a route of `class`.
fn allowed(class: &str, caller: &str) -> bool {
    match class {
        "Pa" => caller == "passenger",
        "Op" => matches!(caller, "operator" | "admin"),
        "Ad" => caller == "admin",
        other => panic!("no history route has class {other}"),
    }
}

const BUS_KEY: &str = "mk_test-bus-key-0000000000000000000000000000";
const VALIDATOR_KEY: &str = "mk_test-validator-key-00000000000000000000";

fn concrete(path: &str) -> String {
    path.replace("{id}", "x")
}

#[sqlx::test]
async fn every_history_producer_has_the_access_class_fr_46_needs(pool: PgPool) {
    let passenger =
        insert_account(&pool, "p@example.com", Role::Passenger, "a long password").await;
    let operator = insert_account(&pool, "o@example.com", Role::Operator, "a long password").await;
    let admin = insert_account(&pool, "a@example.com", Role::Admin, "a long password").await;
    insert_device(&pool, "bus-test", DeviceType::Bus).await;
    insert_key(&pool, "bus-test", BUS_KEY).await;
    insert_device(&pool, "validator-test", DeviceType::Validator).await;
    insert_key(&pool, "validator-test", VALIDATOR_KEY).await;
    let api = Api::new(state(pool.clone()));

    let callers: [(&str, Option<(&str, String)>); 6] = [
        ("anonymous", None),
        (
            "passenger",
            Some(("authorization", bearer(passenger, Role::Passenger))),
        ),
        (
            "operator",
            Some(("authorization", bearer(operator, Role::Operator))),
        ),
        ("admin", Some(("authorization", bearer(admin, Role::Admin)))),
        ("bus", Some(("x-device-key", BUS_KEY.to_owned()))),
        (
            "validator",
            Some(("x-device-key", VALIDATOR_KEY.to_owned())),
        ),
    ];

    let (mut checked, mut pending) = (Vec::new(), Vec::new());
    for producer in PRODUCERS {
        let entry = TABLE
            .iter()
            .find(|e| e.method == producer.method && e.path == producer.path)
            .unwrap_or_else(|| {
                panic!(
                    "{} {} is not in the access table",
                    producer.method, producer.path
                )
            });
        assert_eq!(
            letter(entry.access),
            producer.class,
            "{} {} ({}, feature {}) has the wrong access class for FR-46",
            producer.method,
            producer.path,
            producer.what,
            producer.feature
        );

        // The one caller that may reach the route tells whether it is built yet.
        let reaching = ["passenger", "operator", "admin"]
            .into_iter()
            .find(|caller| allowed(producer.class, caller))
            .unwrap();
        let (_, credential) = callers.iter().find(|(name, _)| *name == reaching).unwrap();
        let (name, value) = credential.as_ref().unwrap();
        let reply = api
            .call(
                producer.method,
                &concrete(producer.path),
                &[(*name, value.as_str())],
                None,
            )
            .await;
        if reply.status == StatusCode::NOT_IMPLEMENTED {
            pending.push(format!(
                "feature {}: {} ({} {}) is a scaffold naming {}",
                producer.feature,
                producer.what,
                producer.method,
                producer.path,
                reply.json["requirement"]
            ));
            continue;
        }

        // Built: every caller is served or refused exactly as FR-46 says.
        for (caller, credential) in &callers {
            let headers: Vec<(&str, &str)> =
                credential.iter().map(|(n, v)| (*n, v.as_str())).collect();
            let reply = api
                .call(producer.method, &concrete(producer.path), &headers, None)
                .await;
            let expected_refusal = if *caller == "anonymous" {
                Some(StatusCode::UNAUTHORIZED)
            } else if allowed(producer.class, caller) {
                None
            } else {
                Some(StatusCode::FORBIDDEN)
            };
            match expected_refusal {
                Some(status) => assert_eq!(
                    reply.status, status,
                    "{} {} as {caller} ({})",
                    producer.method, producer.path, producer.what
                ),
                None => assert!(
                    reply.status != StatusCode::UNAUTHORIZED
                        && reply.status != StatusCode::FORBIDDEN
                        && reply.status != StatusCode::NOT_IMPLEMENTED,
                    "{} {} as {caller} answered {}",
                    producer.method,
                    producer.path,
                    reply.status
                ),
            }
        }
        checked.push(format!("feature {}: {}", producer.feature, producer.what));
    }

    // Report what was checked and what is not built, separately: pending is not passed.
    println!(
        "FR-46 visibility: {} checked, {} pending, {} outside core-api",
        checked.len(),
        pending.len(),
        OUTSIDE_CORE.len()
    );
    for line in &checked {
        println!("  checked: {line}");
    }
    for line in &pending {
        println!("  pending: {line}");
    }
    for (feature, what) in OUTSIDE_CORE {
        println!("  outside core-api: feature {feature}: {what}");
    }
    assert_eq!(checked.len() + pending.len(), PRODUCERS.len());
    // These two exist today; the check must never silently stop covering them.
    assert!(checked.iter().any(|l| l.contains("own tickets")));
    assert!(checked.iter().any(|l| l.contains("audit log")));
}

#[sqlx::test]
async fn the_audit_log_is_for_administrators_and_not_for_operators_who_see_operational_history(
    pool: PgPool,
) {
    // FR-46: operators get operational history, never the audit log.
    let operator = insert_account(&pool, "o@example.com", Role::Operator, "a long password").await;
    let admin = insert_account(&pool, "a@example.com", Role::Admin, "a long password").await;
    let api = Api::new(state(pool));
    let as_operator = bearer(operator, Role::Operator);
    let as_admin = bearer(admin, Role::Admin);

    let audit = api
        .get("/api/v1/admin/audit", &[("authorization", &as_operator)])
        .await;
    assert_eq!(audit.status, StatusCode::FORBIDDEN);
    let audit = api
        .get("/api/v1/admin/audit", &[("authorization", &as_admin)])
        .await;
    assert_eq!(audit.status, StatusCode::OK);

    for path in ["/api/v1/admin/validations", "/api/v1/admin/occupancy"] {
        let reply = api.get(path, &[("authorization", &as_operator)]).await;
        assert!(
            reply.status != StatusCode::UNAUTHORIZED && reply.status != StatusCode::FORBIDDEN,
            "an operator reaches {path}"
        );
    }
}
