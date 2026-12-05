# Research: QR Ticket Validation (API)

Decisions for [plan.md](plan.md). Each is a proposal for the Plan gate, not a stakeholder
decision. Findings about the code were read in `services/core-api` and `crates/contracts` on
2026-11-16; nothing here was run.

## R1. A symmetric HMAC signature, not a public-key signature

- **Decision**: the QR token is signed with HMAC-SHA256 under a secret held by `core-api`.
- **Rationale**: validation is online only (FR-25, D-09), so the validator never verifies a
  token itself; the backend both signs (QR route) and verifies (validation route). A public key
  would only matter for offline verification, which is out of scope. `hmac` and `sha2` are already
  dependencies (006 and 013 use them for fingerprints), so no new crate.
- **Alternatives**: Ed25519 (new crate, key pair handling, no benefit while verification stays
  online); a random opaque id looked up in the database (no signature, so FR-23 "reject unsigned or
  tampered tokens" would be a lookup miss, not a signature check, and a guessable id space is
  untested).
- **Limit stated**: whoever holds the secret can mint tokens. A leaked secret means every future
  ticket id can be forged; ticket ids are random UUIDs, so a forged token still needs an existing
  ticket to be accepted (R5).

## R2. Token format

- **Decision**: `v1.<ticket_id>.<issued_at>.<signature>` where `ticket_id` is the lowercase hyphenated
  UUID, `issued_at` is the ticket's issue time in whole Unix seconds (decimal), and `signature`
  is the unpadded base64url of `HMAC-SHA256(secret, "v1." + ticket_id + "." + issued_at)`. The
  signature is compared in constant time. A token longer than 256 bytes, with a different
  number of parts, an unknown version, a non-UUID id or a non-numeric time is `invalid` without a
  database call.
- **Rationale**: FR-23 names exactly these three fields. A version prefix lets rotating tokens (a
  stretch goal) change the format without confusing old clients. Text with dots is short enough for
  a QR code of moderate density (about 120 characters).
- **Check against the database**: after the signature verifies, the ticket is loaded and its
  stored `issued_at` (truncated to seconds) must equal the token's, or the result is `invalid`.
  This makes the signed time meaningful instead of decorative.
- **Alternatives**: a JWT (header and algorithm field add the classic algorithm-confusion
  surface for no gain); JSON in the QR (longer, no benefit).

## R3. Signing secret

- **Decision**: `QR_SIGNING_SECRET`, at least 32 bytes, a development default in code and Compose,
  refused when `APP_ENV=production`, held in the same config struct as the two fingerprint
  secrets. Never logged; a rejected token is never logged in full (QRV-015).
- **Rationale**: the established pattern (002, 006, 013), with the same stated tension about a
  committed development default.
- **Rotation**: out of scope. A changed secret makes every old token `invalid`; passengers fetch a
  new token from the QR route. A rotation window with two secrets is future work (also needed for
  rotating tokens).

## R4. The token has no lifetime of its own

- **Decision**: the signed token carries no expiry. Validity comes from the ticket's state (R5).
- **Rationale**: FR-18 gives a single ride 60 minutes from its first validation, and the clarification
  confirmed it. A token expiry would make an unused ticket unusable after some minutes, which the
  requirements do not say. The 60 minutes and the unused ticket's own lifetime are different things.
- **Open (not decided by any requirement)**: how long an issued but never validated single ride
  stays usable. The plan assumes it does not expire before first use. A retention or expiry rule
  needs the owner's answer; it is a Plan gate decision (D5 in plan.md).

## R5. One transaction decides, one locked row serialises

- **Decision**: a validation runs in a single database transaction that locks the ticket row
  (`SELECT ... FOR UPDATE`), decides using the database clock, writes the validation row and the
  outbox event, and commits. The first validation is the statement that moves
  `first_validated_at` from `NULL` to the decision time; only the transaction that holds the lock
  can do so.
