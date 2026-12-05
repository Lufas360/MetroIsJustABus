# Data model: QR Ticket Validation (API)

Migration `services/core-api/migrations/0011_ticket_validation.sql` (the next free number after
`0010_network_editing.sql`; it was `0009` until 005 took `0009` and `0010`; if another feature's migration merges first, the later one renumbers its
file, the model does not depend on the number). No card data and no account id is stored here.
Decisions are in [research.md](research.md).

## Changes to existing tables

### `devices` (feature 002)

| Column | Type | Rule |
| --- | --- | --- |
| `bus_device_id` | `text NULL REFERENCES devices (id)` | only a validator may carry it: `CHECK (bus_device_id IS NULL OR device_type = 'validator')`; the target must be a device of type `bus`, enforced where the link is written and by a test (R10) |

An existing validator row keeps `NULL` until an administrator or the development seed links it.

### `tickets` (feature 006)

| Column | Type | Rule |
| --- | --- | --- |
| `first_validated_at` | `timestamptz NULL` | set once by the first accepted validation; never changed after (`CHECK` is not possible across rows, so a test and the single `UPDATE ... WHERE first_validated_at IS NULL` statement guard it) |
| `voided_at` | `timestamptz NULL` | set by feature 010 (FR-38); 007 only reads it |

## New table `validations` (QRV-005, 010, 011, 013)

One row per decided validation request, including rescans and rejections. Append-only: triggers
refuse `UPDATE`, `DELETE` and `TRUNCATE` with a message containing `QRV-005`, the same pattern and
the same stated limit as `audit_log` (a guard against application statements, not against a
database administrator).

| Column | Type | Rule |
| --- | --- | --- |
| `id` | `bigint GENERATED ALWAYS AS IDENTITY` | primary key; also the paging cursor |
| `idempotency_key` | `uuid NOT NULL` | the request's key |
| `validator_id` | `text NOT NULL REFERENCES devices (id)` | the authenticated validator |
| `bus_id` | `text NOT NULL REFERENCES devices (id)` | the validator's linked bus at decision time |
| `token_fingerprint` | `bytea NOT NULL` | `HMAC-SHA256(secret, token)`, 32 bytes; detects a key reused with another token without storing the token |
| `ticket_id` | `uuid NULL REFERENCES tickets (id)` | `NULL` when the result is `invalid` or `unknown`; set otherwise |
| `kind` | `text NOT NULL` | `first`, `transfer`, `rescan` or `rejected` |
| `outcome` | `text NOT NULL` | `accepted` or `rejected` |
| `reason` | `text NULL` | `expired`, `used`, `invalid` or `unknown`; present exactly when `outcome = 'rejected'` |
| `of_validation_id` | `bigint NULL REFERENCES validations (id)` | present exactly when `kind = 'rescan'` |
| `occurred_at` | `timestamptz NOT NULL` | database `clock_timestamp()` after the ticket lock (R8) |
| `valid_until` | `timestamptz NULL` | `first_validated_at + 60 minutes` for an accepted row |

Checks: `(outcome = 'rejected') = (reason IS NOT NULL)`; `(kind = 'rejected') = (outcome = 'rejected')`;
`(kind = 'rescan') = (of_validation_id IS NOT NULL)`; `kind IN ('first','transfer','rescan') =>
ticket_id IS NOT NULL AND valid_until IS NOT NULL`; `reason IN ('invalid','unknown') => ticket_id IS NULL`;
`reason IN ('expired','used') => ticket_id IS NOT NULL`.

Constraints and indexes:

- `UNIQUE (validator_id, idempotency_key)`: the idempotency claim (R6).
- `(ticket_id, bus_id, occurred_at DESC) WHERE kind IN ('first','transfer')`: the 2-minute rescan
  lookup (R5 step 4).
- `(occurred_at)` and `(outcome, reason, occurred_at)`: history range and statistics.
- No foreign key from `ticket_id` for `unknown`, by design: that result has no ticket.

## State of a ticket as 007 sees it

```text
issued (first_validated_at NULL, voided_at NULL)
   | first accepted validation
   v
in window (first_validated_at <= now < first_validated_at + 60 min)
   | transfers and rescans accepted, window unchanged
   v
expired (now >= first_validated_at + 60 min)        voided (voided_at set, by 010; any time -> used)
```

`first_validated_at` moves at most once, in the transaction that wins the row lock (R5). Reads of
the state use the same lock when they decide; the staff list reads without it.

## Event

`TicketValidated` (`core.v1.ticket.validated`, version 1) is written to the existing `outbox` table
in the same transaction as the `first` or `transfer` row. See
[contracts/validation-events.md](contracts/validation-events.md).

## Not stored

The token string, the passenger's account id, card data, and the validator's own clock reading. A
`rejected` row for an unparseable token holds only the fingerprint, the key, the validator, the bus
and the time.
