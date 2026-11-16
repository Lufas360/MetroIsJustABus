# Research: Audit Log and History Views

Decisions for [plan.md](plan.md). Every decision is a proposal until the Plan gate approves it.
Facts about existing code were read from the repository on 2026-11-12.

## R1. Persist through the existing sink, in the caller's transaction

- **Decision**: add `PgAuditSink` implementing the existing `SecurityEventSink`
  (`services/core-api/src/security_events.rs`), and make it the default in `AppState::new`
  in place of `LogSink`. It runs one `INSERT` on the `&mut PgConnection` it is given, then
  writes the same `tracing` line `LogSink` writes today (ids only).
- **Rationale**: 002 R10 built the seam for this. The emit sites in `accounts.rs` and
  `devices.rs` already run inside the transaction of the change, so AUD-003 and AUD-004 hold
  by construction: if the `INSERT` fails the handler's transaction aborts and the handler
  already returns `database_unavailable`.
- **Alternatives**: an insert written by hand in every handler (duplicates the rules, drifts);
  database triggers on `accounts` and `devices` (cannot know the actor or the address);
  events over NATS (not transactional with the change, 002 R10 rejected it).

## R2. Typed event details, no free-form values from handlers

- **Decision**: `SecurityEvent` gains optional `before`, `after` and `address` fields and the
  kind `sign_in_throttled`. `before` and `after` are built only by constructors named for the
  kind (for example `SecurityEvent::account_disabled(...)`), each of which fixes the shape in
  [contracts/audit-events.md](contracts/audit-events.md). A handler cannot pass an arbitrary
  JSON value.
- **Rationale**: AUD-006 is easiest to guarantee when the set of possible values is closed.
  A passwords-and-keys scan (SC-003) then checks a short, known list of shapes.
- **Alternatives**: `serde_json::Value` supplied by handlers (any secret can slip in);
  recording whole rows (includes `password_hash` and `key_hash`).
- **Dependency**: `serde_json` moves from `dev-dependencies` to `dependencies` of `contracts`
  (already in the workspace and in `Cargo.lock`; no crypto), because `before` and `after` are
  JSON values.
- **Contract version**: `AUTH_CONTRACT_VERSION` is **not** bumped. The constant is stamped into
  every session token (`SessionClaims.ver`), so a bump would invalidate sessions and is a
  consumer-visible change. The additions are optional fields and one new kind, and
  `SecurityEvent` is consumed only inside `core-api`. The change is still reviewed by the 002
  and `core-api` owners (constitution III).

## R3. Fingerprint of the attempted email (AUD-013)

- **Decision**: `email#` + first 16 bytes (32 hex characters) of
  `HMAC-SHA256(AUDIT_FINGERPRINT_SECRET, limiter_key)`, where `limiter_key` is the existing
  trimmed, lower-cased, length-bounded email (`accounts.rs::limiter_key`). The sign-in handler
  computes it and passes it as the event's actor, so the typed text never reaches the sink.
- **Rationale**: a keyed hash cannot be reversed or matched against a list of known emails by
  anyone without the key, unlike the 6-byte unkeyed SHA-256 `LogSink` uses today. The same email
  always gives the same value, so administrators can group attempts. Truncation to 128 bits
  keeps collisions negligible at this scale.
- **Secret**: `AUDIT_FINGERPRINT_SECRET`, same handling as `PURCHASE_FINGERPRINT_SECRET`
  (`bootstrap.rs`): a development default, minimum length 32 bytes, startup refuses the default
  when `APP_ENV=production`, supplied through Compose and CI secrets. It must differ from the
  other secrets.
- **Limits**: rotating the secret splits the grouping at the rotation. Accepted; the log is not
  rewritten (R4).
- **Alternatives**: plain SHA-256 (guessable for common emails); storing the email (rejected by
  the 2026-11-12 clarification); storing nothing (loses grouping).
- **LogSink**: its existing short unkeyed hash is replaced by the keyed fingerprint, so the log
  line and the audit row agree.

## R4. Append-only (AUD-005)

