# Data Model: Passes and Renewal

Migration `services/core-api/migrations/0012_passes_renewal.sql`. Applied migrations are never
edited. Draft schema for review; names and types are the contract of this plan. Decisions:
[research.md](research.md).

## ticket_types (changed)

| Column | Type | Rules |
| --- | --- | --- |
| `kind` | text NOT NULL DEFAULT `'single_ride'` | `CHECK (kind IN ('single_ride','pass_days','pass_monthly'))` |
| `period_days` | integer NULL | `CHECK ((kind = 'pass_days') = (period_days IS NOT NULL))`, `CHECK (period_days > 0)` |

Seed (idempotent `INSERT ... ON CONFLICT DO NOTHING`): `3-day-pass` "3-day pass" 600 EUR
`pass_days` 3; `monthly-pass` "Monthly pass" 3000 EUR `pass_monthly`. `single-ride` keeps
`single_ride`. Prices stay in `price_cents`, one flat price each (FR-18).

## orders (changed)

| Column | Type | Rules |
| --- | --- | --- |
| `renewal_card` | text NULL | set only for a `pass_monthly` order; `CHECK (renewal_card IS NULL OR state IN ('pending','paid'))`; moved to `pass_renewals` in the issue transaction and set NULL; set NULL when the order fails |

No fingerprint change: the request fingerprint already covers the card number, so a retry with a
different card is still a conflict. The column exists so that an order issued by reconciliation
after a crash still has the card to hand over (R3).

## tickets (changed)

| Column | Type | Rules |
| --- | --- | --- |
| `valid_until` | timestamptz NULL | NULL for a single ride; set at issue for a pass (`issued_at + period_days * 24 h`, or `period_end(issued_at, 1)`); moved by renewal (new period end) and by the grace period (`grace_ends_at`) |

## pass_renewals (new)

One row per monthly pass, created in the same transaction as the ticket.

| Column | Type | Rules |
| --- | --- | --- |
| `ticket_id` | uuid PK | FK `tickets(id)` |
| `account_id` | uuid NOT NULL | FK `accounts(id)`; owner, for the own-data checks (AUTH-009) |
| `anchor_at` | timestamptz NOT NULL | the ticket's `issued_at`; period `n` ends at `period_end(anchor_at, n)` (R5) |
| `period_no` | integer NOT NULL DEFAULT 1 | the current paid period, `CHECK (period_no >= 1)` |
| `period_end` | timestamptz NOT NULL | end of the current paid period (stored for the due scan) |
| `status` | text NOT NULL | `CHECK (status IN ('active','grace','expired'))` |
| `renewal_enabled` | boolean NOT NULL DEFAULT true | false once cancelled; never set true again |
| `card_number` | text NULL | `CHECK (card_number IS NULL OR (renewal_enabled AND status <> 'expired'))`; never in any response, event or log |
| `attempt` | integer NOT NULL DEFAULT 0 | the last attempt number made in the current period, `CHECK (attempt BETWEEN 0 AND 4)` |
| `first_failed_at` | timestamptz NULL | when attempt 1 was declined |
| `grace_ends_at` | timestamptz NULL | `first_failed_at + 72 h`; `CHECK (status = 'expired' OR ((status = 'grace') = (grace_ends_at IS NOT NULL)))`; the expiry step keeps the value |
| `next_attempt_at` | timestamptz NOT NULL | when the next step is due |
| `lease_until` | timestamptz NULL | single-flight lease (R13) |
| `updated_at` | timestamptz NOT NULL DEFAULT now() | |

Indexes: partial `pass_renewals_due_idx (next_attempt_at) WHERE status <> 'expired'` for the job;
`pass_renewals_account_idx (account_id)`.

## renewal_attempts (new)

