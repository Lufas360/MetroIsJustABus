# Audit events contract v1 (AUD-001, 002, 006, 012, 013, 015)

What emit sites hand to the sink and what the sink stores. Extends `SecurityEvent` in
`crates/contracts/src/auth.rs` (feature 002, R10). Producers today: `accounts.rs`, `devices.rs`
and the sign-in paths. Later features add kinds by the rule at the end.

## `SecurityEvent` after this feature

| Field | Type | Meaning |
| --- | --- | --- |
| `occurred_at` | UTC timestamp | unchanged |
| `kind` | `SecurityEventKind` | the ten existing kinds plus `sign_in_throttled` (serialised `sign_in_throttled`) |
| `actor` | optional string | unchanged type. An account uuid, a device id, or, for `sign_in_failed` and `sign_in_throttled`, an `email#` fingerprint. **Never** the email as typed. |
| `subject` | optional string | unchanged type. Account uuid, device id or key uuid |
| `actor_role` | optional `Role` | new. Role of the acting account when the actor is an account; absent for fingerprints and the system. The sink stores it as a snapshot, and the address rule depends on it |
| `before` | optional JSON object | new. Only the shapes in the table below |
| `after` | optional JSON object | new. Only the shapes in the table below |
| `address` | optional string | new. Only set for an operator or administrator actor |

New fields are optional and omitted when absent, so existing consumers keep deserialising.
`AUTH_CONTRACT_VERSION` stays `1`: it is stamped into session tokens and the change does not touch
the token (research R2).

`actor_kind` and `subject_kind` are derived by the sink from the event: no `actor` is the
`system`, a failed or throttled sign-in's actor is an `email_fingerprint`, any other actor is an
`account`; the subject kind follows the event kind. `SecurityEvent` is `#[non_exhaustive]`, so
handlers outside the `contracts` crate cannot build one except with the constructors, and cannot
put a value of their own in `before` or `after`.

## Constructors (the only way to build an event)

Each constructor is named for its kind and fixes `before`, `after` and which of `actor` or
`subject` it takes. A handler cannot supply `before` or `after` directly.

| Kind | `before` | `after` | Notes |
| --- | --- | --- | --- |
| `sign_in` | absent | absent | |
| `sign_in_failed` | absent | absent | `actor` is the fingerprint; `subject` the account if the email has one |
| `sign_in_throttled` | absent | absent | same fingerprint. `subject` is absent on the sign-in path (nothing is looked up while refusing) and is the caller on the password-change path. The dedupe rule below applies |
| `password_changed` | absent | absent | a password is a secret, so there is no value to record |
| `staff_password_set` | absent | absent | same |
| `account_created` | absent | `{"role": "passenger" \| "operator" \| "admin"}` | |
| `account_disabled` | `{"disabled": false}` | `{"disabled": true}` | only when the row changed |
| `device_registered` | absent | `{"device_type": "bus" \| "validator", "name": "<text>"}` | |
| `device_disabled` | `{"disabled": false}` | `{"disabled": true}` | only when the row changed |
| `device_key_issued` | absent | `{"device_id": "<id>", "key_hint": "<8 chars>"}` | the hint is already shown in the device list and is not secret |
| `device_key_revoked` | `{"revoked": false}` | `{"revoked": true}` | only when the row changed |
| `disruption_created` | absent | disruption values `{"kind", "status", "scopes", "starts_at", "ends_at", "description"}` | 005; subject kind `disruption`. At most 20 scopes of 64-character ids and 500 characters of description, under the 4096-byte cap |
| `disruption_edited` | disruption values | disruption values | 005; only when a value changed |
| `disruption_closed` | disruption values | disruption values | 005; `status` becomes `closed` |
| `disruption_dismissed` | disruption values | disruption values | 005; `status` becomes `dismissed` |
| `network_item_created` | absent | `{"item_kind", "edit_id", "fields", "sha256"}` | 005; subject kind is the `item_kind` (`line`, `stop`, `variant`, `timetable`, `trip`). The full values are in `network_edits` row `edit_id` |
| `network_item_edited` | absent | same summary | 005 |
| `network_item_retired` | absent | same summary | 005 |
| `bus_capacity_changed` | `{"capacity": <int>, "seated": <int>}` in effect before | same shape, the new values | 012 (OCC-014); subject kind `device`, the bus. Only when a value changed; a refused request writes nothing |
| `ticket_type_created` | absent | `{"name", "price_cents", "kind", "period_days", "active"}` | 010f (FR-38); subject kind `ticket_type`. The name is at most 100 characters |
| `ticket_type_edited` | same shape, the values replaced | same shape, the new values | 010f; only when a value changed |
| `ticket_voided` | `{"voided": false}` | `{"voided": true}` | 010f; subject kind `ticket`. Only the first time; nothing about the passenger |

## Rules every producer and the sink follow

1. **No secrets (AUD-006).** No password, hash, session token, device key or typed email appears in
   any field. Tests scan every stored row for the development passwords and keys.
2. **Address (AUD-015).** `SecurityEvent::with_address(address)` keeps the address only when the
   event's `actor_role` is `operator` or `admin`; for `passenger`, for fingerprints, for the system,
   for `unknown`, for empty text and for anything over 64 characters it stores nothing. The table's
   `CHECK` repeats the rule, including for a row with no role at all.
3. **Same transaction (AUD-003).** The sink is called with the connection of the transaction that
   makes the change. A change and its entry commit or roll back together.
4. **Fail closed (AUD-004).** If the sink returns an error the caller aborts and answers
   `503`-class `database_unavailable`, as 002 handlers already do. The one exception is
   `sign_in_throttled`: the request is refused with `429` whether or not the entry is stored,
   and a storage failure is logged as an error (research R7).
5. **Throttled once per window (AUD-014).** The sink gives a `sign_in_throttled` row the dedupe key
   `throttled:{fingerprint}:{bucket}` where `bucket = floor(unix_seconds / 900)` of the event's
   `occurred_at`. A second insert with the same key is ignored by the table. A small in-memory gate
   in front of it keeps a flood from reaching the database at all.
6. **Changes, not requests.** An idempotent repeat that changes nothing writes no entry.
7. **Fingerprint (AUD-013).** `email#` plus 32 hex characters of
   `HMAC-SHA256(AUDIT_FINGERPRINT_SECRET, trimmed lower-cased email, at most 254 characters)`.

## Adding a kind later (AUD-002)

A feature that audits its own staff change (001 schedules, 005 disruptions, 006 ticket types and
prices, 010) adds one enum variant and one constructor with its `before` and `after` shape, and a
row in this table, in its own plan. It does not change `audit_log`, the read API or the sink.
Widening an existing shape needs review from this feature's owner.