- **Decision**: a row-level `BEFORE UPDATE OR DELETE` trigger and a statement-level
  `BEFORE TRUNCATE` trigger on `audit_log` that raise an exception. No application route
  updates or deletes entries.
- **Rationale**: the guard holds for any statement the application connection can send, which is
  what SC-004 tests.
- **Honest limit**: `core-api` connects as the table owner in Compose, and an owner can drop a
  trigger or the table. The trigger stops application bugs and application-level statements; it
  is not protection against someone with database administrator rights. A separate least-privilege
  role for `core-api` would close part of that gap and is out of scope; the plan records it as a
  known limit and does not claim tamper-proofing.
- **Alternatives**: `REVOKE UPDATE, DELETE` (ineffective for the owner); hash chaining of rows
  (detects tampering but is more than FR-41 asks, and needs serialised inserts that would slow
  every audited action).

## R5. Ordering and paging (AUD-007)

- **Decision**: rows get an identity `id`; the list is ordered by `id` descending; the cursor is
  the last `id` returned, encoded opaquely; page size `limit` 1 to 200, default 50.
- **Rationale**: keyset paging on a unique, indexed key does not skip or repeat rows when new
  rows are added at the top, unlike offset paging.
- **Known caveat**: identity values are assigned at insert but become visible at commit. A
  transaction that inserted id 97 and commits after a reader already passed it can be missed by
  a traversal already in progress. Such a row is a new entry arriving, not an existing one being
  skipped, and entry transactions are a single insert. The concurrency test asserts no repeats
  and no gaps among entries committed before the traversal began.
- **Alternatives**: order by `occurred_at` (not unique, needs a tiebreaker anyway); offset paging
  (skips and repeats under inserts).

## R6. Filters and indexes (AUD-007)

- **Decision**: query parameters `actor`, `kind`, `subject`, `from`, `to`, `limit`, `cursor`.
  `actor` and `subject` are exact matches on the stored id (account uuid, device id, key uuid,
  or an `email#` fingerprint). `from` is inclusive and `to` exclusive, both RFC 3339 with an
  offset. Btree indexes on `(actor_id, id DESC)`, `(subject_id, id DESC)`, `(kind, id DESC)` and
  `(occurred_at)`.
- **Rationale**: exact match is testable and index-friendly. 100,000 rows (SC-002) is small for
  these indexes.
- **Not included**: searching by typed email. An administrator copies the fingerprint from an
  entry instead. Adding it later is a new optional parameter.

## R7. Throttled sign-ins, once per window (AUD-014)

- **Decision**: define the throttling window as the epoch-aligned bucket of the limiter window
  (`DEFAULT_WINDOW_SECONDS`, 15 minutes). The first throttled refusal for a fingerprint in a
  bucket inserts `sign_in_throttled` with `dedupe_key = "throttled:{fingerprint}:{bucket}"`; the
  column is unique and the insert uses `ON CONFLICT DO NOTHING`. A small in-memory map of the
  last bucket seen per fingerprint (bounded, same cap idea as the limiter) stops repeated
  refusals from reaching the database at all.
- **Rationale**: the limiter is a sliding window and has no boundary of its own, so a fixed
  bucket is the simplest definition that is testable. The unique key keeps the rule correct
  across restarts and concurrent requests; the memory map is only there so an attack does not
  turn into one database write per request.
- **Failure behaviour**: a throttled request is refused with `429` whether or not its entry could
  be stored. The refusal is the safe outcome, so AUD-004 ("the action does not take effect") is
  met trivially; a failure to store is logged as an error. This is the one audited path that is
  not fail-closed on the entry, and the spec's AUD-004 wording is satisfied because nothing
  takes effect.
- **Edge**: an attacker blocked across a bucket boundary produces two entries. Accepted.
- **Alternatives**: record every refusal (flood, rejected in clarification); in-memory only
  (lost on restart, wrong with two instances).

## R8. Network address on staff entries only (AUD-015)

- **Decision**: the address comes from the existing `client_address(&headers)`, which reads the
  last `X-Forwarded-For` value that nginx overwrites (002 plan). It is attached only through
  `SecurityEvent::with_address(address)`, which drops the address unless the event's `actor_role`
  is operator or admin. The table also enforces it:
  `CHECK (address IS NULL OR actor_role IN ('operator', 'admin'))`. An address equal to
  `unknown` is stored as absent.
