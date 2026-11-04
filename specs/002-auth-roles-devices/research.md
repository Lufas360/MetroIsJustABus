# Research: Auth, Roles and Device Keys

Date: 2026-11-04. Decisions the spec left to the plan. "Reviewers" are the owners listed in
`plan.md` who must approve the contract. Crate versions are deliberately **not** stated
here: they are pinned when added with `cargo add` and verified by `cargo build --locked`
in CI (no Rust toolchain was available to the drafting agent to check them).

## R1. Session token format and transport

- **Decision**: signed JWT (HS256) issued by `core-api`, sent as
  `Authorization: Bearer <token>`. Lifetime 60 minutes, no refresh in the MVP. Clock-skew
  leeway 30 s. Verified by signature, expiry and issuer in any service.
  Shared secret `AUTH_SESSION_SECRET` (at least 32 bytes) from the environment.
- **Rationale**: stateless verification lets notifications and the gateway check sessions
  without calling the core (Clarification Q1, constitution I, NFR-10). A bearer header
  needs no CSRF defence because the browser never attaches it on its own. The SPA keeps
  the token in memory and `sessionStorage`.
- **Alternatives**: EdDSA key pair (only the core could sign, the others hold the public
  key). Safer, because a compromised verifier cannot forge sessions, but needs key
  generation and distribution for local, development and production. **Decided: HS256**
  (Miguel, feature owner, 2026-11-04), for simplicity at this scope. Residual risk,
  accepted and to be recorded in ADR 0003: any service holding `AUTH_SESSION_SECRET`
  (core-api, notifications) could forge a session, so the secret is injected per
  environment and never logged. Switching to EdDSA later is a contract MAJOR change.
  Reviewers may still object when approving the Plan.
  HttpOnly cookie (XSS-safe, but needs CSRF protection and cross-service cookie handling).
  Opaque server-side sessions (instant revocation, but every service would need the core).
- **Consequence**: sign-out is client-side (discard the token). The server cannot revoke a
  token before expiry; the core checks account state on every request instead (R8).

## R2. Password hashing

- **Decision**: Argon2id, salted per password, parameters at the OWASP minimum
  (memory 19 MiB, 2 iterations, 1 lane), stored as a PHC string. Hashing runs in
  `spawn_blocking` behind a semaphore of 4 so sign-in bursts cannot starve the runtime.
  Sign-in for an unknown email still verifies against a fixed dummy hash (AUTH-004).
- **Rationale**: current standard for password storage; PHC strings carry their own
  parameters so they can be raised later without a migration.
- **Alternatives**: bcrypt (72-byte limit, weaker against GPUs), PBKDF2 (weaker).
- **Password rules**: 10 to 128 characters, not equal to the email or its local part, not in a
  small embedded list of very common passwords. No composition rules.

## R3. Device key format and storage

- **Decision**: key = `mk_` + base64url of 32 random bytes from the OS random source.
  Stored as SHA-256 (32 bytes, unique index) plus a short non-secret `key_hint` (the first 8
  characters) so the admin list can tell keys apart. The full key is returned once.
- **Rationale**: a 256-bit random key cannot be guessed, so a fast hash is enough and keeps
  per-request verification cheap (Argon2 would cost tens of milliseconds per telemetry
  message). Lookup by hash needs no secret comparison in application code.
- **Alternatives**: Argon2 per key (needless cost), storing keys encrypted (needs a key to
  manage and is reversible, which AUTH-012 forbids).
- **Seeded dev keys** are short fixed strings (`dev-key-01`, ...), hashed the same way; the
  verifier does not enforce the `mk_` format, so they work unchanged.

## R4. How other services verify device keys (AUTH-015, Clarification Q2)

- **Decision**: `core-api` exposes `POST /internal/v1/device-keys/verify`. Input is the key;
  output is `valid` (with `device_id` and `device_type`), `invalid` or `revoked`. A device
  whose record is disabled returns `revoked`. Consumers use it stale-if-error only: while the core is reachable they call it on every request
  (so a revocation applies at once); only when the core cannot be reached may they accept a key
  whose last `valid` outcome is at most **120 seconds** old. `invalid` and `revoked` are never
  remembered.
- **Rationale**: 120 s covers the 60 s service-recovery target (NFR-13) with margin while
  keeping the revocation gap during an outage short and documented. A bus's `device_id`
  equals the telemetry `vehicle_id`, which preserves the check the gateway already makes
  (key matches the claimed vehicle).
- **Alternatives**: the core publishes key-issued and key-revoked events and each consumer
  keeps its own copy (no runtime dependency, but adds an event contract, replay and
  inbox logic for little gain at 35 buses). Giving the gateway read access to the core
  database (breaks constitution I).

## R5. Protecting the verify endpoint

- **Decision**: the endpoint lives under `/internal/`, which nginx does not proxy (it only
  forwards `/api/`) and which requires `X-Service-Token` equal to `AUTH_SERVICE_TOKEN`.
  It is not rate-limited by client address: the gateway is the only caller, so a limit would let
  one bus with a wrong key block verification for every bus. Guessing keys needs the service
  token first, and keys carry 256 bits of randomness.
- **Rationale**: without a check, the endpoint is a key-guessing oracle on a port that
  Compose publishes on the host loopback.
- **Alternatives**: mutual TLS (heavy for this scope), no protection (rejected).
- **Residual risk**: one shared token for all internal callers. Accepted; recorded here.

