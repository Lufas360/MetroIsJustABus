//! Contract tests for the identity contract v1 (AUTH-017). The expected values are copied
//! from `specs/002-auth-roles-devices/contracts/identity-contract.md`, not derived from the
//! code under test.

use std::collections::HashSet;

use contracts::auth::{
    AUTH_CONTRACT_VERSION, AUTHORIZATION_SCHEME, DEVICE_KEY_CACHE_SECONDS, DEVICE_KEY_HEADER,
    DeviceType, Role, SERVICE_TOKEN_HEADER, SESSION_ISSUER, SESSION_LIFETIME_SECONDS,
    SecurityEventKind, SessionClaims, VerifyKeyResponse, error,
};
use serde_json::json;
use uuid::Uuid;

#[test]
fn contract_constants_match_the_document() {
    assert_eq!(AUTH_CONTRACT_VERSION, 1);
    assert_eq!(AUTHORIZATION_SCHEME, "Bearer");
    assert_eq!(SESSION_ISSUER, "metro-core");
    assert_eq!(SESSION_LIFETIME_SECONDS, 3600);
    assert_eq!(DEVICE_KEY_CACHE_SECONDS, 120);
}

#[test]
fn role_and_device_type_serialize_lower_case() {
    for (role, name) in [
        (Role::Passenger, "passenger"),
        (Role::Operator, "operator"),
        (Role::Admin, "admin"),
    ] {
        assert_eq!(serde_json::to_value(role).unwrap(), json!(name));
        assert_eq!(serde_json::from_value::<Role>(json!(name)).unwrap(), role);
    }
    for (kind, name) in [
        (DeviceType::Bus, "bus"),
        (DeviceType::Validator, "validator"),
    ] {
        assert_eq!(serde_json::to_value(kind).unwrap(), json!(name));
        assert_eq!(
            serde_json::from_value::<DeviceType>(json!(name)).unwrap(),
            kind
        );
    }
}

#[test]
fn unknown_role_or_device_type_is_rejected() {
    for bad in ["device", "Admin", "ADMIN", "root", ""] {
        assert!(serde_json::from_value::<Role>(json!(bad)).is_err(), "{bad}");
    }
    assert!(serde_json::from_value::<DeviceType>(json!("gateway")).is_err());
}

fn claims_json(role: serde_json::Value) -> serde_json::Value {
    json!({
        "iss": "metro-core",
        "sub": "6f0c1a52-27c1-4d5b-9a8e-0b6a0e7b5f11",
        "role": role,
        "iat": 1_700_000_000u64,
        "exp": 1_700_003_600u64,
        "ver": 1
    })
}

#[test]
fn session_claims_round_trip() {
    let claims = SessionClaims {
        iss: SESSION_ISSUER.to_owned(),
        sub: Uuid::parse_str("6f0c1a52-27c1-4d5b-9a8e-0b6a0e7b5f11").unwrap(),
        role: Role::Operator,
        iat: 1_700_000_000,
        exp: 1_700_003_600,
        ver: AUTH_CONTRACT_VERSION,
    };
    let value = serde_json::to_value(&claims).unwrap();
    assert_eq!(value, claims_json(json!("operator")));
    assert_eq!(
        serde_json::from_value::<SessionClaims>(value).unwrap(),
        claims
    );
}

#[test]
fn claims_with_device_or_unknown_role_do_not_deserialize() {
    assert!(serde_json::from_value::<SessionClaims>(claims_json(json!("device"))).is_err());
    assert!(serde_json::from_value::<SessionClaims>(claims_json(json!("superuser"))).is_err());
}

#[test]
fn claims_with_a_missing_claim_do_not_deserialize() {
    for missing in ["iss", "sub", "role", "iat", "exp", "ver"] {
        let mut value = claims_json(json!("admin"));
        value.as_object_mut().unwrap().remove(missing);
        assert!(
            serde_json::from_value::<SessionClaims>(value).is_err(),
            "{missing}"
        );
    }
}

