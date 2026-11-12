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
| `before` | optional JSON object | new. Only the shapes in the table below |
| `after` | optional JSON object | new. Only the shapes in the table below |
| `address` | optional string | new. Only set for an operator or administrator actor |

New fields are optional and omitted when absent, so existing consumers keep deserialising.
`AUTH_CONTRACT_VERSION` stays `1`: it is stamped into session tokens and the change does not touch
the token (research R2).

`actor_kind`, `subject_kind` and `actor_role` are derived by the sink from the event kind and from
the constructor used; handlers do not pass them.

## Constructors (the only way to build an event)

Each constructor is named for its kind and fixes `before`, `after` and which of `actor` or
`subject` it takes. A handler cannot supply `before` or `after` directly.

| Kind | `before` | `after` | Notes |
| --- | --- | --- | --- |
| `sign_in` | absent | absent | |
| `sign_in_failed` | absent | absent | `actor` is the fingerprint; `subject` the account if the email has one |
| `sign_in_throttled` | absent | absent | same, plus the dedupe rule below |
| `password_changed` | absent | absent | a password is a secret, so there is no value to record |
| `staff_password_set` | absent | absent | same |
| `account_created` | absent | `{"role": "passenger" \| "operator" \| "admin"}` | |
| `account_disabled` | `{"disabled": false}` | `{"disabled": true}` | only when the row changed |
| `device_registered` | absent | `{"device_type": "bus" \| "validator", "name": "<text>"}` | |
| `device_disabled` | `{"disabled": false}` | `{"disabled": true}` | only when the row changed |
| `device_key_issued` | absent | `{"device_id": "<id>", "key_hint": "<8 chars>"}` | the hint is already shown in the device list and is not secret |
| `device_key_revoked` | `{"revoked": false}` | `{"revoked": true}` | only when the row changed |

## Rules every producer and the sink follow

1. **No secrets (AUD-006).** No password, hash, session token, device key or typed email appears in
   any field. Tests scan every stored row for the development passwords and keys.
2. **Address (AUD-015).** `SecurityEvent::with_address(role, address)` keeps the address only for
   `operator` and `admin`; for `passenger`, for fingerprints and for `unknown` it stores nothing.
   The table's `CHECK` repeats the rule.
3. **Same transaction (AUD-003).** The sink is called with the connection of the transaction that
   makes the change. A change and its entry commit or roll back together.
4. **Fail closed (AUD-004).** If the sink returns an error the caller aborts and answers
   `503`-class `database_unavailable`, as 002 handlers already do. The one exception is
   `sign_in_throttled`: the request is refused with `429` whether or not the entry is stored,
   and a storage failure is logged as an error (research R7).
5. **Throttled once per window (AUD-014).** `sign_in_throttled` carries a dedupe key
   `throttled:{fingerprint}:{bucket}` where `bucket = floor(unix_seconds / 900)`. A second insert
   with the same key is ignored.
6. **Changes, not requests.** An idempotent repeat that changes nothing writes no entry.
7. **Fingerprint (AUD-013).** `email#` plus 32 hex characters of
   `HMAC-SHA256(AUDIT_FINGERPRINT_SECRET, trimmed lower-cased email, at most 254 characters)`.

## Adding a kind later (AUD-002)

A feature that audits its own staff change (001 schedules, 005 disruptions, 006 ticket types and
prices, 010) adds one enum variant and one constructor with its `before` and `after` shape, and a
row in this table, in its own plan. It does not change `audit_log`, the read API or the sink.
Widening an existing shape needs review from this feature's owner.
