# Quickstart: validating Audit Log and History Views

Runnable checks for [spec.md](spec.md). Nothing here has been run yet: the feature is not built.
When it is, record what actually ran in the `ai-log.csv` row and mark anything blocked by the
environment as unverified.

## Prerequisites

- Rust toolchain from `rust-toolchain.toml`, PostgreSQL reachable for `#[sqlx::test]` (as for the
  other core-api database tests, see the README), or Docker Compose for the manual scenarios.
- Manual scenarios: `docker compose up` with the development defaults. `$CORE` is
  `http://127.0.0.1:8080`. Development identities are in the 002
  [identity contract](../002-auth-roles-devices/contracts/identity-contract.md)
  (`admin@metro.test` and `operator@metro.test`). `$ADMIN` and `$OPERATOR` below are bearer
  tokens from `POST $CORE/api/v1/auth/login`.
- Seeded development identities are created at startup without audit entries; the log starts with
  the first action you take.

## Automated

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked            # unit, doc and #[sqlx::test] tests
python3 -m unittest discover -s tests -v   # process-level checks
```

Targeted files, one per spec story:

| Test file (core-api) | Proves |
| --- | --- |
| `tests/audit_write.rs` | one entry per audited action (SC-001); rollback leaves none; a failing sink aborts the action with `database_unavailable`; idempotent repeat writes one entry; 20 concurrent actions give exactly 20 entries (SC-006) |
| `tests/audit_privacy.rs` | scan of every stored row for the development passwords, device keys, hashes, tokens and the typed email finds nothing (SC-003); address stored for staff entries only, and the table refuses an address on a passenger row |
| `tests/audit_throttle.rs` | many attempts at one email give one `sign_in_throttled` row per bucket plus one `sign_in_failed` per checked attempt; same fingerprint for `A@B.C` and ` a@b.c `; password pasted into the email field is not stored |
| `tests/audit_append_only.rs` | `UPDATE`, `DELETE` and `TRUNCATE` on `audit_log` fail and leave rows unchanged (SC-004) |
| `tests/audit_read.rs` | filters alone and combined, newest first, paging with no gaps or repeats while another task inserts, Lisbon offsets on both sides of a daylight-saving change, `422` on bad filters, empty result is `200`, 100,000-row first page within 500 ms at the 95th percentile (SC-002) |
| `tests/audit_access.rs` | operator, passenger, bus device, validator device and anonymous callers are refused with the right `401` or `403` and no body detail (SC-005) |
| `tests/history_visibility.rs` | access class of each history-producing route, with routes still `501` listed as `pending`, never as passed (Story 4) |
| `crates/contracts/tests/` | `SecurityEvent` still deserialises the old shape; new fields are omitted when absent; `sign_in_throttled` name; `AuditPage` shape |
| unit tests in `security_events.rs`, `audit.rs` | fingerprint, `with_address`, per-kind constructors, cursor round trip, bucket arithmetic |

## Manual scenarios (against Compose)

`python3 scripts/audit_e2e.py` runs scenarios 1 to 5 against a running `core-api` (`CORE_URL`
overrides the address) and exits non-zero on any failed check. Scenarios 6 and 7 need database
access and are run by hand, as below.

1. **Staff change is recorded (Story 1).** As admin, `POST $CORE/api/v1/admin/devices` to register
   `bus-09`, issue a key, revoke it. Then
   `GET $CORE/api/v1/admin/audit?subject=bus-09` shows the registration and the key issue with
   `after` values, and the revoke appears under `subject=<key id>`. Every row names the admin,
   carries an `address`, and none contains the key.
2. **Rollback leaves nothing (Story 1).** Register a device whose id already exists. The call is a
   `409` and `GET .../audit?subject=<that id>` shows only the original registration.
3. **Failed and throttled sign-ins (Story 1, AUD-013, AUD-014).** Send six wrong-password logins for
   one email, then ten more. The log has five `sign_in_failed` rows, one `sign_in_throttled` row,
   all with the same `email#...` actor, no address, and no trace of the typed text.
   `GET .../audit?actor=<that fingerprint>` returns exactly those.
4. **Filters and paging (Story 2).** Create at least 60 entries, then page with `limit=20` until
   `next_cursor` is absent and count the ids: no repeats, no gaps. Add `from` and `to` around one
   action and confirm only it matches; confirm `occurred_at_local` shows the Lisbon offset.
5. **Access (Story 2).** Repeat the first call with `$OPERATOR`, a passenger token, a device key
   and no token. Each is refused; none reveals whether entries exist.
6. **Append-only (Story 3).** In `psql` against the `core` database,
   `UPDATE audit_log SET kind = 'x';`, `DELETE FROM audit_log;` and `TRUNCATE audit_log;` each fail
   with an AUD-005 message. This runs as the table owner, which can still drop the trigger; the
   plan records that limit (research R4).
7. **Outage (edge case, NFR-10).** With a valid administrator session in hand, stop the `core`
   database and attempt a staff change (`POST /api/v1/admin/devices`): it is refused with `503`
   `database_unavailable`, and after the database returns `GET .../audit?subject=<that id>` shows
   no entry for the refused attempt. Repeat the change: it succeeds and exactly one entry exists.
   Routes that read the database, including the public schedule routes, also answer `503` while
   it is down; that is feature 001's behaviour and 013 does not change it. NFR-10 is about
   notifications, telemetry and payment being down, not the core database. Any step that cannot be
   shown this way is reported as unverified.

## Expected evidence

An `ai-log.csv` row for each AI task, naming the checks above that actually ran, the failures
found and the human review. Success criteria SC-001 to SC-006 are ticked in the spec's tasks only
from real test output.
