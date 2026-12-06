//! Contract tests for the audit event additions (AUD-001, 002, 006, 013, 015). The expected
//! shapes are copied from `specs/013-audit-and-history/contracts/audit-events.md`, not derived
//! from the code under test.

use contracts::auth::{
    AUTH_CONTRACT_VERSION, DeviceType, MAX_EVENT_ADDRESS_LENGTH, Role, SecurityEvent,
    SecurityEventKind,
};
use serde_json::json;
use uuid::Uuid;

const FINGERPRINT: &str = "email#0123456789abcdef0123456789abcdef";

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

#[test]
fn the_contract_version_is_unchanged_because_session_tokens_carry_it() {
    assert_eq!(AUTH_CONTRACT_VERSION, 1);
}

#[test]
fn an_event_serialised_before_this_feature_still_deserialises() {
    let old = json!({
        "occurred_at": "2026-11-12T09:31:07Z",
        "kind": "device_key_revoked",
        "actor": "6f0c1a52-27c1-4d5b-9a8e-0b6a0e7b5f11",
        "subject": "b1f3c7de-0a52-4f6e-8d11-5c2e4a9b7701"
    });
    let event: SecurityEvent = serde_json::from_value(old).unwrap();
    assert_eq!(event.kind, SecurityEventKind::DeviceKeyRevoked);
    assert_eq!(event.actor_role, None);
    assert_eq!(event.before, None);
    assert_eq!(event.after, None);
    assert_eq!(event.address, None);
}

#[test]
fn absent_new_fields_are_omitted_when_serialised() {
    let value = serde_json::to_value(SecurityEvent::sign_in_failed(FINGERPRINT, None)).unwrap();
    let object = value.as_object().unwrap();
    for field in ["actor_role", "before", "after", "address"] {
        assert!(!object.contains_key(field), "{field} should be omitted");
    }
}

#[test]
fn sign_in_events_carry_no_values() {
    let account = id(1);
    for event in [
        SecurityEvent::sign_in(account, Role::Passenger),
        SecurityEvent::password_changed(account, Role::Operator),
        SecurityEvent::staff_password_set(account, id(2)),
        SecurityEvent::sign_in_failed(FINGERPRINT, Some(account)),
        SecurityEvent::sign_in_throttled(FINGERPRINT, None),
    ] {
        assert_eq!(event.before, None, "{:?}", event.kind);
        assert_eq!(event.after, None, "{:?}", event.kind);
    }
}

#[test]
fn failed_and_throttled_sign_ins_name_the_fingerprint_and_the_account_if_any() {
    let known = SecurityEvent::sign_in_failed(FINGERPRINT, Some(id(7)));
    assert_eq!(known.kind, SecurityEventKind::SignInFailed);
    assert_eq!(known.actor.as_deref(), Some(FINGERPRINT));
    assert_eq!(known.subject, Some(id(7).to_string()));
    assert_eq!(known.actor_role, None);

    let unknown = SecurityEvent::sign_in_throttled(FINGERPRINT, None);
    assert_eq!(unknown.kind, SecurityEventKind::SignInThrottled);
    assert_eq!(unknown.actor.as_deref(), Some(FINGERPRINT));
    assert_eq!(unknown.subject, None);
}

#[test]
fn account_created_records_only_the_role() {
    let admin = id(1);
    let staff = id(2);
    let event = SecurityEvent::account_created(Some((admin, Role::Admin)), staff, Role::Operator);
    assert_eq!(event.kind, SecurityEventKind::AccountCreated);
    assert_eq!(event.actor, Some(admin.to_string()));
    assert_eq!(event.actor_role, Some(Role::Admin));
    assert_eq!(event.subject, Some(staff.to_string()));
    assert_eq!(event.before, None);
    assert_eq!(event.after, Some(json!({"role": "operator"})));
}

#[test]
fn the_system_can_create_the_first_administrator() {
    let event = SecurityEvent::account_created(None, id(9), Role::Admin);
    assert_eq!(event.actor, None);
    assert_eq!(event.actor_role, None);
    assert_eq!(event.after, Some(json!({"role": "admin"})));
}

