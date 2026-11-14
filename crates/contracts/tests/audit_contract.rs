//! Contract tests for the audit log read API v1 (AUD-007, AUD-009). The JSON below is copied
//! from `specs/013-audit-and-history/contracts/audit-api.md`, not derived from the code under
//! test.

use contracts::{
    audit::{
        AUDIT_FILTER_MAX_LENGTH, AUDIT_PAGE_DEFAULT_LIMIT, AUDIT_PAGE_MAX_LIMIT, AuditEntryItem,
        AuditPage,
    },
    auth::{Role, SecurityEventKind},
};
use serde_json::json;

fn documented_item() -> serde_json::Value {
    json!({
        "id": 1042,
        "occurred_at": "2026-11-12T09:31:07Z",
        "occurred_at_local": "2026-11-12T09:31:07+00:00",
        "kind": "account_disabled",
        "actor": {
            "kind": "account",
            "id": "6f0c1a52-27c1-4d5b-9a8e-0b6a0e7b5f11",
            "role": "admin",
            "label": "admin@metro.test"
        },
        "subject": {
            "kind": "account",
            "id": "b1f3c7de-0a52-4f6e-8d11-5c2e4a9b7701",
            "label": "operator@metro.test"
        },
        "before": { "disabled": false },
        "after": { "disabled": true },
        "address": "203.0.113.7"
    })
}

#[test]
fn the_documented_page_round_trips() {
    let page = json!({ "items": [documented_item()], "next_cursor": "MTA0MQ" });
    let parsed: AuditPage = serde_json::from_value(page.clone()).unwrap();
    assert_eq!(parsed.next_cursor.as_deref(), Some("MTA0MQ"));
    let item = &parsed.items[0];
    assert_eq!(item.id, 1042);
    assert_eq!(item.kind, SecurityEventKind::AccountDisabled);
    assert_eq!(item.actor.role, Some(Role::Admin));
    assert_eq!(item.actor.label.as_deref(), Some("admin@metro.test"));
    assert_eq!(item.subject.as_ref().unwrap().kind, "account");
    assert_eq!(item.address.as_deref(), Some("203.0.113.7"));
    assert_eq!(serde_json::to_value(&parsed).unwrap(), page);
}

#[test]
fn next_cursor_is_omitted_on_the_last_page() {
    let parsed: AuditPage = serde_json::from_value(json!({ "items": [] })).unwrap();
    assert_eq!(parsed.next_cursor, None);
    let value = serde_json::to_value(&parsed).unwrap();
    assert!(!value.as_object().unwrap().contains_key("next_cursor"));
}

#[test]
fn absent_optional_parts_are_omitted() {
    let minimal = json!({
        "id": 7,
        "occurred_at": "2026-07-01T10:00:00Z",
        "occurred_at_local": "2026-07-01T11:00:00+01:00",
        "kind": "sign_in_failed",
        "actor": { "kind": "email_fingerprint", "id": "email#0123456789abcdef0123456789abcdef" }
    });
    let item: AuditEntryItem = serde_json::from_value(minimal.clone()).unwrap();
    assert_eq!(item.subject, None);
    assert_eq!(item.before, None);
    assert_eq!(item.after, None);
    assert_eq!(item.address, None);
    assert_eq!(item.actor.label, None);
    assert_eq!(serde_json::to_value(&item).unwrap(), minimal);
}

#[test]
fn a_system_actor_has_no_id() {
    let item: AuditEntryItem = serde_json::from_value(json!({
        "id": 1,
        "occurred_at": "2026-11-12T09:31:07Z",
        "occurred_at_local": "2026-11-12T09:31:07+00:00",
        "kind": "account_created",
        "actor": { "kind": "system" },
        "subject": { "kind": "account", "id": "b1f3c7de-0a52-4f6e-8d11-5c2e4a9b7701" },
        "after": { "role": "admin" }
    }))
    .unwrap();
    assert_eq!(item.actor.kind, "system");
    assert_eq!(item.actor.id, None);
}

#[test]
fn an_unknown_kind_is_rejected() {
    let mut item = documented_item();
    item["kind"] = json!("made_up");
    assert!(serde_json::from_value::<AuditEntryItem>(item).is_err());
}

#[test]
fn paging_constants_match_the_document() {
    assert_eq!(AUDIT_PAGE_DEFAULT_LIMIT, 50);
    assert_eq!(AUDIT_PAGE_MAX_LIMIT, 200);
    assert_eq!(AUDIT_FILTER_MAX_LENGTH, 64);
}
