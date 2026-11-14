---
description: "Task list for 006-ticket-purchase"
---

# Tasks: Ticket Purchase

**Input**: Design documents from `/specs/006-ticket-purchase/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/, quickstart.md

**Tests**: INCLUDED. Constitution IV requires concurrency, duplicate, timeout and recovery
tests for anything crossing a process or persistence boundary, and SC-001 to SC-006 are test
criteria. Write each test before the code it covers and see it fail.

**Organization**: grouped by user story (spec.md). US1 buy a single ride, US2 retry safely,
US3 recover approved-but-unissued payments, US4 announce issued tickets.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: only in user-story phases
- Requirement IDs (`TP-nnn`, from spec.md) are cited so every task traces to FR-03, 18, 19, 21 or 43
- Constraint text in quotes is copied from [data-model.md](data-model.md) and must not be altered

## Path conventions

Existing Rust workspace: `crates/contracts`, `services/core-api` (`src/`, `migrations/`,
`tests/`), `compose.yaml`, `scripts/`. Database tests use `#[sqlx::test]` and the helpers in
`services/core-api/tests/common/mod.rs`.

## Working rules for every task

- Version control through GitButler (`but`) only; spec, plan and contract documents on branch
  `006-ticket-purchase`, code stacked above it (AGENTS.md). Never invent timings or checks in
  `docs/evidence/ai-log.csv`; write `not measured` when unknown.
- No card number, `Authorization` header or request body in logs, errors, test snapshots or
  database rows (TP-015). Tests use only the 006b test cards.
