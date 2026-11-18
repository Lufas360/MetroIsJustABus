# Quickstart: Validating 008 Notifications Inbox

This draft gives repeatable scenarios for review and later implementation. No scenario below is
claimed as run.

## Prerequisites

- Rust toolchain from `rust-toolchain.toml`.
- Docker Compose with PostgreSQL 17 and NATS JetStream.
- Core API and notifications built with the repository's Compose configuration.
- A passenger session from `POST /api/v1/auth/login`; send it as
  `Authorization: Bearer <token>`.
- Fresh test line, stop, trip, disruption, notification, and event identifiers where needed.

## Scenarios

1. **Create and list subscription**: `POST /api/v1/subscriptions` with
   `{"target_kind":"line","target_id":"U1"}`; expect `201`. `GET` returns the item only for
   that passenger.
2. **Duplicate subscribe**: repeat the same POST with the same passenger; expect `200` with the
   original subscription id and one database row.
3. **Delete idempotently**: delete the subscription twice; both responses are `204`. A different
   passenger cannot delete it.
4. **Owner isolation**: create a subscription and notification for passenger A; list and mark
   read as passenger B. B sees neither and cannot alter either.
5. **Active disruption match**: persist subscriptions to multiple scopes, publish one active
   `DisruptionChanged`, and verify one notification per matching passenger/event, even when a
   passenger matches multiple scopes.
6. **Redelivery and concurrency**: publish the same event id more than once and race duplicate
   handling; verify one processed marker and at most one notification per owner/event.
7. **Non-active disruption**: publish a closed/dismissed event before 005 has approved
   resolution notices; verify no resolution notice is created.
8. **Read state**: mark an owned item read; repeat and verify the same `read_at`. Verify another
   passenger cannot mark it read.
9. **Live SSE**: open `/api/v1/notifications/stream`, commit a matching notification, and verify
   an SSE `notification` event with an opaque cursor is received.
10. **Disconnect recovery**: close the SSE client, commit a notification while disconnected,
    reconnect, and fetch `/api/v1/notifications?since=<last-cursor>`; verify the missed item is
    returned.
11. **Restart recovery**: commit notifications, restart only the notifications process while
    retaining PostgreSQL and NATS volumes, then verify the inbox survives and queued events resume
    processing within 60 seconds. Do not use `docker compose down -v`.
12. **Renewal outcomes**: publish `Renewed`, `RetryScheduled`, and `Expired`; verify only
    `Renewed` and `Expired` create an item, each for the event's account.
13. **Core isolation**: stop notifications and verify schedule browsing and validation of
    already-issued tickets remain available through core-api; restart notifications and verify
    event/inbox recovery.
14. **Authorization errors**: no session or an invalid session returns `401`; an operator or
    admin token returns `403` for passenger routes; no query/body account id can widen access.

## Checks

Once implementation exists, run the focused notifications tests and API/process checks, then
the root `AGENTS.md`/README gates: formatting, Clippy, workspace unit/doc tests, process
integration tests, and relevant Compose checks. Record actual commands and outcomes in
`docs/evidence/ai-log.csv`; do not mark the team-plan Built or Dev boxes based on this document.
