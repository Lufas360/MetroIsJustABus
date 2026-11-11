# Research and Decisions: Ticket Purchase

Each decision is a proposal for team review, not a stakeholder decision. Sources are the
spec, `docs/requirements.md`, the 006b and 002 contracts, and the code at `692ce90`.

## R1. The idempotency key is the order id

- **Decision**: `POST /api/v1/orders` requires an `Idempotency-Key` header holding a UUID chosen
  by the client. It becomes `orders.id`, the charge `idempotency_key`, and is returned as
  `order_id`.
- **Rationale**: TP-003 asks for one key end to end. Using it as the primary key makes the
  database enforce "at most one order per key" with no extra index, and lets
  `GET /orders/{id}` serve the spec's "by order id or key" (TP-008a).
- **Another account's key**: the primary key is global, so a key already owned by a different
  account returns `409 idempotency_conflict`, never that account's data. A random UUID
  collision between accounts is not a realistic case; a malicious guess learns only that the
  key exists. This satisfies spec scenario US2.4 (cannot read or affect).
- **Alternatives**: server-generated order id plus a (account, key) unique index. Rejected:
  two identifiers, an extra route, and a derived provider key would break "same key".
  UUIDv5(account, key) as provider key. Rejected for the same reason.

## R2. Conflict detection without storing the card

