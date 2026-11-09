# Quickstart: validating 002

Run after implementation. None of this has been run yet; results go in
`docs/evidence/ai-log.csv` as real output, not expectations.

## Prerequisites

- Compose stack from the README: `docker compose up --build -d --wait` with
  `SEED_DEV_IDENTITIES=true` (the local default) and the dev `AUTH_SESSION_SECRET` and
  `AUTH_SERVICE_TOKEN` defaults.
- Seeded identities from [research R9](research.md) and the shapes in
  [http-api.md](contracts/http-api.md). `$CORE` is `http://127.0.0.1:8080`.

## Scenarios

1. **Register, sign in, call a protected route** (Story 1).
   `POST $CORE/api/v1/auth/register`, then `POST .../auth/login`, then
   `GET .../auth/me` with the bearer token. Expect `201`, `200`, `200` with role `passenger`.
   Repeat register with the email in upper case: expect `409 email_taken`.
2. **Uniform failure** (Story 1). Sign in with a wrong password and with an unknown email:
   both `401 invalid_credentials`, identical bodies. After 5 failures for one email, expect `429`.
3. **Deny by default and role matrix** (Story 2). Run the access test: for every route in
   [access-matrix.md](contracts/access-matrix.md) call it as anonymous, passenger, operator,
   admin, bus device and validator device; expect exactly the matrix outcomes (401, 403 or
   the route's own response).
4. **Device registration and key** (Story 3). As `admin@metro.test` register `bus-09`, issue
   a key, call `POST /internal/v1/device-keys/verify` with the service token: `valid` and
   `device_id: bus-09`. Use the same key as `X-Device-Key` on `POST /api/v1/validations`:
   `403 forbidden` (a bus key is not a validator). Wrong key: `invalid`.
5. **Revocation** (Story 4). Revoke the key; verify again: `revoked`. Run the race test:
   many verifications while revoking; every result is `valid` or `revoked`, none `valid`
   after the revoke returned.
6. **Staff accounts** (Story 5). Create an operator, sign in, call an operator route
   (allowed) and `GET /admin/staff` (`403`). Disable the account; the next request with its
   existing token to `core-api` is `401`. Try disabling the only admin: `409 last_admin`.
7. **Concurrency** (SC-004). 100 simultaneous registrations for one email: exactly one `201`,
   the rest `409`.
8. **Fail closed** (AUTH-018). Stop PostgreSQL: protected routes return `503` or `401`, never
   `200`; `GET /api/v1/lines` is not covered by this guarantee (it needs the database too, see
   NFR-10 scope).
9. **Gateway outage window** (Story 3 / Q2, owned by 003). With the core stopped, a bus whose
   key was verified under 120 s ago is still accepted; a key never verified is refused; after
   120 s the first is refused too. With the core running again, a key revoked meanwhile is refused on the next request.
10. **No secrets leak** (SC-007). After scenarios 1 to 8, search the container logs and
    database for the test passwords and keys: only the issue response contained a key.
11. **Production guard** (AUTH-016). Start `core-api` with `APP_ENV=production` and
    `SEED_DEV_IDENTITIES=true`: the process exits at startup. With neither seed nor initial
    admin secrets and an empty database: `/readyz` reports not ready with a reason.
12. **Bootstrap** (Story 5, scenario 6). Empty database, `INITIAL_ADMIN_EMAIL` and
    `INITIAL_ADMIN_PASSWORD` set: one admin exists after start; restart: unchanged.

Pass criteria are SC-001 to SC-007 in [spec.md](spec.md).
