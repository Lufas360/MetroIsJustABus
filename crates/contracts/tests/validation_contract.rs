//! Contract tests for the ticket QR and validation API v1 and the `TicketValidated` event
//! (QRV-001 to 014). The JSON below is copied from
//! `specs/007-qr-validation/contracts/validation-api.md` and `validation-events.md`, not derived
//! from the code under test. Each test reads an example the way a client would, so a renamed or
//! dropped field fails here before a client sees it (constitution III, consumer side).

use contracts::{
    Envelope, Event,
    api::IDEMPOTENCY_KEY_HEADER,
    core_events::TicketValidated,
    validation::{
        AcceptedKind, JourneyKind, Outcome, QrResponse, RESCAN_SECONDS, RejectionReason,
        STATS_MAX_DAYS, TOKEN_MAX_BYTES, TOKEN_VERSION, VALIDATION_PAGE_DEFAULT_LIMIT,
        VALIDATION_PAGE_MAX_LIMIT, VALIDATOR_NOT_LINKED, VALIDITY_MINUTES, ValidationKind,
        ValidationPage, ValidationRequest, ValidationResponse, ValidationStats,
    },
};
use serde_json::{Value, json};

fn qr_example() -> Value {
    json!({
        "ticket_id": "0b6f6a52-27c1-4d5b-9a8e-0b6a0e7b5f11",
        "token": "v1.0b6f6a52-27c1-4d5b-9a8e-0b6a0e7b5f11.1794820800.q3sZ5m0jX1n0e8QyD9x3kqk0hY0b2mW4c9Zp3tVfR7A",
        "issued_at": "2026-11-16T09:20:00Z"
    })
}

fn request_example() -> Value {
    json!({
        "token": "v1.0b6f6a52-27c1-4d5b-9a8e-0b6a0e7b5f11.1794820800.q3sZ5m0jX1n0e8QyD9x3kqk0hY0b2mW4c9Zp3tVfR7A"
    })
}

fn accepted_example() -> Value {
    json!({
        "result": "accepted",
        "kind": "first",
        "validation_id": 2210,
        "ticket_id": "0b6f6a52-27c1-4d5b-9a8e-0b6a0e7b5f11",
        "validated_at": "2026-11-16T10:02:11Z",
        "valid_until": "2026-11-16T11:02:11Z",
        "bus_id": "bus-01"
    })
}

fn rejected_example() -> Value {
    json!({
        "result": "rejected",
        "reason": "expired",
        "ticket_id": "0b6f6a52-27c1-4d5b-9a8e-0b6a0e7b5f11",
        "validation_id": 2211
    })
}

fn page_example() -> Value {
    json!({
        "items": [{
            "id": 2211,
            "occurred_at": "2026-11-16T11:03:40Z",
            "occurred_at_local": "2026-11-16T11:03:40+00:00",
            "kind": "rejected",
            "outcome": "rejected",
            "reason": "expired",
            "ticket_id": "0b6f6a52-27c1-4d5b-9a8e-0b6a0e7b5f11",
            "validator_id": "validator-01",
            "bus_id": "bus-01"
        }],
        "next_cursor": "MjIxMA"
    })
}

fn stats_example() -> Value {
    json!({
        "from": "2026-11-16T00:00:00Z",
        "to": "2026-11-17T00:00:00Z",
        "journeys": 412,
        "first": 380,
        "transfer": 32,
        "rescan": 57,
        "rejected": { "expired": 11, "used": 0, "invalid": 3, "unknown": 1 }
    })
}

fn event_example() -> Value {
    json!({
        "validation_id": 2210,
        "ticket_id": "0b6f6a52-27c1-4d5b-9a8e-0b6a0e7b5f11",
        "kind": "first",
        "bus_id": "bus-01",
        "validated_at": "2026-11-16T10:02:11Z",
        "valid_until": "2026-11-16T11:02:11Z"
    })
}

/// Parses `example`, writes it back, and requires the same JSON: a field the type does not
/// know would be dropped and make this fail.
fn round_trips<T: serde::Serialize + serde::de::DeserializeOwned>(example: Value) -> T {
    let parsed: T = serde_json::from_value(example.clone()).expect("the example parses");
    assert_eq!(serde_json::to_value(&parsed).unwrap(), example);
    parsed
}

/// A client needs every key of the example that is not optional: dropping any one must fail.
fn dropping_a_required_key_fails<T: serde::de::DeserializeOwned>(
    example: Value,
    optional: &[&str],
) {
    for key in example.as_object().unwrap().keys() {
        if optional.contains(&key.as_str()) {
            continue;
        }
        let mut without = example.clone();
        without.as_object_mut().unwrap().remove(key);
        assert!(
            serde_json::from_value::<T>(without).is_err(),
            "dropping `{key}` should make the example unreadable"
        );
    }
}