- **Decision** (corrected 2026-11-11 after the PR #45 review): the order stores a
  `request_fingerprint` = HMAC-SHA-256, keyed with `PURCHASE_FINGERPRINT_SECRET`, over
  `account_id`, `ticket_type_id` and the whole card number (the two variable fields are
  length-prefixed). A replay with a different fingerprint is `409 idempotency_conflict`. The
  full card number is used in the provider call and in this digest only; it is never stored
  or logged.
- **Rationale**: terminal orders are replayed without calling the provider, so core must
  detect a changed request itself. Comparing only the last four digits treated two different
  cards that share them as the same request and answered `200` with the original order. A
  plain hash of the whole number would be brute-forceable by anyone holding the database; the
  secret key removes that.
- **Alternatives**: the first version used SHA-256 over `card_last4`. Rejected: it missed a
  changed card with the same last four digits (a regression test covers it now). Store nothing
  and rely on the provider. Rejected: terminal orders are replayed without calling it.
- **Consequence**: changing `PURCHASE_FINGERPRINT_SECRET` makes replays of existing orders
  answer `409`; rotate it only with no purchase in flight (development data is disposable).

## R3. Order state machine and failure reasons

- **Decision**: states `pending`, `paid`, `issued`, `failed`. `failed` carries
  `failure_reason`: `card_declined` or `payment_not_recorded`. `issued` and `failed` are
  terminal and final for the key (clarification Q1). Transitions are written by a single
  guarded `UPDATE ... WHERE state = <expected>` so a lost race changes zero rows.
- **Rationale**: matches FR-19 and the clarified rules; guarded updates make each step
  idempotent and safe to repeat after a crash.
- **Alternatives**: separate payment-attempt table. Rejected: one attempt per key (the
  provider is keyed the same), so `charge_id` and `payment_status` columns on the order are
  enough. The spec's "Payment attempt" entity is therefore columns of the order.

## R4. Single-flight per key: a lease, not a long transaction

- **Decision**: before the provider call a request claims the order with
  `UPDATE orders SET lease_until = now() + $lease WHERE id = $1 AND state IN ('pending','paid')
  AND (lease_until IS NULL OR lease_until < now()) RETURNING ...`. Only the claimant runs the
  saga steps. A concurrent identical request that does not get the lease returns the current
  state (`202`, `pending`) at once and the client polls `GET /orders/{id}` or replays.
  Lease default 15 s, longer than the provider timeout; a crashed holder's lease simply
  expires. The same claim is used by the reconciler.
- **Rationale**: at most one in-flight charge per key inside core (TP-007), no connection held
  across a network call, works across several `core-api` instances, and recovers by expiry.
  Even if two callers did reach the provider, it is idempotent on the key and would return one
  charge; the lease keeps that a second line of defence, not the first.
- **Alternatives**: `SELECT ... FOR UPDATE` held during the call. Rejected: a hung provider
  would pin a connection and block the row for the whole timeout. Postgres advisory lock per
  key. Rejected: session-scoped locks complicate pool use and give no durable expiry.

## R5. Where the crash windows are and what closes each

| Crash point | Database state | Provider state | Closed by |
| --- | --- | --- | --- |
| After order insert, before charge | `pending`, no charge | none | client replay (re-sends the card) or reconciler: lookup `404`, after 2 min `failed/payment_not_recorded` |
| During charge, response lost | `pending` | charge recorded | replay (POST returns stored approval) or reconciler lookup `200` approved -> `paid` -> issue |
| After charge, before `paid` is saved | `pending` | recorded | same as above |
| After `paid`, before ticket | `paid` | recorded | reconciler (does not need the card) issues the ticket |
| Inside the issue transaction | unchanged (rolled back) | recorded | reconciler; no outbox row exists |
| After issue commit, before event publish | `issued`, outbox row unpublished | recorded | outbox relay publishes later; JetStream dedupes by event id |

The ticket has `UNIQUE (order_id)` and the order update is guarded, so two issuers (replay and
reconciler racing) produce one ticket: the loser's insert hits the unique key and its
transaction rolls back, including its outbox row.

## R6. Reconciliation: lookup only, never charge

- **Decision**: the reconciler never calls `POST /charges`, because it has no card number and
  must not store one. For each due order (lease free) it runs: `paid` -> issue; `pending` ->
  `GET /api/v1/charges/{id}`: `approved` -> mark `paid` and issue; `declined` -> `failed`
  (`card_declined`); `404` -> leave `pending` until the order is older than the stuck limit
  (default 120 s, clarified), then `failed` (`payment_not_recorded`); network error or timeout
  -> leave unchanged and retry. Runs every 15 s by default (configurable), batch of 50, using
  `FOR UPDATE SKIP LOCKED` to pick candidates and the lease to hold them, so several
  instances can run it (TP-010).
- **Rationale**: closes TP-009 and TP-011 (no ticket without confirmed approval) and keeps
  card data out of storage.
- **Provider restart (006b, durable ledger since #61)**: the provider keeps its ledger in
  PostgreSQL, so a recorded approval survives a restart and the lookup still returns it. While
  the provider is down or not ready, the lookup is an unknown outcome (`503
  storage_unavailable`, a refused connection or a timeout): the order is left unchanged and
  retried, never failed. Only `404` means no charge recorded. Shown for the provider by its own
  restart test and end to end by quickstart scenario 16; failures of the provider's database
  beyond a restart are not claimed.
- **Alternatives**: store the card for later re-charge. Rejected: sensitive data, and the
  charge is the dangerous step. Fail stuck orders only on client demand. Rejected: leaves
  orders pending forever when the passenger leaves.

## R7. Provider call bounds

- **Decision**: payment client timeout 4 s (`PAYMENT_TIMEOUT_MS`), no automatic retry inside
  one request. Lease 15 s. A provider timeout returns `202` with state `pending`.
  `reqwest` with `rustls`, one shared client from `AppState`.
- **Rationale**: normal approvals are far under 3 s (Q4); the 4 s limit makes the 006b slow
  card (5 s) take the realistic "outcome unknown, resolved by lookup" path in tests. No inner
  retry keeps one request to one provider attempt; the client's own replay is the retry.
- **Alternatives**: wait up to 10 s. Rejected: the web page would stall; the lookup path
  recovers anyway.

## R8. Ticket types and listing limits

- **Decision**: `ticket_types(id, name, price_cents, currency, active)` seeded in the
  migration with `single-ride` at 150 cents EUR (reference data, same precedent as the lines
  seed in `0002`; no credentials). `GET /api/v1/ticket-types` lists active types only.
  `GET /api/v1/tickets` returns the caller's tickets newest first with `limit` (default 50,
  max 100); no cursor in v1. The amount charged is read from this table in the same
  transaction that creates the order and stored on the order, so a later price change (010)
  cannot alter an existing order.
- **Rationale**: FR-18 prices in cents, set by the system (TP-002); resolves the spec's low
  impact pagination gap without extra surface.
- **Alternatives**: price constant in code. Rejected: feature 010 will edit it (FR-38), and
  3-day and monthly types (011) are rows, not code.

## R9. Events

- **Decision**: reuse `contracts::core_events::TicketIssued` unchanged
  (`core.v1.ticket.issued`, version 1; `ticket_id`, `account_id`, `ticket_type`). The envelope
  event id is `UUIDv5(ticket_id)` under a fixed namespace, so a replayed issue produces the
  same id and JetStream plus consumer inboxes dedupe it. `outbox::enqueue` is called inside
  the issue transaction. No event for `failed` orders in v1.
- **Rationale**: the shape was agreed for U3; no change means no cross-owner migration.
  Deterministic id supports the "no duplicate effect" scenario.
- **Alternatives**: random event id (relies only on the unique ticket insert, which already
  prevents a second event). Acceptable but weaker for the republish case; deterministic is free.
