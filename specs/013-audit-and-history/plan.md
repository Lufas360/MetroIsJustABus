# Implementation Plan: Audit Log and History Views

**Branch**: `013-audit-and-history` | **Date**: 2026-11-12 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/013-audit-and-history/spec.md`

**Status**: Draft. Not approved. The Plan box in `docs/team-plan.md` is ticked only after every
affected owner (below) approves. Nothing here is a stakeholder decision.

## Summary

Persist the security events that feature 002 already emits, in the same transaction as each
change, into one append-only `audit_log` table, and give administrators a filterable, pageable
read route (`GET /api/v1/admin/audit`, reserved in the 002 access matrix). The write side is a
second implementation of the existing `SecurityEventSink`, so the emit sites in `accounts.rs` and
`devices.rs` keep their shape; the event gains optional before/after values, a staff-only network
address and one new kind for rate-limited sign-ins. Failed sign-ins store a keyed fingerprint of
the attempted email, never the typed text. Operator and passenger history is not built here: each
producing feature exposes its own, and 013 adds a test that checks the access class of each as it
lands. Decisions and alternatives are in [research.md](research.md).

## Technical Context

**Language/Version**: Rust 1.93 (`rust-toolchain.toml`), edition 2024

**Primary Dependencies**: existing `axum`, `sqlx`, `tokio`, `serde`, `serde_json`, `chrono`,
`chrono-tz`, `hmac`, `sha2`, `uuid`, `tracing`. No new crate.

**Storage**: PostgreSQL, `core` database, migration `0006_audit_log.sql`
([data-model.md](data-model.md)); no new store

**Testing**: `cargo test` for pure logic; `#[sqlx::test]` database tests for atomicity, append-only,
paging, throttling and access (one throwaway database each, already run by `ci.yml`);
`tests/test_services.py` for the anonymous refusal; contract tests in `crates/contracts`

**Target Platform**: Linux containers via Compose (NFR-07)

**Project Type**: multi-service backend (existing workspace); the change is inside `core-api` and
`contracts`

**Performance Goals**: first page of the log within 500 ms at the 95th percentile with 100,000
rows (SC-002, NFR-12). The audited write adds one `INSERT` to an existing transaction. Sign-in
and staff actions are not on the validation path. Not measured yet.

**Constraints**: audited actions fail closed when the entry cannot be stored (AUD-004), except the
throttled refusal, which is refused either way (research R7); no secret and no typed email in any
stored field; services start without the database (NFR-10); contract changes need the affected
owners (constitution III)

**Scale/Scope**: 100 passengers, 35 buses plus validators (NFR-12); one `core-api` instance (the
in-memory limiter already relies on it). Entries grow with human and device actions plus one
throttled row per fingerprint per 15 minutes.

## Constitution Check (constitution 1.2.0)

*GATE: before research. Re-checked after design below.*

| Principle | Check | Result |
| --- | --- | --- |
| I. Independent components | The log lives in `core-api`'s own database and is read only through its own route. Notifications, the gateway and passenger web neither read nor write it and need no schema from it | Pass |
| II. Traceability, honest status | Every AUD requirement cites FR-41 or FR-46 (plus FR-43, NFR-11, D-13, A-05). Nothing claims tamper-proofing: the trigger limit is stated (R4). Story 4 reports pending producers as pending | Pass |
| III. Contract-first | [audit-events.md](contracts/audit-events.md) and [audit-api.md](contracts/audit-api.md) are written before code; `SecurityEvent` additions are optional and `AUTH_CONTRACT_VERSION` stays `1` with the reason recorded (R2); the stub route keeps returning `501` naming FR-41 until the handler lands; services use `crates/platform` | Pass |
| IV. Failure-aware correctness | Atomicity and rollback, concurrent actions (SC-006), idempotent repeats, paging under concurrent inserts, restart between change and response, database outage, throttled-flood dedupe and its restart case are each a named test ([quickstart.md](quickstart.md)). The documented exception to fail-closed is justified in R7 | Pass |
| V. Verified AI development | `ai-log.csv` row with the checks that actually ran; secrets and typed emails excluded by construction and by a scan test (SC-003) | Pass |
| Delivery: secrets not committed | `AUDIT_FINGERPRINT_SECRET` has a development default in code and Compose, refused in production, like `PURCHASE_FINGERPRINT_SECRET` | Same tension 002 and 006 already justified |

*Re-check after design (2026-11-12)*: no new violations. Two limits are stated rather than
hidden, in Complexity Tracking.

## Project Structure

### Documentation (this feature)

```text
specs/013-audit-and-history/
├── spec.md
├── plan.md                      # this file
├── research.md                  # decisions R1..R13
├── data-model.md                # audit_log, triggers, rows by kind
├── quickstart.md                # automated and manual validation
├── checklists/requirements.md
└── contracts/
    ├── audit-events.md          # SecurityEvent additions, per-kind values, producer rules
    └── audit-api.md             # GET /api/v1/admin/audit
```

`tasks.md` is produced by `/speckit-tasks`.

### Source code (repository root)