#[test]
fn error_values_match_the_contract_table() {
    let table: [(&str, u16); 11] = [
        ("unauthenticated", 401),
        ("forbidden", 403),
        ("invalid_credentials", 401),
        ("rate_limited", 429),
        ("email_taken", 409),
        ("device_exists", 409),
        ("weak_password", 422),
        ("invalid_request", 422),
        ("last_admin", 409),
        ("not_found", 404),
        ("database_unavailable", 503),
    ];
    assert_eq!(error::ALL, table);
    let names: HashSet<_> = error::ALL.iter().map(|(name, _)| *name).collect();
    assert_eq!(names.len(), error::ALL.len(), "error values must be unique");
    assert_eq!(error::UNAUTHENTICATED, "unauthenticated");
    assert_eq!(error::DATABASE_UNAVAILABLE, "database_unavailable");
}

#[test]
fn header_names_are_lower_case() {
    assert_eq!(DEVICE_KEY_HEADER, "x-device-key");
    assert_eq!(SERVICE_TOKEN_HEADER, "x-service-token");
    for header in [DEVICE_KEY_HEADER, SERVICE_TOKEN_HEADER] {
        assert_eq!(header, header.to_ascii_lowercase());
    }
}

#[test]
fn verify_responses_match_the_contract_examples() {
    let valid = VerifyKeyResponse::Valid {
        device_id: "bus-01".into(),
        device_type: DeviceType::Bus,
    };
    let revoked = VerifyKeyResponse::Revoked {
        device_id: "bus-01".into(),
        device_type: DeviceType::Bus,
    };
    let cases = [
        (
            valid,
            json!({"outcome": "valid", "device_id": "bus-01", "device_type": "bus"}),
        ),
        (VerifyKeyResponse::Invalid, json!({"outcome": "invalid"})),
        (
            revoked,
            json!({"outcome": "revoked", "device_id": "bus-01", "device_type": "bus"}),
        ),
    ];
    for (response, example) in cases {
        assert_eq!(serde_json::to_value(&response).unwrap(), example);
        assert_eq!(
            serde_json::from_value::<VerifyKeyResponse>(example).unwrap(),
            response
        );
    }
}

#[test]
fn verify_response_ignores_unknown_fields_and_rejects_unknown_outcomes() {
    let future = json!({"outcome": "invalid", "added_later": true});
    assert_eq!(
        serde_json::from_value::<VerifyKeyResponse>(future).unwrap(),
        VerifyKeyResponse::Invalid
    );
    assert!(serde_json::from_value::<VerifyKeyResponse>(json!({"outcome": "maybe"})).is_err());
}

#[test]
fn security_event_kinds_are_snake_case() {
    let expected = [
        (SecurityEventKind::SignIn, "sign_in"),
        (SecurityEventKind::SignInFailed, "sign_in_failed"),
        (SecurityEventKind::SignInThrottled, "sign_in_throttled"),
        (SecurityEventKind::PasswordChanged, "password_changed"),
        (SecurityEventKind::AccountCreated, "account_created"),
        (SecurityEventKind::AccountDisabled, "account_disabled"),
        (SecurityEventKind::StaffPasswordSet, "staff_password_set"),
        (SecurityEventKind::DeviceRegistered, "device_registered"),
        (SecurityEventKind::DeviceDisabled, "device_disabled"),
        (SecurityEventKind::DeviceKeyIssued, "device_key_issued"),
        (SecurityEventKind::DeviceKeyRevoked, "device_key_revoked"),
        (SecurityEventKind::DisruptionCreated, "disruption_created"),
        (SecurityEventKind::DisruptionEdited, "disruption_edited"),
        (SecurityEventKind::DisruptionClosed, "disruption_closed"),
        (
            SecurityEventKind::DisruptionDismissed,
            "disruption_dismissed",
        ),
        (
            SecurityEventKind::NetworkItemCreated,
            "network_item_created",
        ),
        (SecurityEventKind::NetworkItemEdited, "network_item_edited"),
        (
            SecurityEventKind::NetworkItemRetired,
            "network_item_retired",
        ),
        (
            SecurityEventKind::BusCapacityChanged,
            "bus_capacity_changed",
        ),
        (SecurityEventKind::TicketTypeCreated, "ticket_type_created"),
        (SecurityEventKind::TicketTypeEdited, "ticket_type_edited"),
        (SecurityEventKind::TicketVoided, "ticket_voided"),
    ];
    for (kind, name) in expected {
        assert_eq!(serde_json::to_value(kind).unwrap(), json!(name));
    }
}