- **Rationale**: this is the simplest thing that gives exactly one first validation under
  concurrency (QRV-009, FR-27) without application locks, and it works across several `core-api`
  instances. Concurrent requests for one ticket queue on the row; each sees the result of the one
  before. A request for a different ticket is not blocked.
- **Decision order** (a pure function of the stored state and the clock, unit-tested at its
  boundaries):
  1. signature, then the ticket row; a missing ticket is `unknown`, a stored time that differs
     from the token is `invalid`
  2. a voided ticket is `used`
  3. `first_validated_at` is `NULL`: set it, `first`, accepted, window until now + 60 minutes
  4. an accepted `first` or `transfer` record exists for this ticket on this bus less than 120 s
     ago: `rescan` of that record, accepted (the same validation, QRV-010)
  5. now is at or after `first_validated_at` + 60 minutes: `expired`
  6. otherwise `transfer`, accepted, window unchanged (QRV-009)
- **Order of 4 and 5 is a choice**: a rescan within 2 minutes repeats an accepted result even if the
  60 minutes ended in between, because the first answer was accepted and FR-26 says a rescan is the
  same validation. The extra acceptance is at most 2 minutes past the window and only on the same
  bus. D3 in the plan asks the reviewers to confirm it.
- **Alternatives**: an application mutex per ticket (breaks with two instances); optimistic
  `UPDATE ... WHERE first_validated_at IS NULL` alone (decides the first validation but not the
  idempotent record, so a crash between the two statements loses the record); `SERIALIZABLE`
  isolation (more retries, the same outcome).

## R6. Idempotency scope and the stored result

- **Decision**: the key is a UUID in the `Idempotency-Key` header (same header as 006, same
  validation rules), scoped to the validator device: `UNIQUE (validator_id, idempotency_key)`.
  Every decided validation, including rejections and rescans, is stored with a keyed fingerprint
  of the submitted token string (`HMAC-SHA256(secret, token)`), never the token. A repeat with the
  same key and fingerprint returns the stored result; the same key with a different fingerprint is
  `409 idempotency_conflict`.
- **Race**: the insert uses `ON CONFLICT (validator_id, idempotency_key) DO NOTHING RETURNING`.
  If no row comes back, a concurrent request with the same key committed first: this transaction
  rolls back (so its ticket update is undone) and answers with the stored row. This gives QRV-012.
- **Rationale**: scoping to the device stops two validators colliding on a UUID and stops one
  validator reading another's result. Storing rescans and rejections under their keys is what makes
  a retry after the 2-minute edge return the first answer instead of a new one (a retry is not a
  new scan).
- **Alternatives**: a global key (collision across devices); recording only accepted validations
  (a retried rejection or rescan would be recomputed and could change).

## R7. Rescans are stored but are not journeys

- **Decision**: a `rescan` row references the validation it repeats (`of_validation_id`). The
  history lists it, and statistics count `first` plus `transfer` as journeys and rescans separately.
  QRV-005 ("each successful validation recorded") and QRV-010 ("no new record of a journey") are both
  met: the rescan is recorded as an attempt, not as a journey.
- **Alternatives**: no row for a rescan (loses the retry guarantee of R6).

## R8. The database clock decides

- **Decision**: all window arithmetic and `occurred_at` use `clock_timestamp()` read after the row
  lock is held, not the validator's clock (spec edge case) and not the application's. One clock
  serves every `core-api` instance.
- **Testing**: no clock injection. Integration tests backdate `first_validated_at` and
  `occurred_at` in SQL to reach 59:59 and 60:01; the exact boundary is covered by a unit test of the
  pure decision function, which takes `now` as an argument.
- **Alternatives**: `now()` (transaction start time; earlier than the lock acquisition, so a queued
  request would decide on a stale time); an injected application clock (more code, and clock skew
  between instances).

## R9. A void column so `used` is reachable

- **Decision**: add `voided_at timestamptz NULL` to `tickets`, checked by the validation. Setting
  it is feature 010 (FR-38); 007 only reads it. Until 010 exists nothing sets it, and `used` is
  exercised by a test that sets the column directly.
