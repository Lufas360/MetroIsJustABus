# Implementation Plan: QR Ticket Validation (API)

**Branch**: `007-qr-validation` | **Date**: 2026-11-16 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/007-qr-validation/spec.md`

**Status**: Draft. Not approved. The Plan box in `docs/team-plan.md` is ticked only after every
affected owner (below) approves. Nothing here is a stakeholder decision.

## Summary

A passenger fetches a signed QR token for a ticket they own; a validator device submits it; the
backend decides in one database transaction whether the ticket is acceptable and records the
answer. The token is `v1.<ticket id>.<issued at>.<HMAC-SHA256 signature>` (FR-23); it has no expiry
of its own, because validity is the ticket's: a single ride is valid for 60 minutes from its first
validation, with transfers allowed (FR-18). One locked ticket row serialises concurrent scans, so
exactly one is the first validation (FR-27). Every request carries an idempotency key scoped to
the validator, and its answer, including a rejection or a rescan, is stored, so a retry returns
the first answer (FR-25). A rescan on the same bus within 2 minutes is the same validation
(FR-26). Staff read the history and counts through two routes (FR-39). Per the owner's answers, an
administrator links a validator to a bus when registering it, and a later scan on another bus inside
the window is an accepted, recorded transfer. Decisions and alternatives: [research.md](research.md).

## Technical Context

**Language/Version**: Rust 1.93 (`rust-toolchain.toml`), edition 2024

**Primary Dependencies**: existing `axum`, `sqlx`, `tokio`, `serde`, `serde_json`, `chrono`,
`chrono-tz`, `hmac`, `sha2`, `uuid`, `tracing`; base64url from the existing encoder used by the
session and audit cursor code. No new crate.

**Storage**: PostgreSQL, `core` database, migration `0011_ticket_validation.sql`
([data-model.md](data-model.md)): two columns on `tickets`, one on `devices`, one new append-only
table `validations`; the existing `outbox` table for the event

**Testing**: `cargo test` for pure logic (token, decision function); `#[sqlx::test]` database tests
for atomicity, concurrency, idempotency, outage, append-only, paging and access; contract tests in
`crates/contracts`; `scripts/validation_e2e.py` for a real-process run ([quickstart.md](quickstart.md))

**Target Platform**: Linux containers via Compose (NFR-07)

**Project Type**: multi-service backend (existing workspace); the change is inside `core-api` and
`contracts`

**Performance Goals**: 95% of validations decided within 1 s (Q4, illustrative). One transaction with
about four statements, all on primary keys or the indexes in the data model. Not measured yet;
verified by feature 015 or recorded as `not measured`.

**Constraints**: online only (D-09); exactly one first validation under concurrency across several
`core-api` instances (no in-process lock); the validator's own clock never decides; no token,
account id or card data stored or logged; a notification or stream outage must not stop validation
(NFR-10); services start without the database (NFR-10); contract changes need the affected owners
(constitution III)

**Scale/Scope**: 100 passengers, 35 buses and their validators (NFR-12). A validation is one scan
per boarding passenger, so a bus stop can send a few validations per second per bus at peak;
concurrent scans of one ticket are rare and handled by the row lock.

## Constitution Check (constitution 1.2.0)

*GATE: before research. Re-checked after design below.*

