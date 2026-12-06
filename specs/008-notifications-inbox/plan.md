# Implementation Plan: Notifications Inbox

**Branch**: `008-notifications-inbox` | **Date**: 2026-11-17 | **Spec**: [spec.md](spec.md)

**Input**: Team plan feature 008; FR-06, FR-07, FR-32..35

**Status**: Draft. Clarifications are recorded; Plan approval and shared event review are
pending. Do not tick the team-plan Plan or Built box until the stated gates are satisfied.

## Summary

Complete the existing independently deployable notifications service. Reuse its PostgreSQL
database, current subscription/inbox schema, `crates/platform` session verifier and NATS
JetStream consumer helpers. Implement passenger-owned subscription and inbox APIs, atomic
event-to-notification processing, read-state mutation, and SSE delivery. Persisted inbox rows
are authoritative; the client recovers after disconnect using a cursor query.

## Technical Context

**Language/Version**: Rust 1.93, edition 2024, pinned by `rust-toolchain.toml`

**Primary Dependencies**: Existing Axum, Tokio, SQLx, Serde, UUID, `async-nats`,
`contracts`, and `platform`; no new dependency is proposed.

**Storage**: PostgreSQL 17 in the separate `notifications` database. The existing PostgreSQL
volume and `deploy/postgres/init.sql` already provision this database. Use append-only SQLx
migrations; retain `0001_inbox_and_subscriptions.sql` unchanged.

**Authentication**: Verify the existing HS256 bearer session with
`platform::auth::SessionVerifier` and `AUTH_SESSION_SECRET`. Accept only the passenger role for
subscription/inbox/read/SSE routes. Derive account ownership exclusively from the verified
session `sub`, never from request data. The SSE client must send the bearer token in the
Authorization header; it must not place credentials in the URL. A browser client can use
`fetch` streaming or an equivalent header-capable EventSource implementation.
When `APP_ENV=production`, refuse an unset or development-default `AUTH_SESSION_SECRET` before
connecting to PostgreSQL or NATS; do not rely on core-api's startup guard.

**Messaging**: Consume the `CORE` JetStream stream with a durable consumer filtered to
`core.v1.>`. Reuse `platform::messaging::run_consumer`; acknowledge an event only after the
database transaction commits. Producer publication remains transactional-outbox work in core
features.

**Testing**: Add unit tests for event-to-subscription matching and renewal outcome selection;
PostgreSQL-backed tests for uniqueness, event deduplication, transaction recovery, ownership,
and read state; process/API tests for `401`/`403`, route semantics and idempotent retries; SSE
tests for live delivery, gap-free cursor recovery, commit-order safety and expiry; Compose
outage/restart tests for NFR-10/NFR-13. The notifications service tests cover server contract
behavior; passenger-web (009c) owns client checkpoint, HTTP/SSE deduplication, catch-up, and
expired-session retry/sign-in tests.

**Target Platform**: Linux containers via Compose (NFR-07)

**Project Type**: Independently deployable Rust HTTP and JetStream consumer service

**Performance Goals**: No notification-specific latency or throughput threshold is defined.
Tests must prove a connected client receives committed notifications over SSE and can recover
missed items from the persisted inbox.

**Constraints**:

- Notifications owns its database and must not read core-api tables (NFR-01).
- Every passenger route is owner-scoped and follows the 002 access matrix (FR-43).
- At-most-one notification per account/event must hold under duplicate and concurrent delivery
  (FR-35, NFR-03).
- Processed-event state and generated notifications commit atomically before NATS ack (NFR-09).
- Notification outages must not prevent core-api schedule browsing or issued-ticket validation
  (NFR-10).
- SSE is a best-effort transport; recovery uses a separate client checkpoint against persisted
  inbox rows. A per-account counter row is locked through the notification transaction commit
  to make cursor order commit-safe; `created_at` is display-only.
- The authenticated SSE stream ends at the bearer token's `exp`; expired reconnects return
  `401`, and the client stops retrying into the existing sign-in flow.
- Existing `/api/v1/notifications*` and `/api/v1/subscriptions*` proxy paths stay canonical.
- 005 and 011 producer semantics and affected-owner approvals remain integration gates.

**Scale/Scope**: Passenger subscriptions and persisted in-app notifications for the project's
demo network and event volume. No external delivery channels or production scale claim.

## Constitution Check (constitution 1.2.0)

