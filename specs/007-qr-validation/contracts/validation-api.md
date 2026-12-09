# Ticket QR and validation API v1 (QRV-001 to 013; FR-04, 23, 24, 25, 26, 27, 28, 39, 43)

Four routes and one change to a 002 route. Three routes are already in the 002 access matrix and
return `501` naming their requirement; this feature replaces those stubs. Types go in
`crates/contracts/src/validation.rs`. Proposed, not approved.

Common rules: JSON bodies; errors use the existing `{ "error": "<code>", "message": "..." }`
shape (see `crates/contracts/src/api.rs`); no response carries the signing secret or a stored token.

## `GET /api/v1/tickets/{id}/qr` (QRV-001, QRV-002)

Access: `Pa` (matrix row unchanged). A passenger reaches only their own tickets: another account's
ticket, a missing ticket and a malformed id are all `404 not_found`, as `GET /api/v1/orders/{id}`
does. No session `401`, other roles and devices `403`.

`200 OK`:

```json
{
  "ticket_id": "0b6f6a52-27c1-4d5b-9a8e-0b6a0e7b5f11",
  "token": "v1.0b6f6a52-27c1-4d5b-9a8e-0b6a0e7b5f11.1794820800.q3sZ5m0jX1n0e8QyD9x3kqk0hY0b2mW4c9Zp3tVfR7A",
  "issued_at": "2026-11-16T09:20:00Z"
}
```

- `Cache-Control: no-store`. The token is the same on every call for one ticket and one secret (it
  has no nonce and no expiry, research R4), so a client may cache it in memory for display.
- The token holds the ticket id, the issue time in Unix seconds and the signature, and nothing about
  the passenger. Format and checks: [research.md](../research.md) R2.
- A voided ticket still returns its token; validation answers `used` (QRV-006).
- `503 database_unavailable` when the ticket lookup fails; no token is returned. The client may retry
  the same request. `404` stays the same answer for a missing ticket, another account's ticket and a
  malformed id.

## `POST /api/v1/validations` (QRV-003 to 012, 014, 015)

Access: `Dv(validator)` (matrix row unchanged). A bus device, an account or no credentials never
reach the handler: `401` or `403` from the access layer. A validator with no linked bus is
`403 validator_not_linked` (QRV-008).

Headers: `Idempotency-Key: <uuid>` (required; the same header and rule as `POST /api/v1/orders`).
Body:

```json
{ "token": "v1.0b6f6a52-27c1-4d5b-9a8e-0b6a0e7b5f11.1794820800.q3sZ5m0jX1n0e8QyD9x3kqk0hY0b2mW4c9Zp3tVfR7A" }
```

The server decides in one transaction (research R5) and stores the answer under
`(validator, Idempotency-Key)`.

### `200 OK` accepted

```json
{
  "result": "accepted",
  "kind": "first",
  "validation_id": 2210,
  "ticket_id": "0b6f6a52-27c1-4d5b-9a8e-0b6a0e7b5f11",
  "validated_at": "2026-11-16T10:02:11Z",
  "valid_until": "2026-11-16T11:02:11Z",
  "bus_id": "bus-01"
}
```

| `kind` | Meaning | Window |
| --- | --- | --- |
| `first` | the first validation of this ticket; exactly one wins a race (QRV-009) | starts now, 60 minutes |
| `transfer` | a later scan on a different bus inside the window | unchanged |
| `rescan` | the same ticket on the same bus less than 120 s after its last `first` or `transfer` (QRV-010); `validation_id` and `validated_at` are those of the validation it repeats | unchanged |

A transfer on the same bus 120 s or more after the last record is also `transfer`.

### `200 OK` rejected

```json
{ "result": "rejected", "reason": "expired", "ticket_id": "0b6f6a52-27c1-4d5b-9a8e-0b6a0e7b5f11", "validation_id": 2211 }
```

| `reason` | When | `ticket_id` |
| --- | --- | --- |
| `invalid` | token malformed, over 256 bytes, unknown version, signature wrong, or its time differs from the ticket's | absent |
| `unknown` | signature correct, no such ticket | absent |
| `expired` | now is at or after the first validation plus 60 minutes, and it is not a rescan | present |
| `used` | the ticket was voided by staff (feature 010) | present |

A rejection never says which part of an `invalid` token failed (QRV-015).

### Other answers

| Status | `error` | When |
| --- | --- | --- |
| `422` | `invalid_request` | `Idempotency-Key` missing, not a UUID, or the body has no string `token` |
| `403` | `validator_not_linked` | the validator has no bus link |
| `409` | `idempotency_conflict` | the key was already used by this validator with a different token |
| `503` | `database_unavailable` | the database cannot decide; nothing is recorded and no result is implied |

Repeating a request with the same key and token returns the stored answer with the same status,
including after a restart. A validator that cannot reach the backend, or gets `503`, shows
"cannot validate" and retries with the same key (FR-25); it must not treat that as a rejection.

## `GET /api/v1/admin/validations` (QRV-013)

Access: `Op` (matrix row unchanged): operator or admin. Anyone else is refused as the matrix says.

Query parameters, all optional, combinable, validated like `GET /api/v1/admin/audit` (an unknown or
repeated parameter is `422`):

