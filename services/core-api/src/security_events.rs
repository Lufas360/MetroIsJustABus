//! Security events (AUTH-019, AUD-012). Handlers record them through a
//! [`SecurityEventSink`] inside their own transaction. The sink `core-api` runs with is
//! `audit::PgAuditSink`, which stores each event in the audit log; [`LogSink`] only writes a
//! structured line and is kept for tests and for running without a database.

use contracts::auth::{SecurityEvent, SecurityEventKind};
use futures::future::BoxFuture;
use sqlx::PgConnection;

pub trait SecurityEventSink: Send + Sync + 'static {
    /// Records `event` using the caller's connection, so a persisting sink joins the
    /// caller's transaction. An error aborts that transaction.
    fn record<'a>(
        &'a self,
        conn: &'a mut PgConnection,
        event: SecurityEvent,
    ) -> BoxFuture<'a, Result<(), sqlx::Error>>;
}

/// Records an event built with one of the `SecurityEvent` constructors, inside the caller's
/// transaction (AUD-003): the entry commits or rolls back with the change it describes.
pub async fn emit_event(
    sink: &dyn SecurityEventSink,
    conn: &mut PgConnection,
    event: SecurityEvent,
) -> Result<(), sqlx::Error> {
    sink.record(conn, event).await
}

/// Writes one `tracing` line per event and stores nothing.
pub struct LogSink;

impl SecurityEventSink for LogSink {
    fn record<'a>(
        &'a self,
        _conn: &'a mut PgConnection,
        event: SecurityEvent,
    ) -> BoxFuture<'a, Result<(), sqlx::Error>> {
        Box::pin(async move {
            tracing::info!(target: "security", "{}", format_line(&event));
            Ok(())
        })
    }
}

pub fn kind_name(kind: SecurityEventKind) -> &'static str {
    match kind {
        SecurityEventKind::SignIn => "sign_in",
        SecurityEventKind::SignInFailed => "sign_in_failed",
        SecurityEventKind::SignInThrottled => "sign_in_throttled",
        SecurityEventKind::PasswordChanged => "password_changed",
        SecurityEventKind::AccountCreated => "account_created",
        SecurityEventKind::AccountDisabled => "account_disabled",
        SecurityEventKind::StaffPasswordSet => "staff_password_set",
        SecurityEventKind::DeviceRegistered => "device_registered",
        SecurityEventKind::DeviceDisabled => "device_disabled",
        SecurityEventKind::DeviceKeyIssued => "device_key_issued",
        SecurityEventKind::DeviceKeyRevoked => "device_key_revoked",
        SecurityEventKind::DisruptionCreated => "disruption_created",
        SecurityEventKind::DisruptionEdited => "disruption_edited",
        SecurityEventKind::DisruptionClosed => "disruption_closed",
        SecurityEventKind::DisruptionDismissed => "disruption_dismissed",
        SecurityEventKind::NetworkItemCreated => "network_item_created",
        SecurityEventKind::NetworkItemEdited => "network_item_edited",
        SecurityEventKind::NetworkItemRetired => "network_item_retired",
        SecurityEventKind::BusCapacityChanged => "bus_capacity_changed",
        SecurityEventKind::TicketTypeCreated => "ticket_type_created",
        SecurityEventKind::TicketTypeEdited => "ticket_type_edited",
        SecurityEventKind::TicketVoided => "ticket_voided",
    }
}

/// The log line for an event: the kind and the ids, plus a failed sign-in's keyed fingerprint
/// (`email#...`), which is not reversible. Anything that still looks like an email is withheld,
/// so a typed email cannot reach a log line even through a mistake at an emit site.
pub fn format_line(event: &SecurityEvent) -> String {
    format!(
        "security_event kind={} actor={} subject={}",
        kind_name(event.kind),
        printable(event.actor.as_deref()),
        printable(event.subject.as_deref()),
    )
}

