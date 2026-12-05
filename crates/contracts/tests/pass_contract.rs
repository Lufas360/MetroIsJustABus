//! Contract tests for the pass DTOs and the renewal event (PAS-001, PAS-009, PAS-011). The
//! expected JSON is copied from `specs/011-passes-renewal/contracts/pass-api.md` and
//! `pass-events.md`, not derived from the code under test.

use chrono::{TimeZone, Utc};
use contracts::{
    Envelope, Event,
    api::{
        RenewalFailure, RenewalStatus, RenewalView, TicketKind, TicketResponse, TicketTypeResponse,
    },
    core_events::{PassRenewal, RenewalOutcome, pass_event_id},
};
use serde_json::json;
use uuid::Uuid;

fn id(text: &str) -> Uuid {
    Uuid::parse_str(text).unwrap()
}

#[test]
fn ticket_types_carry_their_kind() {
    for (kind, name) in [
        (TicketKind::SingleRide, "single_ride"),
        (TicketKind::PassDays, "pass_days"),
        (TicketKind::PassMonthly, "pass_monthly"),
    ] {
        assert_eq!(serde_json::to_value(kind).unwrap(), json!(name));
    }
    let monthly = TicketTypeResponse {
        id: "monthly-pass".into(),
        name: "Monthly pass".into(),
        price_cents: 3000,
        currency: "EUR".into(),
        kind: TicketKind::PassMonthly,
    };
    assert_eq!(
        serde_json::to_value(monthly).unwrap(),
        json!({
            "id": "monthly-pass", "name": "Monthly pass", "price_cents": 3000,
            "currency": "EUR", "kind": "pass_monthly"
        })
    );
}

#[test]
fn a_006_ticket_type_payload_without_kind_still_parses() {
    let old = json!({ "id": "single-ride", "name": "Single ride", "price_cents": 150, "currency": "EUR" });
    let parsed: TicketTypeResponse = serde_json::from_value(old).unwrap();
    assert_eq!(parsed.kind, TicketKind::SingleRide);
}

#[test]
fn a_monthly_pass_ticket_matches_the_document() {
    let ticket = TicketResponse {
        ticket_id: id("9f8e7d6c-5b4a-4c3d-8e2f-1a0b9c8d7e6f"),
        order_id: id("123e4567-e89b-12d3-a456-426614174000"),
        ticket_type_id: "monthly-pass".into(),
        issued_at: Utc.with_ymd_and_hms(2026, 12, 5, 10, 0, 0).unwrap(),
        valid_until: Some(Utc.with_ymd_and_hms(2027, 1, 5, 10, 0, 0).unwrap()),
        renewal: Some(RenewalView {
            enabled: true,
            status: RenewalStatus::Active,
            attempt: 0,
            next_attempt_at: Some(Utc.with_ymd_and_hms(2027, 1, 5, 10, 0, 0).unwrap()),
            grace_ends_at: None,
            last_failure: None,
        }),
    };
    assert_eq!(
        serde_json::to_value(ticket).unwrap(),
        json!({
            "ticket_id": "9f8e7d6c-5b4a-4c3d-8e2f-1a0b9c8d7e6f",
            "order_id": "123e4567-e89b-12d3-a456-426614174000",
            "ticket_type_id": "monthly-pass",
            "issued_at": "2026-12-05T10:00:00Z",
            "valid_until": "2027-01-05T10:00:00Z",
            "renewal": {
                "enabled": true,
                "status": "active",
                "attempt": 0,
                "next_attempt_at": "2027-01-05T10:00:00Z",
                "grace_ends_at": null
            }
        })
    );
}

#[test]
fn the_new_ticket_fields_are_omitted_for_a_single_ride_and_old_payloads_parse() {
    let ride = TicketResponse {
        ticket_id: id("9f8e7d6c-5b4a-4c3d-8e2f-1a0b9c8d7e6f"),
        order_id: id("123e4567-e89b-12d3-a456-426614174000"),
        ticket_type_id: "single-ride".into(),
        issued_at: Utc.with_ymd_and_hms(2026, 11, 9, 10, 0, 1).unwrap(),
        valid_until: None,
        renewal: None,
    };
    assert_eq!(
        serde_json::to_value(&ride).unwrap(),
        json!({
            "ticket_id": "9f8e7d6c-5b4a-4c3d-8e2f-1a0b9c8d7e6f",
            "order_id": "123e4567-e89b-12d3-a456-426614174000",
            "ticket_type_id": "single-ride",
            "issued_at": "2026-11-09T10:00:01Z"
        })
    );
    let old = serde_json::to_value(&ride).unwrap();
    let parsed: TicketResponse = serde_json::from_value(old).unwrap();
    assert_eq!(parsed, ride);
}

#[test]
fn renewal_statuses_serialize_in_snake_case() {
    for (status, name) in [
        (RenewalStatus::Active, "active"),
        (RenewalStatus::Grace, "grace"),
        (RenewalStatus::Expired, "expired"),
    ] {
        assert_eq!(serde_json::to_value(status).unwrap(), json!(name));
    }
}