| Principle | Check | Result |
| --- | --- | --- |
| I. Independent components | All state lives in `core-api`'s database; the validator and passenger web reach it only through the documented routes; notifications and the gateway neither read nor write validations | Pass |
| II. Traceability, honest status | Every QRV requirement cites an FR or NFR. Nothing claims the QR is safe against a copied screenshot (R15); the unused-ticket lifetime is an open decision, not an assumption hidden in code (D5) | Pass |
| III. Contract-first | [validation-api.md](contracts/validation-api.md) and [validation-events.md](contracts/validation-events.md) are written before code; the 002 device change is additive and optional so `AUTH_CONTRACT_VERSION` stays `1`; the stubs keep answering `501` naming FR-23, FR-04 and FR-39 until each handler lands; the producer side has contract tests, and the contracts crate also has consumer-style tests that read every JSON example in the contracts as a client would (T003, T004), so a renamed or dropped field fails before a client sees it; tests inside the validator application and passenger web arrive with those features and are listed in Complexity Tracking | Pass, with the client-side limit stated |
| IV. Failure-aware correctness | Ticket validity under concurrency (FR-27, SC-003), duplicate keys, a crash between decision and response, database outage, event-stream outage, rollback with no event, and the 60 and 120 second boundaries are each a named test ([quickstart.md](quickstart.md)). Occupancy does not read validations | Pass |
| V. Verified AI development | `ai-log.csv` row with the checks that actually ran; tests written before code and seen to fail; no secret, token or account id in logs or storage, checked by a scan test | Pass |
| Delivery: secrets not committed | `QR_SIGNING_SECRET` has a development default in code and Compose, refused in production, like `PURCHASE_FINGERPRINT_SECRET` and `AUDIT_FINGERPRINT_SECRET` | Same tension 002, 006 and 013 already justified |

*Re-check after design (2026-11-16)*: no new violations. Limits are stated in Complexity Tracking.

## Project Structure

### Documentation (this feature)

```text
specs/007-qr-validation/
├── spec.md
├── plan.md                      # this file
├── research.md                  # decisions R1 to R15
├── data-model.md                # migration 0011
├── quickstart.md                # test files and manual scenarios
├── contracts/
│   ├── validation-api.md        # QR route, validation, staff list and stats, device bus link
│   └── validation-events.md     # core.v1.ticket.validated
└── checklists/requirements.md
```

### Source code (repository root)

```text
crates/contracts/src/
├── validation.rs                # new: QrResponse, ValidationRequest, ValidationResponse, ValidationItem,
│                                #   ValidationPage, ValidationStats, kind and reason enums, limits
├── core_events.rs               # + TicketValidated
├── auth.rs                      # RegisterDeviceRequest and DeviceItem gain optional bus_id
└── lib.rs                       # pub mod validation
crates/contracts/tests/validation_contract.rs

services/core-api/
├── migrations/0011_ticket_validation.sql
└── src/
    ├── qr.rs                    # token sign and parse, secret type; pure and unit-tested
    ├── validation/              # new module
    │   ├── mod.rs               # handlers: qr, validate, list, stats
    │   ├── decide.rs            # the pure decision function (R5)
    │   └── store.rs             # the transaction: lock, decide, insert, outbox
    ├── devices.rs               # bus_id on registration and in the view
    ├── bootstrap.rs             # QR_SIGNING_SECRET; seed links validator-01 to bus-01
    ├── access.rs                # stubs replaced; stats row added
    └── lib.rs                   # mod qr; mod validation
services/core-api/tests/         # the files listed in quickstart.md
scripts/validation_e2e.py
compose.yaml, README.md          # QR_SIGNING_SECRET, the seed link, the new routes
specs/002-auth-roles-devices/contracts/access-matrix.md   # the stats row and the bus_id note
```

**Structure Decision**: a new `validation` module in `core-api` rather than growing `purchase`, so
the ticket-issuing saga (006) and the use of a ticket (007) stay separate; both read the `tickets`
table, and only 007 writes the two new ticket columns. The pure decision function is split out so
its exact boundaries are unit-tested without a database.

## Delivery order

1. **Contract first** (reviewable alone, unblocks Luís's validator UI and André's QR display):
   `contracts/validation.rs`, `TicketValidated`, the `bus_id` fields, and their contract tests.
   No database.
2. **Registry and token**: migration, `bus_id` on registration and in the view, the seed link,
   `QR_SIGNING_SECRET`, `qr.rs`, and the QR route. Satisfies QRV-001, 002, 008, 016.
3. **Validation**: `decide.rs`, `store.rs`, the validation route, the event. Tests first. Satisfies
   QRV-003 to 007, 009 to 012, 014, 015.