fn printable(value: Option<&str>) -> &str {
    match value {
        None => "-",
        Some(text) if text.contains('@') => "withheld",
        Some(text) => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use contracts::auth::Role;
    use uuid::Uuid;

    const FINGERPRINT: &str = "email#0123456789abcdef0123456789abcdef";

    #[test]
    fn a_failed_sign_in_logs_the_fingerprint_and_nothing_typed() {
        let line = format_line(&SecurityEvent::sign_in_failed(FINGERPRINT, None));
        assert_eq!(
            line,
            format!("security_event kind=sign_in_failed actor={FINGERPRINT} subject=-")
        );
    }

    #[test]
    fn a_raw_email_in_an_event_is_withheld_from_the_line() {
        // `sign_in_failed` takes the fingerprint; this is the guard against a call site that
        // passes the email by mistake.
        let line = format_line(&SecurityEvent::sign_in_failed("Someone@Example.com", None));
        assert!(line.contains("actor=withheld"));
        assert!(!line.to_lowercase().contains("someone"));
        assert!(!line.contains("example.com"));
    }

    #[test]
    fn ids_are_logged_as_they_are() {
        let admin = Uuid::parse_str("6f0c1a52-27c1-4d5b-9a8e-0b6a0e7b5f11").unwrap();
        let line = format_line(&SecurityEvent::device_disabled(admin, "bus-01"));
        assert_eq!(
            line,
            "security_event kind=device_disabled actor=6f0c1a52-27c1-4d5b-9a8e-0b6a0e7b5f11 subject=bus-01"
        );
    }

    #[test]
    fn the_line_holds_only_the_kind_and_the_ids() {
        // Values and the network address are never part of the line. The kind name itself
        // may contain words such as "password", so compare the whole line.
        let account = Uuid::from_u128(1);
        let target = Uuid::from_u128(2);
        for event in [
            SecurityEvent::sign_in(account, Role::Admin).with_address("203.0.113.7"),
            SecurityEvent::password_changed(account, Role::Operator),
            SecurityEvent::staff_password_set(account, target),
            SecurityEvent::account_disabled(account, target).with_address("203.0.113.7"),
            SecurityEvent::device_key_issued(account, "bus-01", target, "mk_AbCdEf"),
        ] {
            let line = format_line(&event);
            let rest = line.split_once(' ').unwrap().1;
            let rest = rest.split_once(' ').unwrap().1;
            assert!(rest.starts_with("actor="), "{line}");
            assert!(!line.contains("203.0.113"), "{line}");
            assert!(!line.contains("mk_AbCdEf"), "{line}");
            assert!(!line.contains("disabled\":"), "{line}");
        }
    }

    #[test]
    fn every_kind_has_the_name_the_contract_serialises() {
        for kind in [
            SecurityEventKind::SignIn,
            SecurityEventKind::SignInFailed,
            SecurityEventKind::SignInThrottled,
            SecurityEventKind::PasswordChanged,
            SecurityEventKind::AccountCreated,
            SecurityEventKind::AccountDisabled,
            SecurityEventKind::StaffPasswordSet,
            SecurityEventKind::DeviceRegistered,
            SecurityEventKind::DeviceDisabled,
            SecurityEventKind::DeviceKeyIssued,
            SecurityEventKind::DeviceKeyRevoked,
            SecurityEventKind::DisruptionCreated,
            SecurityEventKind::DisruptionEdited,
            SecurityEventKind::DisruptionClosed,
            SecurityEventKind::DisruptionDismissed,
            SecurityEventKind::NetworkItemCreated,
            SecurityEventKind::NetworkItemEdited,
            SecurityEventKind::NetworkItemRetired,
            SecurityEventKind::BusCapacityChanged,
        ] {
            assert_eq!(
                serde_json::to_value(kind).unwrap(),
                serde_json::json!(kind_name(kind))
            );
        }
    }
}