- Before a PR: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked
  -- -D warnings`, `cargo test --workspace --locked`, `python3 -m unittest discover -s tests -v`
  and the container checks from the README. Report anything blocked as unverified. Local runs
  do not replace CI; the draft PR's run URL is what the evidence row cites.

---

## Phase 1: Setup

- [X] T001 Create the stacked GitButler branch `006-ticket-purchase-impl` above `006-ticket-purchase` with `but` for the code, so the contract and documents can be reviewed first. Keep unrelated work (the `docs/team-plan.md` and `specs/002-auth-roles-devices/tasks.md` edits) on their own branches; do not mix them into either 006 branch.
- [X] T002 Add `reqwest.workspace = true` to `services/core-api/Cargo.toml` `[dependencies]` (the workspace entry already enables `json` and `rustls`); no other new crate. Verify with `cargo build -p core-api --locked` and commit `Cargo.lock` if it changes.
- [x] T003 **GATE (Plan approval)**: obtain approval of `specs/006-ticket-purchase/contracts/` and the access-matrix row from Ivo (lookup-only reconciliation), André (HTTP contract), Simão (event reuse) and Luís (matrix row, Compose), per plan.md "Approvals needed", and record who approved and when in the PR description; never infer it. Add the row `GET /api/v1/orders/{id}` access `Pa`, features `006`, "own orders only (AUTH-009)" to `specs/002-auth-roles-devices/contracts/access-matrix.md` in the same documents PR. Drafting T004 onward may proceed meanwhile; `crates/contracts` is not merged before approval. **Closed 2026-11-14:** approved on the documents PR #44 by Ivo (2026-11-12), Simão (2026-11-12) and André (2026-11-13) and on #45 by Simão and André; Luís commented on #44 and requested changes on #45 without a later approval; the owner judged the approvals sufficient and #44 and #45 are merged.

---

## Phase 2: Foundational (blocks every user story)

**Purpose**: the contract types, schema, configuration, payment client and order primitives.

- [X] T004 [P] Add the purchase DTOs to `crates/contracts/src/api.rs` exactly as in [http-api.md](contracts/http-api.md): `OrderState` (`pending`, `paid`, `issued`, `failed`, serialized snake_case), `FailureReason` (`card_declined`, `payment_not_recorded`), `OrderRequest { ticket_type_id: String, card_number: String }` with `#[serde(deny_unknown_fields)]` so a client-sent price is rejected, `OrderResponse { order_id: Uuid, state, ticket_type_id, amount_cents: i64, currency, ticket_id: Option<Uuid>, failure_reason: Option<FailureReason>, created_at, updated_at }`, `TicketResponse { ticket_id, order_id, ticket_type_id, issued_at }`, `TicketTypeResponse { id, name, price_cents: i64, currency }`, the constant `IDEMPOTENCY_KEY_HEADER = "idempotency-key"` and the error value `IDEMPOTENCY_CONFLICT = "idempotency_conflict"` (HTTP 409). Do not change `contracts::auth::error::ALL`. New fields must be optional; no crypto dependency.
- [X] T005 [P] Write contract tests in `crates/contracts/tests/purchase_contract.rs`: exact serialized state and reason names; `OrderResponse` round trip and the JSON shape of the example in [http-api.md](contracts/http-api.md); `OrderRequest` rejects an unknown field such as `amount_cents`; `ticket_id` and `failure_reason` serialize as `null` when absent; the existing `TicketIssued` JSON and subject `core.v1.ticket.issued` are unchanged (TP-013).
- [X] T006 Create `services/core-api/migrations/0005_ticket_purchase.sql` from [data-model.md](data-model.md): table `ticket_types` ("`id` text PK `^[a-z0-9][a-z0-9-]{1,62}$`", "`price_cents` integer NOT NULL `CHECK (price_cents > 0)`", "`currency` text NOT NULL `CHECK (currency = 'EUR')`", `active` boolean NOT NULL DEFAULT true) seeded with `single-ride`, "Single ride", 150, `EUR`; table `orders` with `id` uuid PK, FKs to `accounts(id)` and `ticket_types(id)`, `amount_cents` integer NOT NULL, `request_fingerprint` bytea NOT NULL, "`state` text NOT NULL `CHECK (state IN ('pending','paid','issued','failed'))`", `failure_reason`, `charge_id`, `lease_until`, `created_at`, `updated_at`, "`CHECK ((state = 'failed') = (failure_reason IS NOT NULL))`", "`CHECK (state NOT IN ('paid','issued') OR charge_id IS NOT NULL)`", index `orders_account_created_idx (account_id, created_at DESC)`, partial index `orders_open_idx (created_at) WHERE state IN ('pending','paid')`; table `tickets` with `id` uuid PK, "`order_id` uuid NOT NULL UNIQUE" FK `orders(id)`, `account_id`, `ticket_type_id`, `issued_at` timestamptz NOT NULL DEFAULT now(), index `tickets_account_issued_idx (account_id, issued_at DESC)`. No card column. Never edit an applied migration.
- [X] T007 [P] Create `services/core-api/src/purchase/payment.rs`: trait `PaymentClient` with `charge(&ChargeRequest) -> ChargeOutcome` and `lookup(Uuid) -> LookupOutcome`; enums `ChargeOutcome` (`Approved { charge_id }`, `Declined`, `Conflict`, `Rejected`, `Unknown`) and `LookupOutcome` (`Approved { charge_id }`, `Declined`, `NotRecorded`, `Unknown`); a `reqwest` implementation using `contracts::payment` types against `POST {base}/api/v1/charges` and `GET {base}/api/v1/charges/{key}` with a per-call timeout; mapping per [purchase-flow.md](contracts/purchase-flow.md) step 4 (`409` -> `Conflict`, `422` -> `Rejected`, timeout, connection error and `5xx` -> `Unknown`; lookup `404` -> `NotRecorded`). The implementation never logs the request. Unit tests against a local Axum stub: each mapping, and a hang beyond the timeout returns `Unknown` within the timeout plus margin.
- [X] T008 [P] Create the fake provider for tests in `services/core-api/tests/common/fake_payment.rs` (and `pub mod fake_payment;` in `tests/common/mod.rs`): an Axum router on a local port implementing the 006b `POST /api/v1/charges` and `GET /api/v1/charges/{key}` behaviour for the five test cards (approved, declined, timeout never records, slow, response-lost records then hangs), idempotent on key with `409` on a changed body, plus counters `charges_created()` and `requests()` and a switch to make every call fail or hang (provider down). Keep behaviour identical to [payment-contract.md](../006b-payment-mock/contracts/payment-contract.md); a test in the same file checks that identical replays return the same `charge_id`.
- [X] T009 Add `PurchaseConfig` to `services/core-api/src/bootstrap.rs` reading `PAYMENT_MOCK_URL` (default `http://127.0.0.1:8085`), `PAYMENT_TIMEOUT_MS` (4000), `ORDER_LEASE_SECS` (15), `PENDING_STUCK_SECS` (120), `RECONCILE_INTERVAL_SECS` (15) through the existing `from_lookup` style; `validate()` fails when `ORDER_LEASE_SECS * 1000 <= PAYMENT_TIMEOUT_MS` or any value is zero or unparseable. Unit tests for defaults, overrides and each rejection.
- [X] T010 Extend `AppState` in `services/core-api/src/lib.rs` with `payment: Arc<dyn purchase::payment::PaymentClient>` and `purchase: Arc<PurchaseConfig>`; keep `AppState::new(db, config)` working for every existing test by building the real client from defaults, and add `with_payment(self, client)` and `with_purchase_config(self, config)` builders for tests. Declare `pub mod purchase;` and create `services/core-api/src/purchase/mod.rs` with the sub-module declarations. Existing tests must still pass unchanged.
- [X] T011 Create `services/core-api/src/purchase/saga.rs` with the order primitives, no HTTP: `fingerprint(secret, account_id, ticket_type_id, card_number) -> Vec<u8>` (**corrected 2026-11-11 after the PR #45 review:** HMAC-SHA-256 keyed with `PURCHASE_FINGERPRINT_SECRET` over the account, the type and the whole card number; the first version hashed only `card_last4` and missed a changed card with the same last four digits; the card number is never stored); `create_or_load(db, account, key, ticket_type_id, fingerprint)` doing `INSERT ... ON CONFLICT (id) DO NOTHING` with amount and currency read from `ticket_types` in the same statement, then returning the row plus a `Created`, `Existing`, `Conflict` marker (another account, or a different fingerprint); `claim(db, id, lease)` using the guarded `UPDATE ... WHERE state IN ('pending','paid') AND (lease_until IS NULL OR lease_until < now()) RETURNING`; `transition(db, id, from, to, ...)` as one guarded `UPDATE ... WHERE id = $1 AND state = $from` returning whether a row changed. Unit and database tests: fingerprint ignores the first digits of the card but changes with type, account and last four; a second `create_or_load` with the same key returns `Existing`; another account's key returns `Conflict`; two parallel `claim` calls give exactly one winner; a lost guarded transition changes zero rows; the `CHECK` constraints reject `paid` without `charge_id` and `failed` without a reason.

**Checkpoint**: contract, schema, client, fake provider and primitives ready; user stories can start.

---

## Phase 3: User Story 1 - Buy a single ride (Priority: P1) MVP

**Goal**: a signed-in passenger buys a single ride, gets a ticket, lists their tickets and
reads ticket types (TP-001, 002, 004, 011, 012, 015, 016).

**Independent Test**: seeded passenger, approved test card, one purchase, then list tickets.

### Tests for US1 (write first, see them fail)

- [X] T012 [P] [US1] Write `services/core-api/tests/purchase_buy.rs` using the fake provider: approved card gives `201`, state `issued`, `amount_cents` 150, currency `EUR`, exactly one ticket and one charge (SC-001); declined card gives `402` with `failure_reason` `card_declined`, no ticket row exists and the fake provider records one declined request, no approval; `GET /api/v1/ticket-types` is public and lists `single-ride` at 150; `GET /api/v1/tickets` returns only the caller's tickets newest first and honours `limit`, with `limit=0`, `101` and `abc` giving `422`; passenger B cannot read passenger A's order (`404`) or see A's tickets; `GET /api/v1/orders/not-a-uuid` is `404 not_found`, not `400`; the amount stored comes from the table and a body with `amount_cents` is `422`; missing, non-UUID `Idempotency-Key`, unknown and inactive ticket types and a missing card are `422` and create no order (TP-015).
- [X] T013 [P] [US1] Write the access tests for the purchase routes in `services/core-api/tests/purchase_access.rs`: no token gives `401`, operator and admin tokens and a validator device key give `403` on `POST /api/v1/orders`, `GET /api/v1/orders/{id}` and `GET /api/v1/tickets`; none of them creates a row (TP-001, FR-43).
- [X] T014 [P] [US1] Write `services/core-api/tests/purchase_privacy.rs`: run the approved and declined purchases with a tracing capture and assert the test card numbers, the `Authorization` value and the request body never appear in captured logs, error bodies or any text column of `orders` and `tickets` (TP-015, SC-006).

### Implementation for US1

- [X] T015 [US1] Implement the charge step in `services/core-api/src/purchase/saga.rs`: for a claimed `pending` order call `PaymentClient::charge` with `idempotency_key = order id`, the order's `amount_cents` and `currency`, the request's card number and `description = "ticket <ticket_type_id>"`; `Approved` -> guarded `pending -> paid` storing `charge_id`; `Declined` -> guarded `pending -> failed` with `card_declined`; `Conflict` -> leave the order and report a conflict; `Rejected` -> leave the order and report an internal error without card data; `Unknown` -> leave the order and report unresolved ([purchase-flow.md](contracts/purchase-flow.md) step 4).
- [X] T016 [US1] Implement the issue step in `services/core-api/src/purchase/saga.rs`: in one transaction insert the ticket (`order_id` UNIQUE), guarded `paid -> issued`, commit; a unique violation on `order_id` or a lost guard means another actor issued first, so roll back and return their order. Never issue without `charge_id` (TP-011). The outbox call is added in T028.
- [X] T017 [US1] Implement the handlers in `services/core-api/src/purchase/mod.rs`: `create_order` (validate header and body, `create_or_load`, claim, run the charge and issue steps, map outcomes to `201`, `200`, `202`, `402`, `409`, `422` per [http-api.md](contracts/http-api.md); account id comes only from the verified principal via `Caller`), `get_order` (`404` for another account's or a missing order), `list_tickets` (`limit` 1 to 100, default 50, newest first, own tickets only) and `list_ticket_types` (active types only); database errors give `503 database_unavailable`. Log only order id, account id, state transition and provider status code.
- [X] T018 [US1] Wire the routes in `services/core-api/src/access.rs`: replace the `501` stubs for `GET /api/v1/ticket-types`, `POST /api/v1/orders` and `GET /api/v1/tickets` with the handlers, add `entry("GET", "/api/v1/orders/{id}", PASSENGER, ...)`, keep `GET /api/v1/tickets/{id}/qr` and `DELETE /api/v1/tickets/{id}/renewal` as `501`, and add `("GET", "/api/v1/orders/{id}", "Pa")` to `EXPECTED` in the access-table unit test. The table-versus-matrix test must pass against the updated `access-matrix.md`.

**Checkpoint**: US1 works end to end against the fake provider; T012 to T014 pass.

---

## Phase 4: User Story 2 - Retry safely (Priority: P1)

**Goal**: any retry, duplicate or race produces the same single order, charge and ticket
(TP-003, 005, 006, 007, 008, 008a).

**Independent Test**: same key repeatedly, concurrently, and with the timeout and response-lost cards.

### Tests for US2 (write first, see them fail)

- [X] T019 [P] [US2] Write `services/core-api/tests/purchase_idempotency.rs`: replay of an issued order gives `200` with the same order and ticket id and the fake provider still shows one charge; replay of a declined order gives `402` again with no new provider call (Q1); same key with another ticket type (the test inserts a second active `ticket_types` row, because the migration seeds only `single-ride`) or a different card last four gives `409 idempotency_conflict` and leaves the order unchanged; another account using the key gets `409` and the first account's order is unchanged; 20 parallel identical requests leave exactly one order, one charge and one ticket and every response is `200`, `201` or `202` (SC-002); a request arriving while another holds the lease gets `202` with the current state.
- [X] T020 [P] [US2] Write `services/core-api/tests/purchase_timeouts.rs` with the fake provider: timeout card gives `202` within the client timeout plus margin, order stays `pending`, zero charges recorded, and a replay is `202` again; response-lost card gives `202` first, then a replay returns the recorded approval and the order ends `issued` with one ticket and one charge (US2.6, SC-003); slow card (longer than the client timeout) gives `202`, and a replay or `GET /orders/{id}` after reconciliation shows `issued`; provider down gives `202` and the order is never issued; a provider `409` for the same key leaves the order `pending` and returns `409`.

### Implementation for US2

- [X] T021 [US2] Complete `create_order` replay handling in `services/core-api/src/purchase/mod.rs` and `saga.rs`: terminal orders return without calling the provider; `pending` and `paid` orders re-enter at the first unfinished step after `claim`; losing the claim returns `202` with the current row; the response status table of [http-api.md](contracts/http-api.md) is implemented in one function `status_for(order, created_now)` with its own unit tests (TP-005 to TP-008).
- [X] T022 [US2] Make provider failure paths safe in `services/core-api/src/purchase/saga.rs`: the lease is released or left to expire on every exit including `Unknown`; the HTTP request finishes within `PAYMENT_TIMEOUT_MS` plus a small margin and never waits on a hung provider longer than that; add a test in T020's file that the lease of a timed-out order expires and another request can then proceed.

**Checkpoint**: US1 and US2 pass; no scenario in T019 or T020 yields two charges or two tickets.

---

## Phase 5: User Story 3 - Recover approved-but-unissued payments (Priority: P1)

**Goal**: orders stuck after the charge are completed or failed without passenger action and
without ever charging again (TP-009, 010, 011).

**Independent Test**: seed `paid` and `pending` rows, run one reconciliation pass, count tickets and provider requests.

### Tests for US3 (write first, see them fail)

- [X] T023 [P] [US3] Write `services/core-api/tests/purchase_reconcile.rs` calling `reconcile_once`: a `paid` order with `charge_id` gets exactly one ticket and becomes `issued`; a `pending` order whose lookup returns approved becomes `paid` then `issued`; lookup declined gives `failed/card_declined`; lookup `404` with age under `PENDING_STUCK_SECS` stays `pending`, with age over it becomes `failed/payment_not_recorded` (SC-004); a lookup error leaves the order unchanged; the fake provider's `POST` counter stays 0 for every case (never charges); running the pass three times, and two passes at once with `tokio::join!`, issues one ticket per order and no unique-violation error escapes (TP-010); an order with an unexpired lease is skipped.
- [X] T024 [P] [US3] Write the crash-between-steps tests in `services/core-api/tests/purchase_crash.rs`: (a) after the order insert and before the charge: seeded `pending`, provider holds nothing, replay re-sends the card and completes, and reconciliation alone fails it only after the stuck age; (b) after the charge and before `paid` is saved: provider holds an approval, order `pending`, reconciliation issues once; (c) after `paid` and before the ticket: reconciliation issues once; (d) failure inside the issue transaction (force a failing statement, for example a duplicate outbox id inserted beforehand) leaves the order `paid`, no ticket and no outbox row, and a later pass with the fault removed issues once (SC-004, TP-013).

### Implementation for US3

- [X] T025 [US3] Create `services/core-api/src/purchase/reconcile.rs` with `reconcile_once(state) -> Report` and `run(state)` looping every `RECONCILE_INTERVAL_SECS`: select up to 50 candidates `state IN ('pending','paid')` (**deviation, 2026-11-09:** a plain `SELECT` without `FOR UPDATE SKIP LOCKED`, because the atomic lease claim is what serializes actors and a row lock outside a transaction would do nothing), claim each lease, then apply the table in [purchase-flow.md](contracts/purchase-flow.md) "Reconciliation"; it never calls `PaymentClient::charge`; errors per order are logged (order id and status only) and do not stop the batch; the loop survives database errors by sleeping and retrying like `outbox::relay`.
- [X] T026 [US3] Wire the purchase configuration and the reconciler in `services/core-api/src/main.rs`: read `PurchaseConfig::from_env()` next to `AuthConfig::from_env()` and call its `validate()` before touching any dependency, logging the error and exiting like the auth check does (the service refuses to start when the lease is not longer than the provider timeout); build the state with `with_purchase_config`; then spawn `purchase::reconcile::run(state.clone())` after migrations (the same pattern as the outbox relay), so the service still starts when the provider is down; add a `reconcile_once` summary to `tracing` at debug level. Add a unit test in `bootstrap.rs` (T009's file) that the invalid combination is rejected.

**Checkpoint**: US1 to US3 pass; killing the service at any step ends with at most one charge and one ticket.

---

## Phase 6: User Story 4 - Announce issued tickets (Priority: P2)

**Goal**: one `core.v1.ticket.issued` event per ticket, in the same transaction, published later
(TP-013, TP-014).

**Independent Test**: issue a ticket and read the outbox; make the issue fail and read it again.

### Tests for US4 (write first, see them fail)

- [X] T027 [P] [US4] Write `services/core-api/tests/purchase_events.rs`: a purchase leaves exactly one unpublished outbox row with subject `core.v1.ticket.issued` whose payload carries the ticket id, account id and `single-ride`; replay and a reconciliation pass over the same order add no second row; the envelope `event_id` equals the UUIDv5 of the ticket id under the fixed namespace and is stable across a forced re-enqueue attempt; a failed issue transaction leaves no outbox row; purchases succeed with no NATS connection in the test (the outbox is only a table) (TP-014, SC-005).

### Implementation for US4

- [X] T028 [US4] In the issue transaction of `services/core-api/src/purchase/saga.rs` call `outbox::enqueue(&mut tx, &Envelope::with_id(event_id, TicketIssued { ticket_id, account_id, ticket_type }))` after the ticket insert and before commit, where `event_id` is `Uuid::new_v5(&TICKET_EVENT_NAMESPACE, ticket_id.as_bytes())` and `TICKET_EVENT_NAMESPACE` is a documented fixed constant; remove the `#[allow(dead_code)]` and its comment from `enqueue` in `services/core-api/src/outbox.rs`. Do not change `TicketIssued`.

**Checkpoint**: all four stories pass; the event count equals the issued-ticket count.

---

## Phase 7: Polish and cross-cutting

- [X] T029 [P] Update `compose.yaml`: core-api gets `PAYMENT_MOCK_URL: http://payment-mock:8080` (**deviation, 2026-11-09:** no `depends_on` payment-mock, so a provider that fails to start cannot stop core-api from starting, NFR-10; purchases answer `202` meanwhile); optional overrides `PENDING_STUCK_SECS` and `RECONCILE_INTERVAL_SECS` via `${VAR:-default}`. Confirm `core-api` still becomes healthy with payment-mock stopped (NFR-10).
- [X] T030 [P] Document the five new variables in the `README.md` configuration section and the purchase routes in the API list; state the provider restart behaviour next to them.
- [X] T031 Add the Compose scenario `scripts/purchase_e2e.py` (standard library only, like `scripts/auth_e2e.py`) covering quickstart scenarios 1, 2, 3, 4, 7, 8, 11, 12 and 16 against the real `payment-mock`, using short `PENDING_STUCK_SECS` and `RECONCILE_INTERVAL_SECS` for the run, and printing real outputs. Scenario 11 (stop NATS, buy, restart NATS, then check the event is published exactly once) is automated in the same script with `docker compose stop nats` and `start nats`, as CI already stops services in `.github/workflows/ci.yml`; it is the only check of the publish-after-outage half of SC-005 and US4.2, because the `cargo` tests have no NATS server. If it cannot run in an environment, record SC-005's recovery half as unverified there. Scenario 10 (kill core-api after the charge) may be recorded by hand if automation is not practical, and the evidence row says so.
- [X] T032 **Ran 2026-11-10 against an isolated Compose stack (postgres, nats, core-api, payment-mock; scenarios 1-5, 7, 8, 11, 12 and 15 passed; scenario 10 not run and so unverified; web, notifications and gateway not started).** Run every scenario in [quickstart.md](quickstart.md) against the Compose stack and record real outputs; scenario 15 (card numbers absent from logs and tables) is run by searching real container logs and the `orders` table. Anything not run is recorded as unverified.
- [x] T033 Through CI on a draft PR (cite the run URL; local runs on the Rust and Docker Engine in WSL do not replace CI), run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, `python3 -m unittest discover -s tests -v`, the web checks and `docker compose up --build -d --wait` with `scripts/smoke.py`, `scripts/auth_e2e.py` and `scripts/purchase_e2e.py`; record each result honestly, listing anything not run as unverified. SC-007 (95% within 3 s) is `not measured` unless a real measurement exists. **Closed 2026-11-14:** GitHub Actions run https://github.com/Lufas360/MetroIsJustABus/actions/runs/43606669339 on head 9218cc6 (the commit merged in #45) passed Rust, Web and Container checks; its container job ran `smoke.py`, `auth_e2e.py` and `network_e2e.py`. `scripts/purchase_e2e.py` is not in `ci.yml`, so it ran only locally (all executed checks passed, see the evidence row) and is unverified in CI. SC-007 stays `not measured`.
- [X] T034 **Row added 2026-11-10; no `docs/team-plan.md` box ticked** (Plan needs T003 approvals, Built needs a green CI run). Add the `docs/evidence/ai-log.csv` row(s) for this work with the real checks, failures, corrections and human review (never invented). In the same PR tick the boxes in `docs/team-plan.md` that match the definitions there: Spec after the `review-spec` approval, Plan after T003, Built only with green CI and an evidence row; leave Dev unticked until it runs on the development deployment.
- [x] T035 Hand over: tell André (headers, `Idempotency-Key` reuse on retry, status codes, `OrderResponse`, types for `web/src/api/types.ts`), Ivo (the event and the lookup-only reconciliation; notifications may consume `core.v1.ticket.issued`) and Miguel's own 007 work (the `tickets` table and `order_id` unique key it extends) that the contract is merged, and link the PR. **Closed 2026-11-14:** the owner handed over through the team Discord chat; no written record of the message is kept in the repository.

---

## Dependencies and execution order

### Phase dependencies

- **Setup (Phase 1)**: T001 first; T002 and T003 any order. T003 gates merging `crates/contracts`, not drafting.
- **Foundational (Phase 2)**: needs Setup; blocks all stories. T004 to T005, T007 to T009 can run in parallel; T006 before T011; T010 needs T007 and T009; T011 needs T006 and T010.
- **US1 (Phase 3)**: needs Phase 2. T015 and T016 need T011; T017 needs T015 and T016; T018 needs T017.
- **US2 (Phase 4)**: needs US1 (it hardens the same handler and saga).
- **US3 (Phase 5)**: needs T016 (issue step) and T011; independent of US2's HTTP behaviour, so it can run in parallel with US2 once US1 is done.
- **US4 (Phase 6)**: needs T016; T028 edits the issue transaction, so do it after US3's tests exist to catch regressions.
- **Polish (Phase 7)**: needs the stories you intend to ship. T029 and T030 are parallel; T033 to T035 are last.

### User story dependencies

- **US1**: only Foundational.
- **US2**: extends US1's handler and saga.
- **US3**: reuses US1's issue step; shares no HTTP code with US2.
- **US4**: adds one call to US1's issue transaction.

### Parallel opportunities

- Foundational: T004, T005, T007, T008, T009 touch different files.
- Test-writing inside a story: T012, T013, T014; T019, T020; T023, T024.
- After US1: US2 and US3 on separate branches or people.
- Polish: T029 and T030.

### Parallel example: Foundational

```bash
Task: "Add purchase DTOs in crates/contracts/src/api.rs"                    # T004
Task: "Payment client and outcomes in services/core-api/src/purchase/payment.rs"   # T007
Task: "Fake provider in services/core-api/tests/common/fake_payment.rs"     # T008
Task: "PurchaseConfig in services/core-api/src/bootstrap.rs"                # T009
```

---

## Implementation strategy

### MVP first (User Story 1)

1. Phase 1 and 2; contract documents reviewed and approved (T003).
2. Phase 3. **Stop and validate**: approved and declined purchases, ticket list, access rules and
   privacy tests pass against the fake provider.
3. This alone unblocks 009b's purchase page and 007's ticket dependency.

### Incremental delivery

1. US1 -> merge as a draft PR stack above the documents branch.
2. US2 and US3 together are required before M2: without them a crash or retry can double charge
   or leave a paid order without a ticket (constitution IV).
3. US4 -> notifications (008) can then consume tickets.
4. Polish with the Compose scenario and CI evidence before ticking Built.

### Parallel team strategy

Miguel owns all tasks. If reviewers pair in, one can take US3 (reconciliation and crash tests)
while the other hardens US2, after US1 merges.

---

## Notes

- Constraint text in quotes comes from data-model.md; change the document first, then the task.
- A test that fails for the wrong reason (not the behaviour under test) does not count as red.
- Never weaken a test to make it pass; if provider behaviour differs from the 006b contract,
  fix the fake or raise it with Ivo.
- The provider ledger is durable (006b, #61): a task may claim reconciliation across a provider restart only with a real provider-restart check (quickstart scenario 16).