- **Rationale**: FR-28 lists `used` and the clarification assigned it to voided tickets. Without
  the column the reason could not be tested.
- **Alternatives**: wait for 010 (leaves a reason defined but untestable, and 010 would then change
  the validation query); a separate `ticket_voids` table (more joins on the hot path).

## R10. The bus link lives in the device registry

- **Decision**: `devices.bus_device_id text NULL REFERENCES devices (id)`, with a `CHECK` that only a
  validator carries it. A trigger-free rule that the target is of type `bus` is enforced where the
  link is written (the admin registration route returns `422` for a non-bus target) and covered by
  a test. The registration request gains an optional `bus_id`; the device view shows it. A
  validator with no link is refused on the validation route (`403 validator_not_linked`).
- **Why not a composite foreign key**: ensuring the target's type in the database needs a generated
  helper column on every device row. The write path is one route, so a checked application rule and
  a test are proportionate; D2 asks the reviewers to confirm.
- **Re-linking**: the link is set at registration (Q1 answer). Moving a validator to another bus means
  disabling it and registering a new one. A re-link route is out of scope and listed as a known
  limit.
- **Seeds**: the development seed links `validator-01` to `bus-01`. Seeding is runtime code in
  `bootstrap.rs`, and a database that already has `validator-01` unlinked is updated by the seed.

## R11. Staff statistics get their own route

- **Decision**: `GET /api/v1/admin/validations` (reserved, `Op`) lists; a new
  `GET /api/v1/admin/validations/stats` (`Op`) returns counts for a period. FR-39 asks for "validation
  history and statistics".
- **Rationale**: counting in the client over pages would be wrong when paging under inserts. The new
  route is not in the 002 access matrix, so adding it needs the matrix owners' review (D4).
- **Alternatives**: statistics inside the list response (couples two shapes and makes the list slower).

## R12. A validation event, no consumer yet

- **Decision**: `TicketValidated` on `core.v1.ticket.validated`, written through the outbox in the same
  transaction for `first` and `transfer` only. No feature consumes it in this plan.
- **Rationale**: QRV-014 and NFR-09; a later feature (analytics, fare-evasion report FR-31) can read
  it without touching validation. The occupancy feature (012) does not use it (constitution IV:
  ticketing and occupancy do not change each other).
- **Alternatives**: no event (FR-31 later would need a schema change in validation); the history
  table as the only integration point (couples readers to 007's schema).

## R13. Rejected attempts are recorded, with a stated flood limit

- **Decision**: every decided rejection is stored (needed for the statistics of QRV-013). A token
  that fails to parse stores no token content, only the fingerprint of R6.
- **Risk**: an authenticated validator could fill the table with rejected rows. The access layer
  already limits callers to registered validators, and a runaway device is disabled by an
  administrator (002). A per-device rate limit and a retention rule for rejected rows are not added;
  they are listed in Complexity Tracking.

## R14. HTTP mapping

| Case | Response |
| --- | --- |
| accepted or rejected (any reason, including `invalid` and `unknown`) | `200` with the result body |
| missing, malformed or non-UUID `Idempotency-Key`, or no `token` field | `422 invalid_request` |
| same key, different token | `409 idempotency_conflict` |
| validator with no linked bus | `403 validator_not_linked` |
| database cannot decide | `503 database_unavailable`, nothing recorded |
| no session, wrong role or device type | `401` or `403` by the access layer |

- **Rationale**: a rejection is a decided business outcome the validator must display (FR-28), and a
  non-2xx would be confused with "cannot validate" (FR-25). The validator treats `503` and network
  failure as "cannot validate" and retries with the same key.

## R15. Screenshots

- **Decision**: a QR code can be photographed and shown by someone else. The 60-minute window, the
  rescan rule and `used` bound the damage for one ticket; they do not stop a copied code being
  presented first. Rotating tokens are a stretch goal and not built here (assumption in the spec).