## R6. Declaring access on every endpoint (AUTH-008)

- **Decision**: one static route table in `core-api` lists method, path, handler and an
  `Access` value (`Public`, `Account`, `Roles([...])`, `Device([...])`, `Service`). The
  router is built only from this table, and each entry is wrapped in an authorization layer.
  Anything not in the table gets the fallback response 404 or 401 and cannot reach a
  handler. A unit test walks the table and a process test calls every entry as each caller
  kind.
- **Rationale**: a single source of truth makes "an endpoint without a rule" impossible to
  build and cheap to test. It also gives 010 and the docs a ready-made access matrix.
- **Alternatives**: per-handler extractors only (an endpoint added without one is silently
  open); route-by-route `layer()` calls (the same risk).
- **Shared code**: the verifier, `Principal` type and layer live in `crates/platform::auth`
  so notifications reuses them; crypto dependencies stay out of `crates/contracts`.

## R7. Rate limiting

- **Decision**: in-memory sliding window in `core-api`, keyed by normalized email and by
  client address. 5 failed sign-ins per email per 15 minutes and 30 per address per 15
  minutes; further attempts get `429` with `Retry-After`. A success resets the email
  counter. Client address comes from `X-Forwarded-For` set (overwritten, not appended) by
  nginx. The same limiter covers the password-change endpoint (not the verify endpoint, see R5).
- **Rationale**: simplest control that meets AUTH-004. The numbers are proposals.
- **Limitation**: per process, lost on restart, not shared across several core instances.
  Acceptable with one instance; recorded as a known limit.
- **Alternatives**: database counters (survive restarts, add writes to the sign-in path).

## R8. Concurrency and consistency (AUTH-005, AUTH-013, AUTH-018, AUTH-021)

- **Registration**: unique index on the normalized email; the insert is the arbiter, a
  unique violation returns `email_taken`. No check-then-insert.
- **Last administrator**: disabling an admin runs in one transaction that first takes a
  transaction-level advisory lock, then counts active admins, then updates. Concurrent
  disables serialize, so at least one active admin always remains.
- **Revocation**: one `UPDATE ... SET revoked_at = now() WHERE revoked_at IS NULL`.
  Verification reads committed state, so an in-flight request sees the key as either valid
  (before the commit) or revoked (after), never in between (Story 4, scenario 2).
- **Per-request account check**: the core reads the account by primary key on every
  authenticated request and refuses disabled accounts (Clarification Q1). A database
  failure refuses the request (fail closed).

## R9. First admin and seeded identities (AUTH-016, Clarification Q4)

- **Decision**: after migrations, a background task takes the same advisory lock and:
  (1) if `SEED_DEV_IDENTITIES=true`, inserts the dev identities (below) with
  `ON CONFLICT DO NOTHING`; (2) otherwise, if no active admin exists and
  `INITIAL_ADMIN_EMAIL` and `INITIAL_ADMIN_PASSWORD` are set, creates that admin;
  (3) if neither applies, logs an error and `/readyz` reports not ready with a reason.
  Seeding at runtime (not in a migration) keeps seeded passwords out of production
  databases.
- **Startup guard**: when `APP_ENV=production`, the process exits at startup if
  `SEED_DEV_IDENTITIES=true` or if `AUTH_SESSION_SECRET`/`AUTH_SERVICE_TOKEN` equal the
  dev defaults. This is a configuration check, so it does not need the database.
- **Seeded identities** (local and development only): `passenger@metro.test`,
  `operator@metro.test`, `admin@metro.test` with the dev passwords listed in the contract's "Development identities" section (each at
  least 10 characters); devices
  `bus-01`, `bus-02`, `bus-03` (type bus) with keys `dev-key-01`..`dev-key-03`, matching
  today's `DEVICE_KEYS` default so the simulator and gateway keep working; and `validator-01`
  (type validator) with key `dev-validator-key-01`.

## R10. Security events for feature 013 (AUTH-019)

- **Decision**: `contracts::auth::SecurityEvent` (kind, actor, subject, time, no secrets) and
  a `SecurityEventSink` trait in `core-api` whose method takes `&mut PgConnection` (usable inside a caller's transaction; sign-in paths
  open a short transaction of their own). Feature 002 ships a sink that writes a structured log line (emails hashed or omitted, never plaintext); feature 013
  replaces it with an insert into the audit table, in the same transaction, without
  touching call sites.
- **Rationale**: keeps 002 independent of 013's table design while guaranteeing the events
  exist at the right point (inside the transaction) for 013's rollback test.
- **Alternatives**: an `audit_log` table now (steals 013's schema decisions), events on NATS
  (not transactional with the change).

## R11. Where the tests run

- **Pure logic** (password rules, hashing, token claims, access table, cache window,
  rate limiter): `cargo test`, no services.
- **Process tests** (existing `tests/test_services.py` style): every protected endpoint
  answers 401 without credentials, and answers 503 or 401, never 200, with the database
  down.
- **Database-backed tests** (registration race, last admin, revoke race, seeded
  identities, access matrix per role): need PostgreSQL. CI's `checks` job has none today.
  **Proposal for reviewers (CI is Luís's area)**: add a PostgreSQL service container to
  `checks` and use `sqlx::test`; fallback is to run them in the `containers` job against
  Compose with a Python API test.
