//! Contract tests for the purchase DTOs (TP-003, TP-013, TP-015). The expected JSON is copied
//! from `specs/006-ticket-purchase/contracts/http-api.md`, not derived from the code under
//! test.

use chrono::{TimeZone, Utc};
use contracts::{
    Event,
    api::{
        FailureReason, IDEMPOTENCY_CONFLICT, IDEMPOTENCY_KEY_HEADER, OrderRequest, OrderResponse,
        OrderState, TicketResponse, TicketTypeResponse,
    },
    core_events::TicketIssued,
};
use serde_json::json;
use uuid::Uuid;

fn id(text: &str) -> Uuid {
    Uuid::parse_str(text).unwrap()
}

#[test]
fn constants_match_the_document() {
    assert_eq!(IDEMPOTENCY_KEY_HEADER, "idempotency-key");
    assert_eq!(IDEMPOTENCY_CONFLICT, "idempotency_conflict");
}

#[test]
fn states_and_reasons_serialize_in_snake_case() {
    for (state, name) in [
        (OrderState::Pending, "pending"),
        (OrderState::Paid, "paid"),
        (OrderState::Issued, "issued"),
        (OrderState::Failed, "failed"),
    ] {
        assert_eq!(serde_json::to_value(state).unwrap(), json!(name));
        assert_eq!(
            serde_json::from_value::<OrderState>(json!(name)).unwrap(),
            state
        );
    }
    for (reason, name) in [
        (FailureReason::CardDeclined, "card_declined"),
        (FailureReason::PaymentNotRecorded, "payment_not_recorded"),
    ] {
        assert_eq!(serde_json::to_value(reason).unwrap(), json!(name));
    }
    assert!(serde_json::from_value::<OrderState>(json!("ISSUED")).is_err());
    assert!(serde_json::from_value::<FailureReason>(json!("payment_unavailable")).is_err());
}

#[test]
fn an_issued_order_has_the_documented_shape_and_round_trips() {
    let expected = json!({
        "order_id": "123e4567-e89b-12d3-a456-426614174000",
        "state": "issued",
        "ticket_type_id": "single-ride",
        "amount_cents": 150,
        "currency": "EUR",
        "ticket_id": "9f8e7d6c-5b4a-4c3d-8e2f-1a0b9c8d7e6f",
        "failure_reason": null,
        "created_at": "2026-11-09T10:00:00Z",
        "updated_at": "2026-11-09T10:00:01Z"
    });
    let order = OrderResponse {
        order_id: id("123e4567-e89b-12d3-a456-426614174000"),
        state: OrderState::Issued,
        ticket_type_id: "single-ride".into(),
        amount_cents: 150,
        currency: "EUR".into(),
        ticket_id: Some(id("9f8e7d6c-5b4a-4c3d-8e2f-1a0b9c8d7e6f")),
        failure_reason: None,
        created_at: Utc.with_ymd_and_hms(2026, 11, 9, 10, 0, 0).unwrap(),
        updated_at: Utc.with_ymd_and_hms(2026, 11, 9, 10, 0, 1).unwrap(),
    };
    assert_eq!(serde_json::to_value(&order).unwrap(), expected);
    assert_eq!(
        serde_json::from_value::<OrderResponse>(expected).unwrap(),
        order
    );
}

#[test]
fn ticket_id_and_failure_reason_serialize_as_null_when_absent() {
    let order = OrderResponse {
        order_id: Uuid::nil(),
        state: OrderState::Pending,
        ticket_type_id: "single-ride".into(),
        amount_cents: 150,
        currency: "EUR".into(),
        ticket_id: None,
        failure_reason: None,
        created_at: Utc.with_ymd_and_hms(2026, 11, 9, 10, 0, 0).unwrap(),
        updated_at: Utc.with_ymd_and_hms(2026, 11, 9, 10, 0, 0).unwrap(),
    };
    let value = serde_json::to_value(order).unwrap();
    assert_eq!(value["ticket_id"], json!(null));
    assert_eq!(value["failure_reason"], json!(null));
}

#[test]
fn a_client_cannot_send_a_price_or_any_unknown_field() {
    let ok = json!({ "ticket_type_id": "single-ride", "card_number": "4242424242424242" });
    assert!(serde_json::from_value::<OrderRequest>(ok.clone()).is_ok());
    for extra in ["amount_cents", "price_cents", "currency", "state"] {
        let mut body = ok.clone();
        body[extra] = json!(1);
        assert!(
            serde_json::from_value::<OrderRequest>(body).is_err(),
            "{extra} must be rejected"
        );
    }
    assert!(serde_json::from_value::<OrderRequest>(json!({ "ticket_type_id": "x" })).is_err());
}

#[test]
fn the_debug_output_of_a_request_hides_the_card_number() {
    let request = OrderRequest {
        ticket_type_id: "single-ride".into(),
        card_number: "4242424242424242".into(),
    };
    let text = format!("{request:?}");
    assert!(!text.contains("4242"), "{text}");
    assert!(text.contains("single-ride"));
}

#[test]
fn ticket_and_ticket_type_shapes_match_the_document() {
    let ticket = TicketResponse {
        ticket_id: id("9f8e7d6c-5b4a-4c3d-8e2f-1a0b9c8d7e6f"),
        order_id: id("123e4567-e89b-12d3-a456-426614174000"),
        ticket_type_id: "single-ride".into(),
        issued_at: Utc.with_ymd_and_hms(2026, 11, 9, 10, 0, 1).unwrap(),
        valid_until: None,
        renewal: None,
    };
    assert_eq!(
        serde_json::to_value(ticket).unwrap(),
        json!({
            "ticket_id": "9f8e7d6c-5b4a-4c3d-8e2f-1a0b9c8d7e6f",
            "order_id": "123e4567-e89b-12d3-a456-426614174000",
            "ticket_type_id": "single-ride",
            "issued_at": "2026-11-09T10:00:01Z"
        })
    );
    let kind = TicketTypeResponse {
        id: "single-ride".into(),
        name: "Single ride".into(),
        price_cents: 150,
        currency: "EUR".into(),
        kind: contracts::api::TicketKind::SingleRide,
    };
    assert_eq!(
        serde_json::to_value(kind).unwrap(),
        json!({
            "id": "single-ride", "name": "Single ride", "price_cents": 150,
            "currency": "EUR", "kind": "single_ride"
        })
    );
}

#[test]
fn the_ticket_issued_event_is_unchanged() {
    let event = TicketIssued {
        ticket_id: id("9f8e7d6c-5b4a-4c3d-8e2f-1a0b9c8d7e6f"),
        account_id: id("123e4567-e89b-12d3-a456-426614174000"),
        ticket_type: "single-ride".into(),
    };
    assert_eq!(event.subject(), "core.v1.ticket.issued");
    assert_eq!(TicketIssued::TYPE, "core.ticket_issued");
    assert_eq!(TicketIssued::VERSION, 1);
    assert_eq!(
        serde_json::to_value(event).unwrap(),
        json!({
            "ticket_id": "9f8e7d6c-5b4a-4c3d-8e2f-1a0b9c8d7e6f",
            "account_id": "123e4567-e89b-12d3-a456-426614174000",
            "ticket_type": "single-ride"
        })
    );
}
