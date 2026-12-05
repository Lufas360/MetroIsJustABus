# Quickstart: validating QR ticket validation

Validation guide, not an implementation. **Nothing here has been run: the feature is not built.**
When it is, record what actually ran in the `ai-log.csv` row and mark anything blocked by the
environment as unverified. Contracts: [validation-api.md](contracts/validation-api.md),
[validation-events.md](contracts/validation-events.md); model: [data-model.md](data-model.md).

## Prerequisites

- Stack from the README: `docker compose up --build -d --wait` with `SEED_DEV_IDENTITIES=true`.
  `$CORE` is `http://127.0.0.1:8080`.
- Seeded identities (README): passenger `passenger@metro.test`, operator `operator@metro.test`,
  admin `admin@metro.test`; validator `validator-01` with key `dev-validator-key-01` (this feature
  links it to `bus-01`), buses `bus-01` to `bus-03`. A second validator linked to `bus-02` is
  registered by the scenarios that need two buses.
- `$PASSENGER` is a bearer token from `POST $CORE/api/v1/auth/login`. A ticket comes from
  `POST $CORE/api/v1/orders` with the approved test card `4242424242424242` and an
  `Idempotency-Key` (see the 006 [quickstart](../006-ticket-purchase/quickstart.md)).
- The validator sends its key in the `X-Device-Key` header defined by the 002
  [identity contract](../002-auth-roles-devices/contracts/identity-contract.md).
- Time-dependent cases (the 60 minute and 2 minute boundaries) are reached in database tests by
  backdating `tickets.first_validated_at` and `validations.occurred_at` in SQL; the exact boundary
  is a unit test of the decision function (research R8). The manual scenarios below do not wait an hour.

## Automated

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked            # unit, doc and #[sqlx::test] tests
python3 -m unittest discover -s tests -v   # process-level checks
```

Targeted files (names are proposals), one per spec story or rule:

| Test file | Proves |
| --- | --- |
| `crates/contracts/tests/validation_contract.rs` | DTO round trips, `kind` and `reason` names, optional fields omitted, `TicketValidated` subject and absence of `account_id` and `token` |
| `services/core-api/src/qr.rs` (unit) | token build and parse round trip; altered id, time, version and signature; wrong secret; over 256 bytes; non-UUID; non-numeric time; constant-time compare used |
| `services/core-api/src/validation/decide.rs` (unit) | the pure decision: first, transfer, rescan, expired, used; exact boundaries at 119.999 s and 120 s and at 59:59.999 and 60:00; a rescan after the window ended |
| `tests/qr_token.rs` | the QR route returns a token for the owner only, `404` for another account's or a missing ticket, `no-store`, same token twice; refused for other roles and devices |
| `tests/validation_basic.rs` | first accepted and recorded with bus, ticket and time; tampered and unknown tokens rejected without a record of a ticket; unlinked validator `403`; wrong role and bus device refused; no token in logs |
| `tests/validation_window.rs` | backdated 59:59 accepted, 60:01 `expired`; transfer on another bus inside the window; a voided ticket is `used` |
| `tests/validation_idempotency.rs` | same key and token repeated: same answer, one row; same key with another token `409`; two validators with the same UUID do not collide; replay after a simulated restart returns the stored answer; rescan under a new key, and a retry of it after the 2 minute edge, returns the first answer |
| `tests/validation_concurrency.rs` | at least 20 concurrent submissions of one unused ticket from several validators and buses: exactly one `first`, the others `transfer`; concurrent same key: one row, identical answers; a crash after the decision and before the response (rollback hook) then same-key retry |
| `tests/validation_outage.rs` | database unavailable: `503`, nothing recorded, no accepted result; recovers on the next call; event stream down: validation still succeeds and the event publishes after recovery; rolled-back validation publishes nothing |
| `tests/validation_read.rs` | staff list newest first, filters, cursor stable under inserts, `422` on a bad or repeated parameter, no account id in any item; stats counts and 31 day limit; rescans counted apart from journeys |
| `tests/validation_append_only.rs` | `UPDATE`, `DELETE` and `TRUNCATE` on `validations` refused with the `QRV-005` message |
| `tests/validation_access.rs` | the four routes against the access matrix for every role and device type; `access_matrix.rs` lists the new stats row |
| `tests/devices.rs` (extended) | `bus_id` accepted for a validator and a bus target; refused for a bus, for a non-bus target, for a disabled or unknown target; shown in the device view |
| `services/core-api/src/bootstrap.rs` (unit) | `QR_SIGNING_SECRET`: development default accepted outside production, refused in production, shorter than 32 bytes rejected with the variable named |
| `scripts/validation_e2e.py` | the real-process run of scenarios 1 to 8 below against the built binary |

Tests are written first and seen to fail (constitution IV), then the code.

## Manual scenarios

Against a running stack, after a ticket exists for the seeded passenger (`$TICKET`).

| # | Scenario | Expected | Req |
| --- | --- | --- | --- |
| 1 | `GET /api/v1/tickets/$TICKET/qr` as the passenger, then as another passenger, then as an operator | `200` with `token`; `404`; `403` | QRV-001, FR-43 |
| 2 | `POST /api/v1/validations` as `validator-01` with that token and a fresh `Idempotency-Key` | `200` `accepted`, `kind: first`, `valid_until` 60 minutes ahead, `bus_id: bus-01` | QRV-004, 005, FR-04 |
| 3 | Repeat scenario 2 with the same key | the identical answer, one row in the staff list | QRV-011 |
| 4 | Scan again with a new key | `accepted`, `kind: rescan`, the same `validation_id` | QRV-010, FR-26 |
| 5 | Validate the same ticket as a second validator linked to `bus-02` | `accepted`, `kind: transfer`, `valid_until` unchanged | QRV-009 |
| 6 | Change one character of the token; then send `not-a-token`; then a correctly signed token for a random ticket id (a test build, via `qr::sign`) | `rejected` `invalid`; `rejected` `invalid`; `rejected` `unknown`; nothing about which part failed | QRV-002, 006, 015, FR-23 |
| 7 | Stop the database (`docker compose stop postgres`), validate, restart it, validate with the same key | `503 database_unavailable`, nothing recorded; then one accepted result and one row | QRV-007, FR-25 |
| 8 | List and stats as the operator; the same calls as the passenger and as a bus device | list newest first and stats counts matching what you did; `403` | QRV-013, FR-39, FR-43 |
| 9 | Backdate the ticket's `first_validated_at` by 61 minutes in `psql`, then validate | `rejected` `expired` | QRV-004, FR-18 |
| 10 | Register a validator without `bus_id`, key it, validate | `403 validator_not_linked` | QRV-008 |

Scenario 6's third case and scenario 9 need either a test build or direct database access and are
reported as such, not as an end-user flow.

## Not covered here

- The camera scan, the registration screen and the accepted or rejected display (validator
  application, Luís), and the passenger QR page (009b, André). Their contract tests against this API
  arrive with those features.
- The 95% within 1 s target (Q4) and the 100 passenger and 35 bus load (NFR-12): feature 015.
  Until it runs, record them as `not measured`.
- Rotating tokens and secret rotation (stretch).