#[test]
fn self_registration_is_the_new_account_acting_on_itself() {
    let me = id(5);
    let event = SecurityEvent::account_created(Some((me, Role::Passenger)), me, Role::Passenger);
    assert_eq!(event.actor, event.subject);
    assert_eq!(event.actor_role, Some(Role::Passenger));
}

#[test]
fn disable_and_revoke_record_the_state_before_and_after() {
    let admin = id(1);

    let disabled = SecurityEvent::account_disabled(admin, id(2));
    assert_eq!(disabled.before, Some(json!({"disabled": false})));
    assert_eq!(disabled.after, Some(json!({"disabled": true})));

    let device = SecurityEvent::device_disabled(admin, "bus-09");
    assert_eq!(device.subject.as_deref(), Some("bus-09"));
    assert_eq!(device.before, Some(json!({"disabled": false})));
    assert_eq!(device.after, Some(json!({"disabled": true})));

    let revoked = SecurityEvent::device_key_revoked(admin, id(3));
    assert_eq!(revoked.subject, Some(id(3).to_string()));
    assert_eq!(revoked.before, Some(json!({"revoked": false})));
    assert_eq!(revoked.after, Some(json!({"revoked": true})));
}

#[test]
fn device_events_record_the_documented_values_and_never_a_key() {
    let admin = id(1);

    let registered = SecurityEvent::device_registered(admin, "bus-09", DeviceType::Bus, "Bus 09");
    assert_eq!(registered.subject.as_deref(), Some("bus-09"));
    assert_eq!(registered.before, None);
    assert_eq!(
        registered.after,
        Some(json!({"device_type": "bus", "name": "Bus 09"}))
    );

    let issued = SecurityEvent::device_key_issued(admin, "bus-09", id(4), "mk_AbCdEf");
    assert_eq!(issued.subject, Some(id(4).to_string()));
    assert_eq!(
        issued.after,
        Some(json!({"device_id": "bus-09", "key_hint": "mk_AbCdEf"}))
    );
}

#[test]
fn staff_actors_carry_their_role_so_the_address_rule_can_apply() {
    for event in [
        SecurityEvent::staff_password_set(id(1), id(2)),
        SecurityEvent::account_disabled(id(1), id(2)),
        SecurityEvent::device_disabled(id(1), "bus-01"),
        SecurityEvent::device_key_revoked(id(1), id(2)),
    ] {
        assert_eq!(event.actor_role, Some(Role::Admin), "{:?}", event.kind);
    }
}

#[test]
fn an_address_is_kept_only_for_operators_and_administrators() {
    let operator = SecurityEvent::sign_in(id(1), Role::Operator).with_address("203.0.113.7");
    assert_eq!(operator.address.as_deref(), Some("203.0.113.7"));

    let admin = SecurityEvent::account_disabled(id(1), id(2)).with_address("  203.0.113.8 ");
    assert_eq!(admin.address.as_deref(), Some("203.0.113.8"));

    let passenger = SecurityEvent::sign_in(id(3), Role::Passenger).with_address("203.0.113.9");
    assert_eq!(passenger.address, None);

    let failed = SecurityEvent::sign_in_failed(FINGERPRINT, None).with_address("203.0.113.9");
    assert_eq!(failed.address, None);

    let throttled = SecurityEvent::sign_in_throttled(FINGERPRINT, None).with_address("203.0.113.9");
    assert_eq!(throttled.address, None);

    let system =
        SecurityEvent::account_created(None, id(9), Role::Admin).with_address("203.0.113.9");
    assert_eq!(system.address, None);
}

#[test]
fn unusable_addresses_are_dropped() {
    let too_long = "1".repeat(MAX_EVENT_ADDRESS_LENGTH + 1);
    let longest = "1".repeat(MAX_EVENT_ADDRESS_LENGTH);
    for address in ["unknown", "", "   ", too_long.as_str()] {
        let event = SecurityEvent::sign_in(id(1), Role::Admin).with_address(address);
        assert_eq!(event.address, None, "{address:?}");
    }
    let kept = SecurityEvent::sign_in(id(1), Role::Admin).with_address(&longest);
    assert_eq!(kept.address.as_deref(), Some(longest.as_str()));
}