- **Rationale**: the privacy rule is enforced in the type and again in the database, so a new
  emit site cannot break it by forgetting.
- **Consequence**: admin handlers that do not read headers today (staff and device routes) take
  a `HeaderMap`; the staff sign-in path attaches the address after it learns the role.
- **Alternative**: a middleware that puts the address in request extensions. Rejected as
  indirect; the handlers already have the same information.

## R9. Display time (AUD-009)

- **Decision**: store `timestamptz` (UTC). Each item in the response carries `occurred_at` (UTC,
  RFC 3339) and `occurred_at_local` (RFC 3339 with the Europe/Lisbon offset), the same pair of
  fields 001 uses (`crates/contracts/src/network.rs`, NET-014), using `chrono-tz`, already a
  dependency.
- **Rationale**: the server converts once, the admin console (010) does not repeat the daylight
  saving rules, and a test can assert both sides of a changeover.
- **Alternative**: UTC only and let the console convert. Rejected: the spec's scenario says
  times are shown in Lisbon time and this keeps one tested implementation.

## R10. Actors, subjects and what the log shows

- **Decision**: an entry stores `actor_kind` (`account`, `device`, `email_fingerprint`,
  `system`), `actor_id`, and a snapshot `actor_role`. The read response adds a `label` by
  joining at read time: the email for staff accounts, the device name for devices, none for
  passengers and fingerprints. Accounts and devices are never deleted (only `disabled_at`), so
  the join always resolves and AUD "entries keep identifying who" holds without copying
  personal data into the log.
- **`system` actor**: the bootstrap that creates the first administrator today emits no event.
  It will emit `account_created` with actor kind `system`. The seeded development identities
  (`SEED_DEV_IDENTITIES`, local and development only) are not audited and the quickstart says
  so. See "Decisions for the Plan gate" in the plan.
- **Alternatives**: copy the email into every entry (spreads personal data into a permanent
  table); show ids only (an administrator cannot read the page).

## R11. Per-kind values (AUD-001, AUD-006)

- **Decision**: values are limited to those in [contracts/audit-events.md](contracts/audit-events.md).
  Password changes carry no values at all (before and after are both absent), because the value
  is a secret; the entry records that the change happened, who made it and to which account.
  A size cap of 4096 bytes per JSON value is a `CHECK` on the table.
- **Rationale**: FR-41 asks for before and after values of staff changes; for secrets the honest
  record is that the value changed and nothing more (constitution V).

## R12. Story 4 is verification, not new routes

- **Decision**: add `services/core-api/tests/history_visibility.rs`. It reads the access table
  (`access.rs::TABLE`) and, for each producer of history (tickets 006, validations 007,
  notifications 008, delays and disruptions 004 and 005), asserts the access class FR-46 needs.
  Routes that still return `501` are printed as `pending` and counted separately, so a pending
  feature is never reported as passing. Two-passenger isolation for tickets already exists in
  `own_data.rs` and `purchase_access.rs`; the new file references it rather than copying it.
- **Rationale**: the 2026-11-12 clarification gave 013 the check, not the routes. The test file
  grows as 007 and 008 land, and each of those PRs flips its row from pending to checked.
- **Alternative**: a duplicate history API in 013, rejected in the clarification.

## R13. Where the tests run

- **Pure logic** (fingerprint, `with_address`, per-kind constructors, cursor encoding, bucket
  arithmetic, filter parsing): `cargo test`, no services.
- **Database-backed** (same-transaction, rollback, append-only, paging under concurrent inserts,
  throttled dedupe, access): the existing core-api integration tests use `#[sqlx::test]`, one
  throwaway database per test (`tests/common/mod.rs`), and `ci.yml` runs them in
  `cargo test --workspace --locked`. 013 follows that approach. The evidence row reports what
  actually ran locally; a CI result is claimed only from a real run.
- **Process level**: `tests/test_services.py` gets one check that `GET /api/v1/admin/audit`
  refuses an anonymous caller, as it does for other protected routes.
