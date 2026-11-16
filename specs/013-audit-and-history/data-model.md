# Data model: Audit Log and History Views

Migration `services/core-api/migrations/0006_audit_log.sql`, in the `core` database. One new
table; no existing table changes. Decisions are in [research.md](research.md).

## `audit_log`

| Column | Type | Rules |
| --- | --- | --- |
| `id` | `bigint GENERATED ALWAYS AS IDENTITY` | primary key; paging order (R5) |
| `occurred_at` | `timestamptz NOT NULL` | UTC, stamped when the event is built |
| `kind` | `text NOT NULL` | `CHECK (kind ~ '^[a-z][a-z_]{2,63}$')`; the known list lives in code so later features add kinds without a migration |
| `actor_kind` | `text NOT NULL` | `CHECK (actor_kind IN ('account','device','email_fingerprint','system'))` |
| `actor_id` | `text NULL` | account uuid, device id, or `email#...` fingerprint; `NULL` only for `system` (`CHECK`); an `account` actor is a lower-case uuid (`CHECK`), so the read route can join it safely |
| `actor_role` | `text NULL` | snapshot for accounts: `passenger`, `operator`, `admin`; `NULL` otherwise |
| `subject_kind` | `text NULL` | `account`, `device`, `device_key`; `NULL` when there is none |
| `subject_id` | `text NULL` | account uuid, device id or key uuid; both subject columns are set or both `NULL` (`CHECK`); an `account` subject is a lower-case uuid (`CHECK`) |
| `before` | `jsonb NULL` | shapes per kind in [contracts/audit-events.md](contracts/audit-events.md) |
| `after` | `jsonb NULL` | same; `CHECK (octet_length(before::text) <= 4096)` and the same for `after` |
| `address` | `text NULL` | `CHECK (address IS NULL OR coalesce(actor_role IN ('operator','admin'), false))` and `char_length(address) <= 64` (AUD-015). The `coalesce` matters: with no role the `IN` test is `NULL`, which a `CHECK` would let through |
| `dedupe_key` | `text NULL UNIQUE` | set only for `sign_in_throttled` (R7); `NULL` is not unique-constrained |

Indexes: `(actor_id, id DESC)`, `(subject_id, id DESC)`, `(kind, id DESC)`, `(occurred_at)`.

Triggers (R4): `audit_log_no_update_delete` (`BEFORE UPDATE OR DELETE`, per row) and
`audit_log_no_truncate` (`BEFORE TRUNCATE`, per statement), both raising an exception whose
message names AUD-005.

No foreign keys to `accounts` or `devices`: an entry must survive whatever happens to those rows,
and a `system` or fingerprint actor has no row. Read-time joins give the labels (R10).

## Rows by kind

| `kind` | `actor_kind` / `actor_id` | `subject_kind` / `subject_id` | `before` | `after` | `address` |
| --- | --- | --- | --- | --- | --- |
| `sign_in` | account / the account | account / the account | none | none | staff only |
| `sign_in_failed` | `email_fingerprint` / `email#...` | account / the account if the email has one, else none | none | none | never |
| `sign_in_throttled` | `email_fingerprint` / `email#...` | none on the sign-in path (nothing is looked up while refusing); the caller's account on the password-change path | none | none | never |
| `password_changed` | account / the caller | account / the caller | none | none | staff only |
| `staff_password_set` | account / the admin | account / the staff account | none | none | yes (admin) |
| `account_created` | account / the admin, `system` for the first administrator, the new account for self-registration | account / the new account | none | `{"role": "..."}` | staff only |
| `account_disabled` | account / the admin | account / the account | `{"disabled": false}` | `{"disabled": true}` | yes (admin) |
| `device_registered` | account / the admin | device / the device | none | `{"device_type": "...", "name": "..."}` | yes (admin) |
| `device_disabled` | account / the admin | device / the device | `{"disabled": false}` | `{"disabled": true}` | yes (admin) |
| `device_key_issued` | account / the admin | device_key / the key id | none | `{"device_id": "...", "key_hint": "..."}` | yes (admin) |
| `device_key_revoked` | account / the admin | device_key / the key id | `{"revoked": false}` | `{"revoked": true}` | yes (admin) |

`sign_in_failed` is also written when a password change fails the current-password check
(`accounts.rs` calls the same path). For the account-owned kinds, "staff only" means the address
is stored when the caller's role is operator or admin and absent when it is passenger.

Idempotent repeats: today `accounts.rs` and `devices.rs` emit only when a row actually changed
(disabling an already disabled account or revoking an already revoked key returns success
without an event), so the log records changes, not requests. This stays; the tests assert one
entry for two identical requests.

## Read model (not stored)

`AuditEntryItem` in [contracts/audit-api.md](contracts/audit-api.md): the columns above, plus
`occurred_at_local` and an actor `label`, built at read time.

## Lifecycle

Entries are inserted once and never change. There is no state machine, no soft delete and no
retention job (A-05, AUD-011). Growth is bounded by human and device actions plus one throttled
entry per fingerprint per 15 minutes, so 100,000 rows is far beyond the project's lifetime.