// Feature 007 (QRV-008): a validator is linked to a bus when it is registered. The field is
// additive and optional, so the contract version does not change.

#[test]
fn a_registration_from_before_the_bus_link_still_reads_and_omits_the_field() {
    let before: contracts::auth::RegisterDeviceRequest = serde_json::from_value(json!({
        "id": "validator-02", "name": "Validator 02", "device_type": "validator"
    }))
    .unwrap();
    assert_eq!(before.bus_id, None);
    assert!(
        serde_json::to_value(&before)
            .unwrap()
            .get("bus_id")
            .is_none()
    );
    assert_eq!(AUTH_CONTRACT_VERSION, 1);
}

#[test]
fn a_registration_with_a_bus_link_round_trips() {
    let example = json!({
        "id": "validator-02", "name": "Validator 02", "device_type": "validator", "bus_id": "bus-02"
    });
    let parsed: contracts::auth::RegisterDeviceRequest =
        serde_json::from_value(example.clone()).unwrap();
    assert_eq!(parsed.bus_id.as_deref(), Some("bus-02"));
    assert_eq!(serde_json::to_value(&parsed).unwrap(), example);
}

#[test]
fn a_device_view_shows_the_bus_link_only_when_there_is_one() {
    let unlinked: contracts::auth::DeviceItem = serde_json::from_value(json!({
        "id": "bus-01", "name": "Bus 01", "device_type": "bus", "disabled": false, "keys": []
    }))
    .unwrap();
    assert_eq!(unlinked.bus_id, None);
    assert!(
        serde_json::to_value(&unlinked)
            .unwrap()
            .get("bus_id")
            .is_none()
    );

    let linked_json = json!({
        "id": "validator-01", "name": "Validator 01", "device_type": "validator",
        "disabled": false, "keys": [], "bus_id": "bus-01"
    });
    let linked: contracts::auth::DeviceItem = serde_json::from_value(linked_json.clone()).unwrap();
    assert_eq!(linked.bus_id.as_deref(), Some("bus-01"));
    assert_eq!(serde_json::to_value(&linked).unwrap(), linked_json);
}

// Feature 012 (T045, owner decision 2026-12-05): a bus item shows its capacity and seated places;
// a validator item omits them, as a bus item omits `bus_id`. Additive and optional.

#[test]
fn a_device_view_shows_capacity_only_for_buses() {
    let before: contracts::auth::DeviceItem = serde_json::from_value(json!({
        "id": "bus-01", "name": "Bus 01", "device_type": "bus", "disabled": false, "keys": []
    }))
    .unwrap();
    assert_eq!((before.capacity, before.seated), (None, None));
    assert_eq!(AUTH_CONTRACT_VERSION, 1);

    let bus_json = json!({
        "id": "bus-01", "name": "Bus 01", "device_type": "bus", "disabled": false, "keys": [],
        "capacity": 136, "seated": 54
    });
    let bus: contracts::auth::DeviceItem = serde_json::from_value(bus_json.clone()).unwrap();
    assert_eq!((bus.capacity, bus.seated), (Some(136), Some(54)));
    assert_eq!(serde_json::to_value(&bus).unwrap(), bus_json);

    let validator = contracts::auth::DeviceItem {
        capacity: None,
        seated: None,
        ..serde_json::from_value(json!({
            "id": "validator-01", "name": "Validator 01", "device_type": "validator",
            "disabled": false, "keys": [], "bus_id": "bus-01"
        }))
        .unwrap()
    };
    let shown = serde_json::to_value(&validator).unwrap();
    assert!(shown.get("capacity").is_none() && shown.get("seated").is_none());
}