| Column | Type | Rules |
| --- | --- | --- |
| `id` | uuid PK | the charge's idempotency key: v5 UUID of `ticket_id`, `period_no`, `attempt` (R6) |
| `ticket_id` | uuid NOT NULL | FK `tickets(id)` |
| `period_no` | integer NOT NULL | |
| `attempt` | integer NOT NULL | `CHECK (attempt BETWEEN 1 AND 4)` |
| `amount_cents` | integer NOT NULL | `> 0`, the type's price when the attempt was created |
| `state` | text NOT NULL | `CHECK (state IN ('pending','approved','declined','failed','late_approved'))` |
| `charge_id` | uuid NULL | provider charge id once known; `CHECK (state NOT IN ('approved','late_approved') OR charge_id IS NOT NULL)` |
| `created_at` | timestamptz NOT NULL | |
| `decided_at` | timestamptz NULL | `CHECK ((state = 'pending') = (decided_at IS NULL))` |

`UNIQUE (ticket_id, period_no, attempt)`. No card column. Rows are never deleted.

## Renewal state machine

States of `pass_renewals.status`: `active` (paid period running or just ended), `grace`
(attempt 1 declined, retries pending), `expired` (terminal). `renewal_enabled = false` is an
orthogonal flag that removes every charge step.

| Now | Condition | Step | Result |
| --- | --- | --- | --- |
| `active`, enabled, `now >= period_end` | `now < period_end + 24 h`, no pending attempt | make attempt 1 (charge) | approved: next period; declined: `grace`; unknown: attempt stays `pending` |
| `active`, enabled, `now >= period_end` | `now >= period_end + 24 h` | expire (no charge) | `expired`, event `expired` |
| `active`, not enabled, `now >= period_end` | | expire | `expired`, event `expired` |
| `grace`, enabled, `now >= next_attempt_at`, `attempt < 4` | no pending attempt | make attempt `attempt + 1` | approved: next period; declined: schedule next or, after attempt 4, wait for `grace_ends_at`; unknown: `pending` |
| `grace`, `now >= grace_ends_at` | | expire | `expired`, event `expired` |
| `grace`, not enabled | | no charge; `next_attempt_at = grace_ends_at` | expire at `grace_ends_at` |
| any, a `pending` attempt | | look up by key | approved, declined, `failed`, or unchanged |
| `active` or `grace`, not enabled, a `pending` attempt | | look up by key | approved: the period is still granted (PAS-018) and no further charge follows; declined or `failed`: handled as a decline without retries, expiry at the end |
| `expired` | | nothing | a late approval of a `pending` attempt becomes `late_approved` |
| any, the account is disabled | | treated as renewal off | no charge; the pass runs to the end of what was paid or of the grace period, then expires (PAS-016); a pending attempt is still looked up |

Approved step (one transaction): attempt `approved`; `period_no + 1`; `period_end =
period_end(anchor_at, period_no)`; `status = 'active'`; `attempt = 0`; `first_failed_at` and
`grace_ends_at` NULL; `next_attempt_at = period_end`; `tickets.valid_until = period_end`; event
`renewed` with `attempt` = the attempt that succeeded.

Declined step (attempt 1): `first_failed_at = now`; `grace_ends_at = now + 72 h`; `status =
'grace'`; `next_attempt_at = now + 24 h`; `tickets.valid_until = grace_ends_at`; event
`retry_scheduled` (attempt 1, `next_attempt_at`). Declined attempts 2 and 3: `next_attempt_at`
= `first_failed_at + 48 h` and `+ 71 h`, event `retry_scheduled`. Declined attempt 4:
`next_attempt_at = grace_ends_at`, no event until the expiry step.

Expiry step: `status = 'expired'`; `card_number` NULL; `renewal_enabled = false`; `tickets.valid_until`
unchanged (it already equals the end); event `expired`.

## Events written in the same transaction

`core.v1.pass.renewal` (existing contract, [pass-events.md](contracts/pass-events.md)) through
`outbox::enqueue`, with `pass_event_id(ticket_id, period_no, attempt, outcome)` as the envelope id.

## Not stored

No card number outside `orders.renewal_card` (pending or paid monthly order) and
`pass_renewals.card_number` (renewal on, not expired); no card in any attempt row, event or log.