#[test]
fn the_renewal_event_matches_the_document() {
    assert_eq!(PassRenewal::TYPE, "core.pass_renewal");
    assert_eq!(PassRenewal::VERSION, 1);
    let retry = PassRenewal {
        ticket_id: id("9f8e7d6c-5b4a-4c3d-8e2f-1a0b9c8d7e6f"),
        account_id: id("123e4567-e89b-12d3-a456-426614174000"),
        attempt: 1,
        outcome: RenewalOutcome::RetryScheduled,
        next_attempt_at: Some(Utc.with_ymd_and_hms(2027, 1, 6, 10, 0, 3).unwrap()),
    };
    assert_eq!(retry.subject(), "core.v1.pass.renewal");
    assert_eq!(
        serde_json::to_value(&retry).unwrap(),
        json!({
            "ticket_id": "9f8e7d6c-5b4a-4c3d-8e2f-1a0b9c8d7e6f",
            "account_id": "123e4567-e89b-12d3-a456-426614174000",
            "attempt": 1,
            "outcome": "retry_scheduled",
            "next_attempt_at": "2027-01-06T10:00:03Z"
        })
    );
}

#[test]
fn next_attempt_at_is_omitted_when_absent_and_an_old_payload_parses() {
    let renewed = PassRenewal {
        ticket_id: id("9f8e7d6c-5b4a-4c3d-8e2f-1a0b9c8d7e6f"),
        account_id: id("123e4567-e89b-12d3-a456-426614174000"),
        attempt: 2,
        outcome: RenewalOutcome::Renewed,
        next_attempt_at: None,
    };
    let value = serde_json::to_value(&renewed).unwrap();
    assert!(value.get("next_attempt_at").is_none(), "{value}");
    // The shape the contract crate had before this feature.
    let old = json!({
        "ticket_id": "9f8e7d6c-5b4a-4c3d-8e2f-1a0b9c8d7e6f",
        "account_id": "123e4567-e89b-12d3-a456-426614174000",
        "attempt": 2,
        "outcome": "renewed"
    });
    let parsed: PassRenewal = serde_json::from_value(old).unwrap();
    assert_eq!(parsed, renewed);
}

#[test]
fn the_event_id_is_stable_and_depends_on_every_input() {
    let ticket = id("9f8e7d6c-5b4a-4c3d-8e2f-1a0b9c8d7e6f");
    let base = pass_event_id(ticket, 2, 1, RenewalOutcome::RetryScheduled);
    assert_eq!(
        base,
        pass_event_id(ticket, 2, 1, RenewalOutcome::RetryScheduled)
    );
    assert_ne!(
        base,
        pass_event_id(
            id("123e4567-e89b-12d3-a456-426614174000"),
            2,
            1,
            RenewalOutcome::RetryScheduled
        )
    );
    assert_ne!(
        base,
        pass_event_id(ticket, 3, 1, RenewalOutcome::RetryScheduled)
    );
    assert_ne!(
        base,
        pass_event_id(ticket, 2, 2, RenewalOutcome::RetryScheduled)
    );
    assert_ne!(base, pass_event_id(ticket, 2, 1, RenewalOutcome::Renewed));
    assert_ne!(base, pass_event_id(ticket, 2, 1, RenewalOutcome::Expired));
    // The envelope keeps the id it is given (deduplication, FR-35).
    let event = PassRenewal {
        ticket_id: ticket,
        account_id: ticket,
        attempt: 1,
        outcome: RenewalOutcome::RetryScheduled,
        next_attempt_at: None,
    };
    assert_eq!(Envelope::with_id(base, event).event_id, base);
}

#[test]
fn a_failed_renewal_names_its_reason_and_omits_it_otherwise() {
    for (failure, name) in [
        (RenewalFailure::Declined, "declined"),
        (RenewalFailure::Unknown, "unknown"),
    ] {
        assert_eq!(serde_json::to_value(failure).unwrap(), json!(name));
    }
    let in_grace = RenewalView {
        enabled: true,
        status: RenewalStatus::Grace,
        attempt: 1,
        next_attempt_at: Some(Utc.with_ymd_and_hms(2026, 12, 6, 10, 0, 3).unwrap()),
        grace_ends_at: Some(Utc.with_ymd_and_hms(2026, 12, 8, 10, 0, 3).unwrap()),
        last_failure: Some(RenewalFailure::Declined),
    };
    let value = serde_json::to_value(&in_grace).unwrap();
    assert_eq!(value["last_failure"], "declined");
    // A 006-era client that knows nothing of the field still parses the view without it.
    let mut without = value.clone();
    without.as_object_mut().unwrap().remove("last_failure");
    let parsed: RenewalView = serde_json::from_value(without).unwrap();
    assert_eq!(parsed.last_failure, None);
}