| Principle | Check | Result |
| --- | --- | --- |
| I. Independent components | Notifications remains a separately deployable process, owns its database, and communicates through HTTP/NATS contracts | Pass by design; verify in Compose |
| II. Traceability and honest status | Scope cites FR-06/07/32..35 and NFR-01/02/03/09/10/13; this draft claims no implementation or CI results | Pass for draft |
| III. Contract-first | HTTP routes and consumed v1 events are documented; producer/event ownership and route approval are still pending | Pending affected-owner agreement |
| IV. Failure-aware correctness | Duplicate, concurrency, transaction failure, disconnect, restart, and notification outage scenarios are specified | Pending implementation and tests |
| V. Verified AI development | Shared proposals and feature-level clarifications, with rationales, are recorded in research and `docs/evidence/ai-log.csv`; only shared proposals are listed in requirements; independent review remains pending | Evidence entry added; review pending |

**Post-design gate**: Do not start implementation until the 005 producer contract in PR #90 has
landed and affected owners approve the disruption event contract, 011 confirms the renewal
contract, and affected owners approve the HTTP/access contracts. Consumer tests for optional
`starts_at`/`ends_at` depend on those fields landing in `crates/contracts` with 005. The processed
marker and all generated notifications must be in one SQL transaction. The durable inbox, not
SSE state, is the source of truth.

## Proposed Implementation

1. Initialize `SessionVerifier` from `AUTH_SESSION_SECRET`; apply a passenger-only guard to
   every subscription, inbox, mark-read, and SSE route.
2. Implement subscription create/list/delete against the existing table. Use the unique
   `(account_id, target_kind, target_id)` constraint as the concurrency arbiter; duplicate
   creation returns the stored resource.
3. Deserialize known event envelopes from the CORE stream. For each event, start a transaction,
   insert `processed_events` with conflict handling, match eligible subscriptions or the direct
   renewal account, insert notifications with conflict handling, and commit before returning
   success to the consumer.
4. Add an append-only migration for per-account delivery counters and notification sequences;
   backfill existing rows and initialize counters without editing the existing migration.
5. Implement inbox reads ordered by `delivery_sequence` and an opaque account-bound cursor.
   Implement mark-read as an owner-scoped, idempotent write.
6. Implement authenticated SSE as a projection of committed inbox rows. Register the live
   listener before the `: ready` marker, stop at token expiry, and leave the recovery checkpoint
   to the client. Reconnect correctness comes from paged inbox fetch, not server-side frame replay.
7. Verify independent start/readiness, Compose routing, SSE proxy settings, outage isolation,
   redelivery, reverse-commit cursor ordering, concurrent SSE/page deduplication, token expiry
   and restart behavior; record only actual checks in the evidence log.

## Project Structure

### Documentation

```text
specs/008-notifications-inbox/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── tasks.md
├── review-request.md
├── checklists/requirements.md
└── contracts/
    ├── http-api.md
    └── events.md
```

### Source Code (planned)

```text
services/notifications/src/main.rs
services/notifications/src/             # handlers, auth, inbox/event processing modules
services/notifications/migrations/      # append-only migrations after 0001
services/notifications/tests/           # unit/integration tests as appropriate
crates/contracts/src/core_events.rs     # existing producer-owned v1 events; changes need review
specs/002-auth-roles-devices/contracts/access-matrix.md
specs/009-passenger-web/spec.md          # consumer contract reference only
web/nginx.conf                            # existing proxy/SSE configuration; change only if needed
tests/test_services.py                   # process/API coverage
```

**Structure Decision**: Keep the current notifications binary and its service-owned PostgreSQL
database. Add modules inside the service only where they separate route/auth, persistence, SSE,
or event-processing responsibilities. Do not add a new process or shared database.

## Owners and Approval Gates

- **Feature owner**: Ivo (008).
- **Disruption producer**: Simão (005); review and approve the producer contract in PR #90,
  including active/closed/dismissed emission, optional timing fields, event scope identifiers, and
  active-edit publication behavior.
- **Renewal producer**: Miguel (011); approve `Renewed`/`RetryScheduled`/`Expired` semantics.
- **Authentication/access contract**: Miguel (002); review passenger-only session authorization
  and exact routes.
- **Passenger consumer**: André (009c); review inbox cursor, SSE event shape, and optional
  mark-read consumption.
- **Independent review**: required by the team plan before the feature is accepted.

The Plan and Built boxes remain unticked until the team-plan definitions are met.