4. **Staff read side**: list and stats handlers, matrix row, `422` handling. Satisfies QRV-013.
5. **Verification**: access matrix tests, `validation_e2e.py`, README, Compose, evidence row, and
   the unticked boxes reported honestly.

Steps 1 to 5 can be separate stacked branches on `007-qr-validation`; step 1 may merge first. This
branch is stacked above `013-team-plan-tick`, which only changes documents, so it can be rebased
onto `main` once that merges.

## Decisions for the Plan gate

These are choices made while planning that the reviewers may overrule:

1. **HMAC-SHA256, verified only online** (R1, R2). A leaked secret lets someone mint tokens but a
   token only works for an existing ticket id.
2. **The bus link is checked in the write path, not by the database** (R10). A non-bus target is
   `422` at registration and a test covers it. Re-linking needs disabling and re-registering.
3. **A rescan within 2 minutes repeats an accepted answer even if the 60 minutes ended in between**
   (R5): at most 2 minutes past the window, same bus only.
4. **A new `GET /api/v1/admin/validations/stats` route** (R11), which is not in the access matrix.
5. **A never-validated single ride does not expire** (R4). The requirements do not say how long an
   unused ticket stays valid. The spec's Assumptions state this as pending a stakeholder answer, and T013
   tests it; a time limit would be a new decision.
6. **`voided_at` is added by this migration** (R9) and only read here; feature 010 writes it.
7. **Rescans and rejections are stored** (R6, R7, R13), with no retention rule and no per-device rate
   limit. A runaway validator is disabled by an administrator.
8. **The database clock decides** (R8); tests backdate rows instead of injecting a clock.
9. **Migration number.** `0009` follows `0008_stop_time_arrivals.sql` on `main` (renumbered from `0007` on 2026-12-04 after 004 took `0007` and 001b `0008`). If another feature's migration
   merges first, whichever merges second renumbers its file.

## Approvals needed (Plan gate)

| Owner | Reviews | Why |
| --- | --- | --- |
| Luís | `validation-api.md` request and response, the `403 validator_not_linked` and `503` handling | builds the validator application (FR-24, FR-28) and the admin validation pages (010) |
| André | the QR route and token response | builds the passenger QR display (009b) |
| Simão | `TicketValidated`, the migration, the `core-api` changes | co-owns `core-api` and the contracts crate; occupancy (012) must stay independent of this event |

Miguel owns 002 and 007, so the 002 contract owner's review of the `bus_id` addition is satisfied by
the author and by Simão as co-owner of `core-api`, as 013 did for its `SecurityEvent` change. Ivo is
not affected: notifications does not consume `TicketValidated`. The Plan box is ticked only after
these approvals are recorded in the PR description (the review-spec gate for `spec.md` is separate).

## Complexity Tracking

| Item | Why needed | Simpler alternative rejected because |
| --- | --- | --- |
| Rescans are stored as `rescan` rows (R7) | a retry of a rescan must return the first answer, even after the 2 minute edge (R6) | storing only accepted journeys makes a retried rescan recompute and possibly change |
| No retention or rate limit on rejected rows (R13) | statistics need rejections; access is limited to registered validators | a limit is a policy decision (A-05) the project has not made; stated, not hidden |
| Append-only by trigger, not by privilege | `core-api` connects as the table owner in Compose, so `REVOKE` would do nothing | same limit as `audit_log`: it stops application statements, not a database administrator |
| Symmetric secret, not a key pair (R1) | verification is online only | a key pair adds a crate and key handling for offline verification that D-09 excludes |
| Contract tests inside the validator application (Luís) and passenger web (André) are not part of this feature | those apps are separate features with their own owners; constitution III asks for consumer-side tests, and the shared example tests in `crates/contracts` are the part this feature can own | writing client tests here would edit other owners' code. Each owner adds a test of the same examples when their feature lands; the Plan gate may overrule |
| Copied QR codes are not stopped (R15) | rotating tokens are a stretch goal | stated as a limit in the spec |
