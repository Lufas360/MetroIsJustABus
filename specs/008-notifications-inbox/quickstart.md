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
5. **Disruption match and copy**: persist subscriptions to multiple scopes, publish active,
   closed, and dismissed `DisruptionChanged` events, and verify one notification per matching
   passenger/event, even when a passenger matches multiple scopes. Resolution copy says the
   disruption "no longer applies"; automatic delay copy describes the threshold and points to
   live tracking for the current delay. Include a future-start event and verify its notice shows
   the start date in Europe/Lisbon time.
6. **Redelivery and concurrency**: publish the same event id more than once and race duplicate
   handling; verify one processed marker and at most one notification per owner/event.
7. **Closing notice redelivery**: publish a matching closed or dismissed event; verify the
   passenger receives a "no longer applies" notice, then redeliver the same event id and verify
   no duplicate notification is created.
8. **Read state**: mark an owned item read; repeat and verify the same `read_at`. Verify another
   passenger cannot mark it read.
9. **Live SSE and catch-up race**: open `/api/v1/notifications/stream` with the bearer header;
   wait for `: ready`, then start paginated inbox recovery from the client's separate recovery
   checkpoint. Commit a notification while recovery is paging; verify HTTP and SSE copies are
   deduplicated by `notification.id`, and the checkpoint advances only from consumed non-empty
   pages.
10. **Empty recovery page**: complete a catch-up with an empty page; verify the stored recovery
    checkpoint is unchanged even though the response has `next_since: null`.
11. **Reverse commit order**: begin transaction A first and let its transaction-start
    `created_at` be earlier, then let transaction B allocate a per-account sequence and commit.
    Next let A allocate its sequence and commit. Verify B's sequence precedes A's and paginating
    after B returns A, regardless of timestamp order.
12. **Dropped frame while connected**: suppress one SSE notification frame but keep the stream
    open; after a later event or the 30-second reconciliation, verify the inbox page recovers the
    missing row without a reconnect and deduplicates any event also received over SSE.
13. **Disconnect recovery**: close the SSE client, commit a notification while disconnected,
    reconnect with a valid token, wait for `: ready`, then fetch pages from the stored recovery
    checkpoint; verify the missed item is returned.
14. **Restart recovery**: commit notifications, restart only the notifications process while
    retaining PostgreSQL and NATS volumes, then verify the inbox survives and queued events resume
    processing within 60 seconds. Do not use `docker compose down -v`.
15. **Renewal outcomes**: publish `Renewed`, `RetryScheduled`, and `Expired`; verify only
    `Renewed` and `Expired` create an item, each for the event's account.
16. **Core isolation**: stop notifications and verify schedule browsing and validation of
    already-issued tickets remain available through core-api; restart notifications and verify
    event/inbox recovery.
17. **Authorization and stream expiry**: no session, invalid session, or expired-session
    reconnect returns `401`; an operator or admin token returns `403` for passenger routes; no
    query/body account id can widen access. Keep an authenticated stream open through token
    expiry; verify it emits `auth_expired` and closes, then verify the client stops retrying and
    enters the existing sign-in flow.
18. **Blue-green consumer and quarantine**: with the blue notifications process consuming the
    existing durable, start green against the same PostgreSQL and NATS data layer. Verify the
    append-only anomaly migration applies, green updates the existing durable's delivery limit
    in place without resetting its delivery state, an invalid event is stored once and
    acknowledged only after commit, and a later valid event is processed while both colors
    overlap. Roll back to blue and verify the shared durable and anomaly row remain. This is a
    proposed validation scenario; it is not claimed to have been run.
19. **Production secret guard**: start notifications with `APP_ENV=production` and either omit
    `AUTH_SESSION_SECRET` or set it to the development default, while PostgreSQL and NATS are
    unreachable. The process must exit on the configuration error before attempting either
    dependency connection.

## Checks

Once implementation exists, run the focused notifications tests and API/process checks, then
the root `AGENTS.md`/README gates: formatting, Clippy, workspace unit/doc tests, process
integration tests, and relevant Compose checks. Record actual commands and outcomes in
`docs/evidence/ai-log.csv`; do not mark the team-plan Built or Dev boxes based on this document.