#[test]
fn an_event_round_trips_with_all_new_fields() {
    let event = SecurityEvent::account_disabled(id(1), id(2)).with_address("203.0.113.7");
    let back: SecurityEvent =
        serde_json::from_value(serde_json::to_value(&event).unwrap()).unwrap();
    assert_eq!(back, event);
    let value = serde_json::to_value(&event).unwrap();
    assert_eq!(value["actor_role"], json!("admin"));
    assert_eq!(value["address"], json!("203.0.113.7"));
}

#[test]
fn disruption_audit_values_stay_under_the_4096_byte_cap_at_their_largest() {
    use contracts::auth::DisruptionValues;
    use contracts::core_events::{DisruptionKind, DisruptionScope, DisruptionStatus};
    use contracts::disruptions::{MAX_DESCRIPTION_CHARS, MAX_SCOPE_ID_CHARS, MAX_SCOPES};
    // The largest values the validation allows: 20 scopes with 64-character ids and 500
    // four-byte characters of description.
    let values = DisruptionValues {
        kind: DisruptionKind::Cancellation,
        status: DisruptionStatus::Dismissed,
        scopes: (0..MAX_SCOPES)
            .map(|n| DisruptionScope::Trip(format!("{n:0>width$}", width = MAX_SCOPE_ID_CHARS)))
            .collect(),
        starts_at: "2026-12-01T08:00:00Z".parse().unwrap(),
        ends_at: Some("2026-12-01T20:00:00Z".parse().unwrap()),
        description: "\u{1F68C}".repeat(MAX_DESCRIPTION_CHARS),
    };
    let event = SecurityEvent::disruption_edited(id(1), Role::Operator, id(2), &values, &values);
    for value in [event.before.unwrap(), event.after.unwrap()] {
        let bytes = value.to_string().len();
        assert!(bytes <= 4096, "{bytes} bytes");
    }
}

#[test]
fn staff_audit_events_name_the_account_its_role_and_the_subject() {
    use contracts::auth::{NetworkEditSummary, NetworkItemKind};
    let summary = NetworkEditSummary {
        item_kind: NetworkItemKind::Stop,
        edit_id: 9,
        fields: vec!["name".into()],
        sha256: "00".repeat(32),
    };
    let event = SecurityEvent::network_item_edited(id(1), Role::Operator, "stop-new", &summary);
    assert_eq!(event.kind, SecurityEventKind::NetworkItemEdited);
    assert_eq!(event.actor.as_deref(), Some(id(1).to_string().as_str()));
    assert_eq!(event.actor_role, Some(Role::Operator));
    assert_eq!(event.subject.as_deref(), Some("stop-new"));
    assert_eq!(event.before, None);
    assert_eq!(event.after.unwrap()["item_kind"], json!("stop"));
}

// Feature 012 (T005): `bus_capacity_changed`, copied from the 013 table row added by 012.

/// The `audit_log.kind` CHECK, `^[a-z][a-z_]{2,63}$`, without a regex crate.
fn matches_the_kind_pattern(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && (3..=64).contains(&name.len())
        && chars.all(|c| c.is_ascii_lowercase() || c == '_')
}

#[test]
fn a_capacity_change_names_the_bus_and_records_both_values() {
    let event = SecurityEvent::bus_capacity_changed(id(1), "bus-07", (136, 54), (100, 40));
    assert_eq!(event.kind, SecurityEventKind::BusCapacityChanged);
    assert_eq!(event.actor, Some(id(1).to_string()));
    assert_eq!(event.actor_role, Some(Role::Admin));
    assert_eq!(event.subject.as_deref(), Some("bus-07"));
    assert_eq!(event.before, Some(json!({"capacity": 136, "seated": 54})));
    assert_eq!(event.after, Some(json!({"capacity": 100, "seated": 40})));
    let name = serde_json::to_value(event.kind).unwrap();
    assert_eq!(name, json!("bus_capacity_changed"));
    assert!(matches_the_kind_pattern(name.as_str().unwrap()));
    // The helper itself refuses what the CHECK refuses.
    for bad in ["Bus_capacity", "bu", "bus-capacity", "_bus"] {
        assert!(!matches_the_kind_pattern(bad), "{bad}");
    }
}
