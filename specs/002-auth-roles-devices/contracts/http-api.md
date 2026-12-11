# HTTP API v1: bodies for the routes added by 002

Paths and access are in [access-matrix.md](access-matrix.md); tokens, headers and error
values in [identity-contract.md](identity-contract.md). All bodies are JSON. Types become
`contracts::auth::*`. IDs are strings (uuid text or device id).

| Route | Request body | Success response |
| --- | --- | --- |
| `POST /auth/register` | `{ "email", "password" }` | `201` `{ "id", "email", "role": "passenger" }` |
| `POST /auth/login` | `{ "email", "password" }` | `200` `{ "access_token", "token_type": "Bearer", "expires_in": 3600 }` |
| `GET /auth/me` | none | `200` `{ "id", "email", "role" }` |
| `POST /auth/password` | `{ "current_password", "new_password" }` | `204` |
| `GET /admin/staff` | none | `200` `[ { "id", "email", "role", "disabled": bool, "created_at" } ]` |
| `POST /admin/staff` | `{ "email", "role": "operator" \| "admin", "initial_password" }` | `201` same item as the list |
| `POST /admin/staff/{id}/disable` | none | `204`; `409 last_admin` |
| `POST /admin/staff/{id}/password` | `{ "new_password" }` | `204` |
| `GET /admin/devices` | none | `200` `[ { "id", "name", "device_type", "disabled": bool, "keys": [ { "key_id", "key_hint", "created_at", "revoked_at": null \| time } ] } ]` |
| `POST /admin/devices` | `{ "id", "name", "device_type": "bus" \| "validator" }` | `201` the device item; `409 device_exists` if the id exists |
| `POST /admin/devices/{id}/disable` | none | `204` |
| `POST /admin/devices/{id}/keys` | none | `201` `{ "key_id", "key", "key_hint" }`: **the only time `key` is returned** |
| `POST /admin/device-keys/{key_id}/revoke` | none | `204`; repeating it is also `204` (idempotent) |

Idempotency and repeats:

- Disabling an already disabled account or device returns `204`.
- Registration and staff creation with an existing email return `409 email_taken` and change
  nothing.
- Issuing a key is not idempotent: each call creates a new key.

Fields that must never appear in any response, log line or event: passwords, password
hashes, tokens, full device keys (except the issue response above).

Additive fields of the device item, added by later features (all optional, so
`AUTH_CONTRACT_VERSION` does not change):

- `bus_id`: the bus a validator is linked to; absent for buses and unlinked validators (007,
  `specs/007-qr-validation/contracts/validation-api.md`).
- `capacity` and `seated`: on a bus item, the passenger capacity and seated places in effect (136
  and 54 when never changed); absent for validators. Read-only here; changed through
  `PUT /admin/devices/{id}/capacity` (012, `specs/012-occupancy/contracts/http-api.md`, "Bus
  capacity"; owner decision 2026-12-05, to be reviewed by Miguel).

Existing DTOs elsewhere are untouched. `web/src/api/types.ts` mirrors the new types when 009b
starts (André).