#[test]
fn the_documented_qr_response_round_trips() {
    let parsed: QrResponse = round_trips(qr_example());
    assert!(parsed.token.starts_with(&format!("{TOKEN_VERSION}.")));
    let issued_seconds: i64 = parsed.token.split('.').nth(2).unwrap().parse().unwrap();
    assert_eq!(
        issued_seconds,
        parsed.issued_at.timestamp(),
        "the token's issue time and `issued_at` must be the same instant"
    );
    dropping_a_required_key_fails::<QrResponse>(qr_example(), &[]);
}

#[test]
fn the_documented_request_round_trips() {
    let parsed: ValidationRequest = round_trips(request_example());
    assert!(parsed.token.len() <= TOKEN_MAX_BYTES);
    dropping_a_required_key_fails::<ValidationRequest>(request_example(), &[]);
}

#[test]
fn an_accepted_answer_round_trips_and_needs_its_fields() {
    let parsed: ValidationResponse = round_trips(accepted_example());
    match parsed {
        ValidationResponse::Accepted {
            kind,
            validation_id,
            bus_id,
            ..
        } => {
            assert_eq!(kind, AcceptedKind::First);
            assert_eq!(validation_id, 2210);
            assert_eq!(bus_id, "bus-01");
        }
        other => panic!("expected accepted, got {other:?}"),
    }
    // `result` selects the variant, so it is checked by its own test below.
    dropping_a_required_key_fails::<ValidationResponse>(accepted_example(), &["result"]);
}

#[test]
fn a_rejected_answer_round_trips_and_needs_its_fields() {
    let parsed: ValidationResponse = round_trips(rejected_example());
    match parsed {
        ValidationResponse::Rejected {
            reason,
            ticket_id,
            validation_id,
        } => {
            assert_eq!(reason, RejectionReason::Expired);
            assert!(ticket_id.is_some());
            assert_eq!(validation_id, 2211);
        }
        other => panic!("expected rejected, got {other:?}"),
    }
    dropping_a_required_key_fails::<ValidationResponse>(
        rejected_example(),
        &["result", "ticket_id"],
    );
}

#[test]
fn a_missing_or_unknown_result_is_not_an_answer() {
    let mut no_result = accepted_example();
    no_result.as_object_mut().unwrap().remove("result");
    assert!(serde_json::from_value::<ValidationResponse>(no_result).is_err());
    let mut unknown = accepted_example();
    unknown["result"] = json!("maybe");
    assert!(serde_json::from_value::<ValidationResponse>(unknown).is_err());
}

#[test]
fn ticket_id_is_absent_for_invalid_and_unknown() {
    for reason in ["invalid", "unknown"] {
        let example = json!({ "result": "rejected", "reason": reason, "validation_id": 7 });
        let parsed: ValidationResponse = round_trips(example.clone());
        let ValidationResponse::Rejected { ticket_id, .. } = parsed else {
            panic!("expected rejected");
        };
        assert!(ticket_id.is_none());
        assert!(
            serde_json::to_value(&parsed)
                .unwrap()
                .get("ticket_id")
                .is_none(),
            "an absent ticket id is omitted, not null"
        );
    }
}

#[test]
fn every_accepted_kind_and_rejection_reason_has_its_documented_name() {
    for (kind, name) in [
        (AcceptedKind::First, "first"),
        (AcceptedKind::Transfer, "transfer"),
        (AcceptedKind::Rescan, "rescan"),
    ] {
        assert_eq!(serde_json::to_value(kind).unwrap(), json!(name));
    }
    for (reason, name) in [
        (RejectionReason::Expired, "expired"),
        (RejectionReason::Used, "used"),
        (RejectionReason::Invalid, "invalid"),
        (RejectionReason::Unknown, "unknown"),
    ] {
        assert_eq!(serde_json::to_value(reason).unwrap(), json!(name));
    }
    for (kind, name) in [
        (ValidationKind::First, "first"),
        (ValidationKind::Transfer, "transfer"),
        (ValidationKind::Rescan, "rescan"),
        (ValidationKind::Rejected, "rejected"),
    ] {
        assert_eq!(serde_json::to_value(kind).unwrap(), json!(name));
    }
    assert_eq!(
        serde_json::to_value(Outcome::Accepted).unwrap(),
        json!("accepted")
    );
    assert_eq!(
        serde_json::to_value(Outcome::Rejected).unwrap(),
        json!("rejected")
    );
}

