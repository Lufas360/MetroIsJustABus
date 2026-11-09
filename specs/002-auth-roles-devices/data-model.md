# Data Model: Auth, Roles and Device Keys

Migration `services/core-api/migrations/0003_accounts_and_devices.sql` (never edit an applied
migration). All times are UTC `timestamptz` (NFR-11). Owned by `core-api`; no other service
reads these tables.

## accounts (AUTH-001..006, 009, 020, 021)

| Column | Type | Rules |
| --- | --- | --- |
| `id` | `uuid` PK | generated; becomes the session `sub` |
| `email` | `text` NOT NULL | as entered, trimmed; shown to admins |
| `email_key` | `text` NOT NULL **UNIQUE** | trimmed and lower-cased; the uniqueness arbiter (AUTH-005) |
| `password_hash` | `text` NOT NULL | Argon2id PHC string; never returned or logged |
| `role` | `text` NOT NULL | `CHECK (role IN ('passenger','operator','admin'))` |
| `disabled_at` | `timestamptz` NULL | NULL means active |
| `created_at` | `timestamptz` NOT NULL | default `now()` |
| `created_by` | `uuid` NULL | admin who created a staff account; NULL for self-registration, seed and bootstrap |
| `password_changed_at` | `timestamptz` NOT NULL | default `now()` |

State: `active` -> `disabled` (admin only, refused for the last active admin). No
re-enable in this release (assumption; an admin creates a new account if needed, with a
new email). Roles never change after creation.

## devices (AUTH-011, 014)

| Column | Type | Rules |
| --- | --- | --- |
| `id` | `text` PK | `^[a-z0-9][a-z0-9-]{1,62}$`; for a bus it equals the telemetry `vehicle_id` |
| `device_type` | `text` NOT NULL | `CHECK (device_type IN ('bus','validator'))` |
| `name` | `text` NOT NULL | display name |
| `disabled_at` | `timestamptz` NULL | disabling a device makes all its keys verify as `revoked` |
| `created_at` / `created_by` | `timestamptz` / `uuid` | `created_by` references an admin; NULL for seed |

## device_keys (AUTH-012, 013)

| Column | Type | Rules |
| --- | --- | --- |
| `id` | `uuid` PK | public identifier used in revoke calls |
| `device_id` | `text` NOT NULL | FK `devices(id)`, index |
| `key_hash` | `bytea` NOT NULL **UNIQUE** | SHA-256 of the key; the key itself is never stored |
| `key_hint` | `text` NOT NULL | first 8 characters of the key; not secret |
| `created_at` / `created_by` | `timestamptz` / `uuid` | issuing admin; NULL for seed |
| `revoked_at` / `revoked_by` | `timestamptz` / `uuid` NULL | NULL means active; set once, never cleared |

State: `active` -> `revoked`. A device may have several active keys (rotation).

## Not stored here

- **Sessions**: stateless signed tokens, nothing persisted (research R1).
- **Security events**: not a table in this feature; emitted through the
  `SecurityEventSink` inside the transaction, persisted by feature 013 (research R10).
- **Rate-limit counters**: in memory (research R7).
- **Access rules**: a static table in code (research R6), published as
  `contracts/access-matrix.md`.

## Invariants to test

1. No two accounts share an `email_key`, under 100 concurrent inserts (SC-004).
2. At least one active admin exists after any interleaving of disable calls (AUTH-021).
3. A key with `revoked_at` set never verifies as `valid` afterwards.
4. No column or log line holds a plaintext password or device key (SC-007).