| Name | Value | Rule |
| --- | --- | --- |
| `outcome` | `accepted` or `rejected` | |
| `reason` | `expired`, `used`, `invalid` or `unknown` | implies `rejected` |
| `kind` | `first`, `transfer`, `rescan` or `rejected` | |
| `ticket_id` | uuid | |
| `bus_id` | device id | at most 64 characters |
| `from` / `to` | RFC 3339 with offset | `from` inclusive, `to` exclusive, `to` later than `from` |
| `limit` | 1 to 200 | default 50 |
| `cursor` | opaque | the `next_cursor` of the previous page |

`200 OK`:

```json
{
  "items": [
    {
      "id": 2211, "occurred_at": "2026-11-16T11:03:40Z", "occurred_at_local": "2026-11-16T11:03:40+00:00",
      "kind": "rejected", "outcome": "rejected", "reason": "expired",
      "ticket_id": "0b6f6a52-27c1-4d5b-9a8e-0b6a0e7b5f11", "validator_id": "validator-01", "bus_id": "bus-01"
    }
  ],
  "next_cursor": "MjIxMA"
}
```

Newest first by `id`; `next_cursor` absent on the last page; stable under concurrent inserts
(a keyset on `id`, not an offset). A `rescan` item also carries `of_validation_id`. No account id,
email or token appears.

## `GET /api/v1/admin/validations/stats` (QRV-013, new matrix row)

Access: `Op`. **Not in the 002 access matrix today; adding the row needs the matrix owners' review.**
Query: `from` and `to` as above (both required; at most 31 days apart, `422` otherwise).

`200 OK`:

```json
{
  "from": "2026-11-16T00:00:00Z", "to": "2026-11-17T00:00:00Z",
  "journeys": 412, "first": 380, "transfer": 32, "rescan": 57,
  "rejected": { "expired": 11, "used": 0, "invalid": 3, "unknown": 1 }
}
```

`journeys` is `first + transfer` (research R7); rescans are counted apart and are not journeys.

## 002 change: link a validator to a bus (QRV-008)

`POST /api/v1/admin/devices` (access `Ad`, unchanged) accepts an optional `bus_id` in
`RegisterDeviceRequest`:

```json
{ "id": "validator-02", "name": "Validator 02", "device_type": "validator", "bus_id": "bus-02" }
```

Rules: `bus_id` is allowed only when `device_type` is `validator` and must name an existing, not
disabled device of type `bus`; otherwise `422 invalid_request` and nothing is registered. `DeviceItem`
gains an optional `bus_id` (absent for buses and for unlinked validators). A request without `bus_id`
still registers a validator, which then cannot validate (`403 validator_not_linked`) until
re-registered with a link. Both fields are additive and optional, so `AUTH_CONTRACT_VERSION` stays
`1`, the same way 013 added optional `SecurityEvent` fields. This is a change to a frozen 002
contract and needs the contract owners' review before it merges (constitution III).

## `GET /api/v1/tickets/{id}/validations` (QRV-018, new matrix row)

Access: `Pa`. **Not in the 002 access matrix before 2026-12-09; the row needs the matrix owners' review.**
A passenger reads the validations of a ticket they own (FR-46). Another account's ticket, a missing
ticket and a malformed id are all `404 not_found` with the same body, so nothing tells a stranger's
ticket from none (AUTH-009).

Query parameters, both optional (an unknown or repeated parameter is `422`, as for the staff list):

| Name | Value | Rule |
| --- | --- | --- |
| `limit` | 1 to 200 | default 50 |
| `cursor` | opaque | the `next_cursor` of the previous page |

`200 OK`:

```json
{
  "items": [
    {
      "id": 2211, "occurred_at": "2026-11-16T11:03:40Z", "occurred_at_local": "2026-11-16T11:03:40+00:00",
      "kind": "transfer", "outcome": "accepted", "bus_id": "bus-02"
    },
    {
      "id": 2190, "occurred_at": "2026-11-16T10:21:05Z", "occurred_at_local": "2026-11-16T10:21:05+00:00",
      "kind": "rejected", "outcome": "rejected", "reason": "expired", "bus_id": "bus-01"
    }
  ],
  "next_cursor": "MjE4OQ"
}
```

Newest first by `id`, a keyset as in the staff list. An own ticket with no validation is `200` with an
empty `items`, never `404`. The item has no `ticket_id` (the caller named it), no `validator_id`, no
`of_validation_id`, and no account, email or token (QRV-015). A rejection of the ticket's own token
(`expired`, `used`) is listed; rows with no ticket (`invalid`, `unknown`) are not, because they belong
to nobody. A voided ticket keeps its history.

Not here: a filter by time or kind, and a passenger screen. The passenger web app (009) may read this
route; it is not built by this feature.

## Access matrix, after this feature

| Method and path | Access | Change |
| --- | --- | --- |
| `GET /api/v1/tickets/{id}/qr` | `Pa` | none; stub replaced |
| `GET /api/v1/tickets/{id}/validations` | `Pa` | **new row** (QRV-018, FR-46) |
| `POST /api/v1/validations` | `Dv(validator)` | none; stub replaced |
| `GET /api/v1/admin/validations` | `Op` | none; stub replaced |
| `GET /api/v1/admin/validations/stats` | `Op` | **new row** |
| `POST /api/v1/admin/devices` | `Ad` | request and view gain optional `bus_id` |

The table in `services/core-api/src/access.rs` and `tests/access_matrix.rs` are updated with it, so a
route without a rule still cannot exist.