#[test]
fn the_documented_staff_page_round_trips() {
    let parsed: ValidationPage = round_trips(page_example());
    assert_eq!(parsed.items.len(), 1);
    assert_eq!(parsed.items[0].kind, ValidationKind::Rejected);
    assert_eq!(parsed.items[0].reason, Some(RejectionReason::Expired));
    assert_eq!(parsed.items[0].of_validation_id, None);
    dropping_a_required_key_fails::<ValidationPage>(page_example(), &["next_cursor"]);
}

#[test]
fn next_cursor_is_omitted_on_the_last_page_and_a_rescan_names_what_it_repeats() {
    let mut page = page_example();
    page.as_object_mut().unwrap().remove("next_cursor");
    page["items"][0] = json!({
        "id": 2300,
        "occurred_at": "2026-11-16T11:05:00Z",
        "occurred_at_local": "2026-11-16T11:05:00+00:00",
        "kind": "rescan",
        "outcome": "accepted",
        "ticket_id": "0b6f6a52-27c1-4d5b-9a8e-0b6a0e7b5f11",
        "validator_id": "validator-01",
        "bus_id": "bus-01",
        "of_validation_id": 2210
    });
    let parsed: ValidationPage = round_trips(page);
    assert!(parsed.next_cursor.is_none());
    assert_eq!(parsed.items[0].of_validation_id, Some(2210));
    assert_eq!(parsed.items[0].reason, None);
}

#[test]
fn the_documented_stats_round_trip_and_count_journeys_as_first_plus_transfer() {
    let parsed: ValidationStats = round_trips(stats_example());
    assert_eq!(parsed.journeys, parsed.first + parsed.transfer);
    assert_eq!(parsed.rejected.expired, 11);
    dropping_a_required_key_fails::<ValidationStats>(stats_example(), &[]);
}

#[test]
fn the_documented_event_round_trips_inside_an_envelope_with_its_subject() {
    let parsed: TicketValidated = round_trips(event_example());
    assert_eq!(parsed.kind, JourneyKind::First);
    assert_eq!(parsed.subject(), "core.v1.ticket.validated");
    assert_eq!(TicketValidated::TYPE, "core.ticket_validated");
    assert_eq!(TicketValidated::VERSION, 1);
    dropping_a_required_key_fails::<TicketValidated>(event_example(), &[]);

    let envelope = Envelope {
        event_id: uuid::Uuid::nil(),
        event_type: TicketValidated::TYPE.into(),
        schema_version: TicketValidated::VERSION,
        occurred_at: "2026-11-16T10:02:11Z".parse().unwrap(),
        data: parsed.clone(),
    };
    let back: Envelope<TicketValidated> =
        serde_json::from_value(serde_json::to_value(&envelope).unwrap()).unwrap();
    assert_eq!(back, envelope);
}

#[test]
fn the_event_kind_is_limited_to_first_and_transfer() {
    for kind in ["first", "transfer"] {
        let mut example = event_example();
        example["kind"] = json!(kind);
        assert!(serde_json::from_value::<TicketValidated>(example).is_ok());
    }
    for kind in ["rescan", "rejected", "other"] {
        let mut example = event_example();
        example["kind"] = json!(kind);
        assert!(
            serde_json::from_value::<TicketValidated>(example).is_err(),
            "{kind} is not a journey"
        );
    }
}

#[test]
fn the_event_carries_no_account_id_and_no_token() {
    let parsed: TicketValidated = serde_json::from_value(event_example()).unwrap();
    let text = serde_json::to_string(&parsed).unwrap();
    for forbidden in ["account", "token", "email"] {
        assert!(
            !text.contains(forbidden),
            "the event must not carry `{forbidden}`"
        );
    }
}

#[test]
fn the_documented_limits_and_names_have_their_values() {
    assert_eq!(TOKEN_VERSION, "v1");
    assert_eq!(TOKEN_MAX_BYTES, 256);
    assert_eq!(VALIDATION_PAGE_DEFAULT_LIMIT, 50);
    assert_eq!(VALIDATION_PAGE_MAX_LIMIT, 200);
    assert_eq!(VALIDATOR_NOT_LINKED, "validator_not_linked");
    assert_eq!(VALIDITY_MINUTES, 60);
    assert_eq!(RESCAN_SECONDS, 120);
    assert_eq!(STATS_MAX_DAYS, 31);
    assert_eq!(IDEMPOTENCY_KEY_HEADER, "idempotency-key");
}
