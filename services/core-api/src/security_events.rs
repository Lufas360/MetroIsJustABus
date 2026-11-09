//! Security events (AUTH-019). Handlers emit them through a [`SecurityEventSink`] inside
//! their own transaction; feature 013 will add a sink that persists them. Until then
//! [`LogSink`] writes one structured line per event with ids only.

use chrono::Utc;
use contracts::auth::{SecurityEvent, SecurityEventKind};
use futures::future::BoxFuture;
use sha2::{Digest, Sha256};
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

/// Stamps and records an event; `actor` and `subject` are ids, or the attempted email for
/// a failed sign-in.
pub async fn emit(
    sink: &dyn SecurityEventSink,
    conn: &mut PgConnection,
    kind: SecurityEventKind,
    actor: Option<String>,
    subject: Option<String>,
) -> Result<(), sqlx::Error> {
    sink.record(
        conn,
        SecurityEvent {
            occurred_at: Utc::now(),
            kind,
            actor,
            subject,
        },
    )
    .await
}

/// Writes one `tracing` line per event. Attempted emails are replaced by a short hash.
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

fn kind_name(kind: SecurityEventKind) -> &'static str {
    match kind {
        SecurityEventKind::SignIn => "sign_in",
        SecurityEventKind::SignInFailed => "sign_in_failed",
        SecurityEventKind::PasswordChanged => "password_changed",
        SecurityEventKind::AccountCreated => "account_created",
        SecurityEventKind::AccountDisabled => "account_disabled",
        SecurityEventKind::StaffPasswordSet => "staff_password_set",
        SecurityEventKind::DeviceRegistered => "device_registered",
        SecurityEventKind::DeviceDisabled => "device_disabled",
        SecurityEventKind::DeviceKeyIssued => "device_key_issued",
        SecurityEventKind::DeviceKeyRevoked => "device_key_revoked",
    }
}

/// The log line for an event. Anything that looks like an email is hashed.
pub fn format_line(event: &SecurityEvent) -> String {
    format!(
        "security_event kind={} actor={} subject={}",
        kind_name(event.kind),
        redact(event.actor.as_deref()),
        redact(event.subject.as_deref()),
    )
}

fn redact(value: Option<&str>) -> String {
    match value {
        None => "-".to_owned(),
        Some(text) if text.contains('@') => {
            let digest = Sha256::digest(text.trim().to_lowercase().as_bytes());
            let hex: String = digest.iter().take(6).map(|b| format!("{b:02x}")).collect();
            format!("email#{hex}")
        }
        Some(text) => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(kind: SecurityEventKind, actor: Option<&str>, subject: Option<&str>) -> SecurityEvent {
        SecurityEvent {
            occurred_at: Utc::now(),
            kind,
            actor: actor.map(str::to_owned),
            subject: subject.map(str::to_owned),
        }
    }

    #[test]
    fn a_failed_sign_in_never_logs_the_attempted_email() {
        let line = format_line(&event(
            SecurityEventKind::SignInFailed,
            Some("Someone@Example.com"),
            None,
        ));
        assert!(line.contains("kind=sign_in_failed"));
        assert!(line.contains("actor=email#"));
        assert!(!line.to_lowercase().contains("someone"));
        assert!(!line.contains("example.com"));
    }

    #[test]
    fn the_same_email_hashes_the_same_whatever_its_case() {
        let a = format_line(&event(SecurityEventKind::SignInFailed, Some("A@b.c"), None));
        let b = format_line(&event(
            SecurityEventKind::SignInFailed,
            Some(" a@B.C "),
            None,
        ));
        assert_eq!(a, b);
    }

    #[test]
    fn ids_are_logged_as_they_are() {
        let line = format_line(&event(
            SecurityEventKind::DeviceKeyRevoked,
            Some("6f0c1a52-27c1-4d5b-9a8e-0b6a0e7b5f11"),
            Some("bus-01"),
        ));
        assert_eq!(
            line,
            "security_event kind=device_key_revoked actor=6f0c1a52-27c1-4d5b-9a8e-0b6a0e7b5f11 subject=bus-01"
        );
    }

    #[test]
    fn the_line_holds_only_the_kind_and_the_ids_passed_in() {
        // Events carry only ids; nothing is derived from request bodies. The kind name
        // itself may contain words such as "password", so compare the whole line.
        for kind in [
            SecurityEventKind::SignIn,
            SecurityEventKind::PasswordChanged,
            SecurityEventKind::StaffPasswordSet,
            SecurityEventKind::DeviceKeyIssued,
        ] {
            let line = format_line(&event(kind, Some("acct-id"), Some("subject-id")));
            let fields = line.split_once(' ').unwrap().1;
            let rest = fields.split_once(' ').unwrap().1;
            assert_eq!(rest, "actor=acct-id subject=subject-id");
        }
    }
}
