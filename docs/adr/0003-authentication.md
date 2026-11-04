# ADR 0003: Authentication, roles and device keys

Status: **proposed**, 2026-11-04. Not accepted until the affected owners (Simão, Luís, Ivo,
André) approve the contract in `specs/002-auth-roles-devices/contracts/`. It records
research decisions R1, R4 and R5 of feature 002 (`specs/002-auth-roles-devices/research.md`);
the alternatives are argued there.

## Context

FR-42 (accounts and roles), FR-43 (access control on every endpoint), FR-40 (devices and
keys) and FR-17 (secure access) need one identity mechanism that the independently deployed
services can all use without sharing a database (constitution I) and without `core-api`
being up for them to start (NFR-10).

## Decision

- **Accounts and sessions.** `core-api` owns accounts (Argon2id password hashes) and issues
  short-lived (3600 s) HS256 JWTs carrying `sub` (account id), `role`, `iss = metro-core`,
  `iat`, `exp` and `ver`. The token travels as `Authorization: Bearer <token>`; no cookies,
  so there is no CSRF surface and the web app and any future client use the same transport.
  There is no refresh and no server-side session store. Other services verify a session by
  signature, expiry, issuer and role alone, using the shared secret `AUTH_SESSION_SECRET`.
  `core-api` additionally reads the account on every request, so disabling an account takes
  effect at the next request there. Other services see a disabled account only until its token
  expires (at most one hour).
- **Roles.** `passenger`, `operator`, `admin`; `device` is not a role. Every route is declared
  once in a single access table and the router is built only from it, so a route without a
  rule cannot exist (AUTH-008).
- **Device keys.** An administrator registers a device (`bus` or `validator`) and issues keys.
  A key is `mk_` plus 32 random bytes in base64url, shown once; only its SHA-256 is stored.
  Keys are revocable and a device may hold several (rotation). Devices send `X-Device-Key`.
- **Verification by other services.** The telemetry gateway and others call
  `POST /internal/v1/device-keys/verify` on `core-api` with `X-Service-Token`, for every
  request. While the core is reachable nothing is cached, so a revocation applies at once.
  Only when the core cannot be reached is the last `valid` outcome of that key used, for at
  most 120 s (stale-if-error); `invalid` and `revoked` are never remembered.
- **Internal token.** The verify endpoint requires `AUTH_SERVICE_TOKEN` (constant-time
  comparison) and is not proxied by the web nginx, which forwards `/api/` only.

## Residual risk

- **Shared HS256 secret.** Any holder of `AUTH_SESSION_SECRET` (`core-api`, `notifications`
  and every service that verifies sessions) can forge a session for any account and role. The
  alternative, an asymmetric signature (EdDSA) with a public verification key, removes that
  risk and was rejected for this release because it adds key generation, distribution and
  rotation work for a five-person team; the secret is limited to services that need it. A move
  to asymmetric signing changes the verifier in `platform::auth` only, and `ver` in the claims
  exists for that migration.
- **Revocation window outside the core.** A disabled account's token still passes services
  that verify by signature, until it expires (at most 3600 s). A revoked device key is
  accepted by a consumer for at most 120 s, and only while the core is unreachable.
- **In-memory rate limiter.** The sign-in limiter assumes one `core-api` instance; several
  instances would each allow the full number of attempts.
- **Per-address limit trusts `X-Forwarded-For`.** nginx overwrites it with the peer address;
  a client that reaches `core-api` directly can choose its own value. The per-email limit does
  not depend on it.

## Deliberate deviation from "Secrets MUST NOT be committed"

The constitution's Delivery constraints say secrets must not be committed. Feature 002
commits **development defaults** on purpose: `AUTH_SESSION_SECRET`, `AUTH_SERVICE_TOKEN`
(`compose.yaml`, `services/core-api/src/bootstrap.rs`) and the seeded accounts, passwords and
device keys (README, identity contract). Reason: local runs and CI must start with
`docker compose up` and no setup, and the other teams need known credentials to build against
(U5). The repository already does the same for the database password.

Guards, so the defaults cannot reach production unnoticed:

- the values are named as development-only, and `core-api` logs a warning while any is in use;
- seeds exist only when `SEED_DEV_IDENTITIES=true` and are runtime code, never a migration;
- with `APP_ENV=production`, `core-api` exits at startup if a development default or the seed
  is in use, or if the secret is shorter than 32 bytes;
- production creates its first administrator from `INITIAL_ADMIN_EMAIL` and
  `INITIAL_ADMIN_PASSWORD`, only when no active administrator exists.

This deviation is also stated in the pull request description, as the constitution's
Governance section requires. Nothing here claims production readiness.

## Alternatives rejected

- **EdDSA-signed tokens** (see Residual risk): stronger, more operational work now.
- **Cookie sessions**: need CSRF protection and a cookie domain for each service, and do not
  suit device clients.
- **Projecting device keys to each consumer by events** (event projection): consumers would
  keep a copy of key hashes, adding an outage mode where a revoked key stays valid until an
  event arrives, and a new contract. The pull model with a short stale-if-error window is
  simpler and keeps revocation immediate while the core is up.
- **Per-service JWT secrets**: would make every consumer a registered verifier at the core.

## Consequences

- One contract (`contracts::auth`) and one verification module (`platform::auth`) serve all
  services; consumers write no auth logic of their own.
- The telemetry gateway (003), notifications (008) and the web app (009b) adopt the contract
  in their own features; this ADR does not change them.
- Security events are emitted through a sink inside the transaction and only logged until
  feature 013 persists them.
