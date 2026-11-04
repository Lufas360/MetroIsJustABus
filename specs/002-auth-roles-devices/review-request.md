# Review request: 002 auth, roles and device keys

**Draft for Miguel to review before sending.** Nothing here is approved, and nothing is pushed
or published yet. Suggested channel: the PR description of the draft PR, plus a short message
in the team chat linking it.

---

Hi all. Feature 002 (accounts, roles, device keys, FR-40/42/43/17) is implemented locally and
ready for review. Please read the part that concerns you and reply **approve**, **approve with
changes** or **object**. Until the four of you have answered, the Plan box in `docs/team-plan.md`
stays unticked and `crates/contracts/src/auth.rs` is not merged. Others may code against the
contract once it is merged (U2). The seeded dev users and keys (U5) land with the same PR.

## What to read

- Contract: `specs/002-auth-roles-devices/contracts/` (`identity-contract.md`, `access-matrix.md`,
  `http-api.md`). Implemented in `crates/contracts/src/auth.rs`, verification code in
  `crates/platform/src/auth/`.
- Decisions and alternatives: `specs/002-auth-roles-devices/research.md`, and
  `docs/adr/0003-authentication.md` (status *proposed* until you approve).
- Credentials for local work: README section "Development credentials".

## What was verified, and what was not

Run on my laptop (Windows, PostgreSQL 17 in Docker): formatting, Clippy with warnings denied,
179 Rust tests (database-backed access matrix for six kinds of caller, 100 concurrent
registrations, last-administrator and revoke races, bootstrap), rustdoc with warnings denied,
the Python process tests, `docker compose up --build` with `scripts/smoke.py`, and the new
`scripts/auth_e2e.py` (role matrix through the published contract, plus a scan of the core logs
and the `accounts` and `device_keys` tables for passwords and keys).

**Not run:** GitHub Actions (nothing is pushed yet, so the CI run URL is still to come), the web
checks, the NFR-12 load shape (SC-006 is *not measured*), and quickstart scenario 9 (gateway
outage window), which belongs to feature 003. Nothing here claims production readiness.

## For everyone: the contract (task T003)

Please approve or object to the whole contract. One addition since the draft you may have seen:
a new error value `device_exists` (HTTP 409) for registering a device id that already exists,
because the spec gave no code for it. Everything else follows `identity-contract.md`.

Key points: HS256 session token, 3600 s, `Authorization: Bearer`; roles `passenger`, `operator`,
`admin` (a device is not a role); device keys in `X-Device-Key`; one `401 unauthenticated`
message for every credential failure; `403` for a valid credential of the wrong kind.

## Simão

- The whole contract and the access matrix, in particular the rows for network and telemetry
  routes (public network reads, `Dv(bus)` for telemetry ingest).
- **ADR 0003, shared HS256 secret.** Any holder of `AUTH_SESSION_SECRET` can forge a session.
  I chose it for simplicity and recorded the residual risk; say if you want EdDSA instead.
- **Deviation from "Secrets MUST NOT be committed"**: dev default secrets and seeded passwords
  are committed so `docker compose up` works with no setup. Guard: `APP_ENV=production` makes
  `core-api` exit at startup if a default or the seed is in use. Recorded in the ADR and has to
  be stated in the PR description (constitution Governance).

## Luís

- **Verify endpoint** `POST /internal/v1/device-keys/verify` for the gateway (003): the core is
  asked on every request; only when it is unreachable may a key whose last `valid` answer is at
  most 120 s old be used; `invalid` and `revoked` are never remembered. `platform::auth` has a
  ready client (`DeviceKeyVerifier`) with this rule and a 2 s timeout.
- **Dev seeds**: `bus-01..03` with `dev-key-01..03` (equal to your `DEVICE_KEYS` default) and
  `validator-01` with `dev-validator-key-01`. Please confirm these suit the gateway and the
  validator UI.
- **CI and Compose changes in this PR** (your area): a PostgreSQL service for the `checks` job
  and `DATABASE_URL` (research R11; if you prefer the database tests in the `containers` job,
  say so and I will move them), `scripts/auth_e2e.py` after the first `smoke.py` in the
  `containers` job, `AUTH_SESSION_SECRET`, `AUTH_SERVICE_TOKEN` and
  `SEED_DEV_IDENTITIES` (default `true` for local runs) in `compose.yaml`, and `web/nginx.conf`
  overwriting `X-Forwarded-For` with `$remote_addr` so the per-address limit cannot be spoofed.
- Open number: sign-in limits are 5 failures per email and 30 per address in 15 minutes
  (research R7). Tell me if you want other values.

## Ivo

- **Session verification in `platform::auth`** (`SessionVerifier`, `authorize` layer,
  `Caller` extractor) for notifications (008): sessions are checked by signature, expiry,
  issuer and role only, with `AUTH_SESSION_SECRET` (already passed to `notifications` in
  `compose.yaml`; the service does not read it yet).
- Matrix rows for notifications: subscription and inbox routes are passenger-only and a
  passenger reaches only their own data; health routes stay public. I added this requirement
  to the 003 and 008 entries in `docs/team-plan.md`; please check the wording for 008.
- `payment-mock` and `bus-simulator` control APIs are out of scope here and listed as such in
  the matrix (decisions for 006b and 003).

## André

- **Token transport and storage**: bearer token in the `Authorization` header, no cookies, no
  refresh in v1 (the token lasts one hour, then sign in again).
- **Error values and route shapes** in `contracts/http-api.md` for `web/src/api/types.ts` (009b):
  sign-in failures are `401 invalid_credentials`; too many attempts `429 rate_limited` with
  `Retry-After`; weak password `422 weak_password` with the broken rule in `message`; a request
  body that cannot be read is `422 invalid_request`.
- The seeded accounts in the README to build the login against.

## What happens after your answers

Approvals are recorded in the PR description (who and when). Then: contract merged, U2 ticked;
seeds merged, U5 ticked; Plan ticked; Built only after a green CI run and the evidence row
(`docs/evidence/ai-log.csv`, which already lists what was and was not verified). I will tell
you in the chat when the contract is merged.