```text
crates/contracts/src/auth.rs             # CHANGE: SecurityEvent gains before, after, address;
                                         #   kind sign_in_throttled; per-kind constructors;
                                         #   with_address(role, address)
crates/contracts/src/audit.rs            # NEW: AuditEntryItem, AuditActor, AuditSubject, AuditPage
crates/contracts/src/lib.rs              # add `pub mod audit;`
crates/contracts/tests/                  # CHANGE: old event shape still deserialises; new shapes
services/core-api/migrations/0006_audit_log.sql   # NEW: table, indexes, triggers, checks
services/core-api/src/audit.rs           # NEW: PgAuditSink, fingerprint, list handler, cursor,
                                         #   filter parsing, throttled gate
services/core-api/src/security_events.rs # CHANGE: emit takes an event built by a constructor;
                                         #   LogSink prints the keyed fingerprint
services/core-api/src/accounts.rs        # CHANGE: emit sites use constructors; failed sign-in
                                         #   passes the fingerprint and the account if known;
                                         #   throttled branch records once per bucket
services/core-api/src/devices.rs         # CHANGE: emit sites use constructors, take HeaderMap
services/core-api/src/bootstrap.rs       # CHANGE: AUDIT_FINGERPRINT_SECRET (default, minimum
                                         #   length, production guard); first administrator emits
                                         #   account_created with actor kind system
services/core-api/src/lib.rs             # CHANGE: AppState::new uses PgAuditSink
services/core-api/src/access.rs          # CHANGE: replace the 501 stub for the audit route
services/core-api/tests/                 # NEW: audit_write, audit_privacy, audit_throttle,
                                         #   audit_append_only, audit_read, audit_access,
                                         #   history_visibility
compose.yaml                             # CHANGE: AUDIT_FINGERPRINT_SECRET for core-api
README.md                                # CHANGE: env table row; audit log section
specs/002-auth-roles-devices/contracts/identity-contract.md   # CHANGE: SecurityEvent section
                                         #   points to audit-events.md
docs/team-plan.md                        # CHANGE in the delivering PRs: tick boxes
docs/evidence/ai-log.csv                 # ROW per PR
tests/test_services.py                   # CHANGE: anonymous refusal of the audit route
```

**Not changed by 013**: `telemetry-gateway`, `notifications`, `passenger-web`; the other
features' history routes (006, 007, 008, 004, 005); the admin console page (010).

**Structure Decision**: add one module and one migration to the existing `core-api`, extend the
existing `contracts` event type, add one DTO module. No new crate, service or store.

## Delivery order

1. **Contract first** (reviewable on its own, unblocks 010's page design): `SecurityEvent`
   additions with constructors, `contracts/audit.rs`, and their contract tests. No database.
2. **Write side**: migration, `PgAuditSink`, fingerprint and secret, emit sites moved to
   constructors, address handling, throttled branch. Atomicity, privacy, throttle and
   append-only tests. This satisfies AUD-001 to AUD-006, 011 to 015.
3. **Read side**: list handler replacing the `501` stub, filters, cursor, Lisbon time, access and
   read tests. This satisfies AUD-007 to AUD-009.
4. **Verification**: `history_visibility.rs`, README, Compose, 002 contract pointer, evidence row.

Steps 1 to 4 can be separate stacked branches on `013-audit-and-history`; step 1 may merge first.
Later features add their own kinds by the rule in
[audit-events.md](contracts/audit-events.md).

## Decisions for the Plan gate

These are choices made while planning that the reviewers may overrule:

1. **Seeded development identities are not audited.** They exist only when
   `SEED_DEV_IDENTITIES=true` (local and development). AUD-002 says account creation is audited;
   this is a stated exception for fixtures. The first administrator created at start-up in
   production-like environments *is* audited, with actor kind `system`.
2. **Throttled refusals are not fail-closed on their entry** (R7): the caller gets `429` either
   way, a failure to store is logged.
3. **`AUTH_CONTRACT_VERSION` stays `1`** (R2): it is stamped into session tokens.
4. **Passwords carry no before/after value** (R11): the entry shows that it changed, who did it and
   to whom.
5. **No search by typed email** (R6): the fingerprint is copied from an entry.
6. **Display time is computed by the server** (R9), the same pair of fields 001 uses.
7. **Migration number.** `0006` assumes the 006 stack (`0005_ticket_purchase.sql`, PRs #44 and
   #45) merges first. This branch starts from `main`, which does not yet have `0005`. Whichever
   merges second renumbers its file before merging; the data model does not depend on the number.

## Approvals needed (Plan gate)

| Owner | Reviews | Why |
| --- | --- | --- |
| Simão | `SecurityEvent` additions, `audit-events.md`, the migration, the `core-api` changes | co-owns `core-api` and the contracts crate |
| Luís | `audit-api.md` response and filters | builds the administrator audit page in the admin console (010) |

Miguel owns 002 and 013, so the 002 contract owner's review of the `SecurityEvent` change is
satisfied by the author and by Simão as co-owner of `core-api`. Ivo and André are not affected:
neither the notifications service nor passenger web reads the log.

## Complexity Tracking

| Item | Why needed | Simpler alternative rejected because |
| --- | --- | --- |
| Append-only is enforced by triggers, not by database privileges (R4) | `core-api` connects as the table owner in Compose, so `REVOKE` would do nothing | A separate least-privilege role is a deployment change for all of `core-api`, out of scope. The limit is stated: the guard stops application statements, not a database administrator |
| Permanent network addresses for staff actions (AUD-015) | Investigating a stolen staff credential needs the origin | Storing none loses that; storing all addresses was rejected in clarification. Staff only, administrators read it, and A-05 means a real retention and data-protection policy is documented, not implemented |
| In-memory gate plus a unique database key for throttled entries (R7) | Keeps an attack from becoming one write per request and stays correct across restarts | In-memory only is wrong after a restart; database only costs a write per refused request |
| Development default for `AUDIT_FINGERPRINT_SECRET` | Local runs must work without setup | Same tension as the session and purchase secrets; refused when `APP_ENV=production` |
