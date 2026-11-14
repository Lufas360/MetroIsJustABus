//! Reconciliation of orders left unfinished (FR-21, TP-009..011). It finishes `paid` orders
//! that have no ticket and resolves `pending` orders by asking the provider for the charge
//! recorded under the order's key. It never calls `POST /charges`: it has no card number
//! and must not create a charge. Every order is handled under the same lease as a request
//! (`saga::claim`), so a pass can run repeatedly, or in several instances, without issuing
//! twice.

use chrono::Utc;
use contracts::api::{FailureReason, OrderState};
use uuid::Uuid;

use super::{
    payment::LookupOutcome,
    saga::{self, OrderRow},
};
use crate::AppState;

/// Orders examined per pass.
const BATCH: i64 = 50;

/// What one pass did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    pub issued: usize,
    pub failed: usize,
    /// Orders looked at and left as they were (not yet decidable, provider unreachable).
    pub left: usize,
    /// Orders skipped because another actor holds the lease.
    pub busy: usize,
}

/// One reconciliation pass over the orders that are not final and not leased.
pub async fn reconcile_once(state: &AppState) -> Result<Report, sqlx::Error> {
    let ids = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM orders
         WHERE state IN ('pending', 'paid') AND (lease_until IS NULL OR lease_until < now())
         ORDER BY created_at LIMIT $1",
    )
    .bind(BATCH)
    .fetch_all(&state.db)
    .await?;
    let mut report = Report::default();
    for id in ids {
        // The claim, not the select above, is what serializes actors.
        let Some(order) = saga::claim(&state.db, id, state.purchase.order_lease).await? else {
            report.busy += 1;
            continue;
        };
        let result = resolve(state, &order).await;
        let released = saga::release(&state.db, id).await;
        match result {
            Ok(Resolved::Issued) => report.issued += 1,
            Ok(Resolved::Failed) => report.failed += 1,
            Ok(Resolved::Left) => report.left += 1,
            Err(error) => {
                tracing::warn!(order_id = %id, %error, "cannot reconcile order");
                report.left += 1;
            }
        }
        if let Err(error) = released {
            tracing::warn!(order_id = %id, %error, "cannot release order lease");
        }
    }
    Ok(report)
}

enum Resolved {
    Issued,
    Failed,
    Left,
}

async fn resolve(state: &AppState, order: &OrderRow) -> Result<Resolved, sqlx::Error> {
    if order.state == "pending" {
        match state.payment.lookup(order.id).await {
            LookupOutcome::Approved { charge_id } => {
                saga::transition(
                    &state.db,
                    order.id,
                    OrderState::Pending,
                    OrderState::Paid,
                    Some(charge_id),
                    None,
                )
                .await?;
            }
            LookupOutcome::Declined => {
                saga::transition(
                    &state.db,
                    order.id,
                    OrderState::Pending,
                    OrderState::Failed,
                    None,
                    Some(FailureReason::CardDeclined),
                )
                .await?;
                return Ok(Resolved::Failed);
            }
            LookupOutcome::NotRecorded => {
                let age = Utc::now().signed_duration_since(order.created_at);
                let stuck = chrono::Duration::from_std(state.purchase.pending_stuck)
                    .unwrap_or(chrono::Duration::MAX);
                if age <= stuck {
                    return Ok(Resolved::Left);
                }
                let changed = saga::transition(
                    &state.db,
                    order.id,
                    OrderState::Pending,
                    OrderState::Failed,
                    None,
                    Some(FailureReason::PaymentNotRecorded),
                )
                .await?;
                return Ok(if changed {
                    Resolved::Failed
                } else {
                    Resolved::Left
                });
            }
            LookupOutcome::Unknown => return Ok(Resolved::Left),
        }
    }
    match saga::load(&state.db, order.id).await? {
        Some(latest) if latest.state == "paid" => {
            Ok(match saga::issue(&state.db, &latest).await? {
                saga::IssueOutcome::Issued => Resolved::Issued,
                saga::IssueOutcome::NotIssued => Resolved::Left,
            })
        }
        _ => Ok(Resolved::Left),
    }
}

/// Runs [`reconcile_once`] forever. A database error only delays the next pass, like the
/// outbox relay, so the service keeps serving when the database is briefly down.
pub async fn run(state: AppState) {
    loop {
        match reconcile_once(&state).await {
            Ok(report) if report != Report::default() => {
                tracing::debug!(?report, "purchase reconciliation pass");
            }
            Ok(_) => {}
            Err(error) => tracing::warn!(%error, "purchase reconciliation failed; retrying"),
        }
        tokio::time::sleep(state.purchase.reconcile_interval).await;
    }
}
