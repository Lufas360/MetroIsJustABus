# Identity contract v1 (U2)

What every component may rely on. This document is the proposal that the affected owners
approve; once approved it is implemented verbatim in `crates/contracts/src/auth.rs`
(types, constants) and `crates/platform/src/auth.rs` (verification), with contract tests on
both sides (constitution III). Changes after approval: add optional fields only, or bump
`AUTH_CONTRACT_VERSION`.

`pub const AUTH_CONTRACT_VERSION: u16 = 1;`

## Roles

| Value (serialized, lower case) | Meaning |
| --- | --- |
| `passenger` | self-registered traveller |
| `operator` | staff, created by an admin |
| `admin` | staff, created by an admin (or bootstrap); may do everything an operator may |
| `device` | not an account; a bus or validator authenticated by a key |

`device` has the subtypes `bus` and `validator` (`DeviceType`, serialized `bus`, `validator`).

## Session token (accounts)

- Transport: `Authorization: Bearer <jwt>`. Constant `AUTHORIZATION_SCHEME = "Bearer"`.
- Algorithm HS256, secret `AUTH_SESSION_SECRET` (at least 32 bytes).
- Lifetime 3600 s. No refresh in v1. Leeway 30 s.
- Claims (`SessionClaims`):

| Claim | Type | Meaning |
| --- | --- | --- |
| `iss` | string | always `metro-core`; verifiers reject any other value |
| `sub` | uuid string | account id |
| `role` | `passenger` \| `operator` \| `admin` | role at sign-in |
| `iat` | integer seconds | issued at |
| `exp` | integer seconds | expiry |
| `ver` | integer | `AUTH_CONTRACT_VERSION` |

- A token with a missing claim, an unknown role (including `device`), a wrong issuer, a
  different algorithm or `none` is invalid.
- Services other than `core-api` check signature, expiry, issuer and role only. `core-api`
  also reads the account on every request and refuses disabled accounts.
- Tokens carry no email or other personal data.

## Device key

- Transport: header `X-Device-Key: <key>` (constant `DEVICE_KEY_HEADER = "x-device-key"`,
  the header the telemetry gateway already uses).
- Format of issued keys: `mk_` followed by 43 base64url characters. Verifiers must not rely
  on the format (seeded dev keys are shorter).
- `device_id` is the stable identifier; for a bus it equals the telemetry `vehicle_id`.
- A device key is valid only on endpoints whose access rule lists `device` with its type.
  Presenting both a bearer token and a device key is rejected as `invalid_request`.

## Principal (what a verified request means)

```text
Principal::Anonymous
Principal::Account { id: Uuid, role: Role }           // role in {passenger, operator, admin}
Principal::Device  { id: String, device_type: DeviceType }
```

## Access rule values (`Access`)

`Public` | `Account` (any signed-in account) | `Roles(&[Role])` | `Device(&[DeviceType])` |
`Service` (internal token). An endpoint without a rule is not served.

## Error outcomes

Body is the existing `ApiError { error, message, requirement? }`. `error` values:

| `error` | HTTP | When |
| --- | --- | --- |
| `unauthenticated` | 401 | no, malformed, expired or invalid credential; revoked key; disabled account. Header `WWW-Authenticate: Bearer`. One message for all causes. |
| `forbidden` | 403 | valid credential, role or device type not allowed |
| `invalid_credentials` | 401 | wrong email or password at sign-in, or wrong current password; same body for both |
| `rate_limited` | 429 | too many attempts; `Retry-After` in seconds |
| `email_taken` | 409 | registration or staff creation with an existing email |
| `device_exists` | 409 | registering a device with an id that already exists |
| `weak_password` | 422 | password breaks the rules; `message` says which rule |
| `invalid_request` | 422 | malformed body, bad role or device type, both credentials sent |
| `last_admin` | 409 | disabling the last active administrator |
| `not_found` | 404 | unknown device, key or staff id (admin endpoints) |
| `database_unavailable` | 503 | store unreachable; protected endpoints fail closed |

## Device key verification (internal, for gateway and other services)

`POST /internal/v1/device-keys/verify`, header `X-Service-Token: <AUTH_SERVICE_TOKEN>`
(constant `SERVICE_TOKEN_HEADER = "x-service-token"`), not reachable through nginx.

```json
// request
{ "key": "mk_..." }
// response 200
{ "outcome": "valid",   "device_id": "bus-01", "device_type": "bus" }
{ "outcome": "invalid" }
{ "outcome": "revoked", "device_id": "bus-01", "device_type": "bus" }
```

- `revoked` is also returned when the device is disabled.
- A wrong or missing service token returns `401 unauthenticated`.
- Cache rule for consumers (`DEVICE_KEY_CACHE_SECONDS = 120`), stale-if-error only: while the
  core is reachable, call it for every request and do not use a remembered result, so a
  revocation applies at once; remember the last `valid` outcome per key; only when the core
  cannot be reached, accept a key whose last `valid` outcome is at most 120 s old, and refuse
  every other key with `unauthenticated`. Never remember `invalid` or `revoked`.
- Consumers still compare `device_id` with the identity they act on (for the gateway, the
  telemetry `vehicle_id`).

## Security events (for feature 013)

`SecurityEvent { occurred_at, kind, actor, subject }` with `kind` one of `sign_in`,
`sign_in_failed`, `password_changed`, `account_created`, `account_disabled`,
`staff_password_set`, `device_registered`, `device_disabled`, `device_key_issued`,
`device_key_revoked`. `actor` and `subject` are ids (account uuid, device id, key uuid) or the
attempted email for failed sign-ins (persisted only by feature 013; log output hashes or omits
it); never passwords, tokens or keys.

## Development identities (local and development only)

Created only when `SEED_DEV_IDENTITIES=true`. Fixtures, not a statement about production.

| Kind | Identifier | Secret |
| --- | --- | --- |
| passenger | `passenger@metro.test` | password `dev-passenger-pass` |
| operator | `operator@metro.test` | password `dev-operator-pass` |
| admin | `admin@metro.test` | password `dev-admin-pass` |
| bus device | `bus-01`, `bus-02`, `bus-03` | keys `dev-key-01`, `dev-key-02`, `dev-key-03` |
| validator device | `validator-01` | key `dev-validator-key-01` |

Every password is at least 10 characters, so it passes the password rules. The bus keys equal
the `DEVICE_KEYS` default in `compose.yaml`.

## Development identities (local and development only)

Created only when `SEED_DEV_IDENTITIES=true`. Fixtures, not a statement about production.

| Kind | Identifier | Secret |
| --- | --- | --- |
| passenger | `passenger@metro.test` | password `dev-passenger-pass` |
| operator | `operator@metro.test` | password `dev-operator-pass` |
| admin | `admin@metro.test` | password `dev-admin-pass` |
| bus device | `bus-01`, `bus-02`, `bus-03` | keys `dev-key-01`, `dev-key-02`, `dev-key-03` |
| validator device | `validator-01` | key `dev-validator-key-01` |

Every password is at least 10 characters, so it passes the password rules. The bus keys equal
the `DEVICE_KEYS` default in `compose.yaml`.

## Configuration names

`AUTH_SESSION_SECRET`, `AUTH_SERVICE_TOKEN`, `SEED_DEV_IDENTITIES`, `INITIAL_ADMIN_EMAIL`,
`INITIAL_ADMIN_PASSWORD`, `APP_ENV` (`production` turns on the startup guard).
