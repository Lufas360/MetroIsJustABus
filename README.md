# MetroIsJustABus

Course project for Automated Software Engineering 2026/2027, based on
`Automated_Software_Development_Project_Complete.v1.0.pdf` (2026-09-29).
Requirements: [docs/requirements.md](docs/requirements.md). Architecture and work split:
[docs/project-start.md](docs/project-start.md).

The scaffold runs every component with a thin end-to-end path (simulated buses ->
telemetry gateway -> NATS -> core API -> live map). Domain features are stubbed:
scaffolded endpoints return `501` with the requirement ID that implements them.

| Component | Port | Path |
| --- | --- | --- |
| `core-api` | 8080 | `services/core-api` |
| `notifications` | 8081 | `services/notifications` |
| `passenger-web` (React) | 8082 | `web` |
| `telemetry-gateway` | 8083 | `services/telemetry-gateway` |
| `bus-simulator` | 8084 | `services/bus-simulator` |
| `payment-mock` | 8085 | `services/payment-mock` |
| PostgreSQL / NATS | 5432 / 4222 | `deploy/`, Compose |

Shared Rust code: `crates/platform` (server, health, DB/NATS helpers) and
`crates/contracts` (events and DTOs; change with care, NFR-02).

## Start locally

Install Rust via [rustup](https://rustup.rs/), Node.js 22.22.2+ (or 24.15+/26+), and Docker with Compose v2.
The Rust toolchain is pinned in `rust-toolchain.toml`; commit `Cargo.lock` and
`web/package-lock.json` changes.

```sh
# Backend checks
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --locked
python3 -m unittest discover -s tests -v

# Web checks
(cd web && npm ci && npm run lint && npm run typecheck && npm test && npm run build)

# Whole system
cp .env.example .env   # change ports here if 5432 etc. are taken
docker compose up -d --wait postgres
bash scripts/provision-databases.sh  # safe on existing pgdata; never resets data
docker compose up --build -d --wait
python3 scripts/smoke.py
```

If the existing `pgdata` volume predates the `payment_mock` database, start PostgreSQL and create the missing database without deleting the volume:

```sh
docker compose exec -T postgres psql -U metro -d postgres -Atc "SELECT 'CREATE DATABASE payment_mock OWNER metro' WHERE NOT EXISTS (SELECT FROM pg_database WHERE datname = 'payment_mock')" | docker compose exec -T postgres psql -U metro -d postgres
```

## Network data

The real Metrobus network is a validated snapshot built into `core-api`
(`services/core-api/data/network/snapshot.json`), with its source record in `SOURCES.md` next
to it. `ACTIVE_TIMETABLE` selects the timetable an environment serves: `official` (default) or
`derived`, a denser demo timetable that is always labelled. Any other value stops `core-api`.

To rebuild the snapshot, keep the raw inputs outside the repository and run:

```sh
python3 scripts/network/build_snapshot.py --netex <metro-mondego-netex.zip> --osm-dir <folder with one {relation_id}.json per relation>
```

The tool stops only for an input it cannot read. A disagreement between sources prints a
warning, follows the precedence rule (`specs/001-network-and-schedules/research.md`, R3) and is
recorded in the source record. It does not check the data: the embedded-snapshot test in CI
(`cargo test -p core-api --test network_embedded`) is what refuses an invalid result, and says
what failed, why and how to fix it.

Components that display network data must show the attributions from
`GET /api/v1/network/sources` (OpenStreetMap and AGIT).
Keep these credits inline in the footer. The passenger pages omit the data-source heading, snapshot date and dedicated source panel.

Open <http://localhost:8082> to see the live map. `/healthz` is liveness and
`/readyz` reports database/NATS reachability on every Rust service.

Fast loop while working on one component: run the infrastructure and everything else
in Compose, stop the component you are changing and run it on the host, e.g.
`docker compose stop core-api && cargo run -p core-api` (defaults point at
`127.0.0.1` for PostgreSQL and NATS), or `cd web && npm run dev` (Vite proxies `/api`
to the local services). Use `docker compose down` to stop, `down -v` to also delete data.

## Live tracking and delays

`core-api` consumes bus telemetry from NATS (feature 004, `specs/004-live-tracking-delays/`):
positions keep a persisted watermark per bus; stop and status events are deduplicated by identity
and stop events are compared with the active timetable, storing the scheduled time used and a
signed delay (negative when early). Routes:

- `GET /api/v1/vehicles`: each bus with its last position, `stale` ("position unknown" after more
  than 30 s), `status`, and `trip_id`, `trip_known` and `delay_seconds` of its current trip.
- `GET /api/v1/live`: Server-Sent Events. Events: `snapshot` (first, and again after any resync),
  `vehicle`, `trip` and `trip_ended`. At most 50 open streams per client address (`429` beyond
  that) and 1000 per instance (`503`).
- `GET /api/v1/live/trips` and `GET /api/v1/live/trips/{dated_trip_id}`: active trips, and one
  trip with its observed stop events.

The three routes are served; their access-matrix rows are approved
(`specs/002-auth-roles-devices/contracts/access-matrix.md`). End-to-end checks against a running
stack, with the stream read through passenger-web (nginx):

```sh
python3 scripts/live_e2e.py
```

It exits 0 only when every check ran and passed, 1 when a check failed, and 2 when none failed
but some were not verified, so a run that skipped checks is never reported as a pass. A `501`
from `/api/v1/live` is a failure. Until #55 lands, "simulator positions live again within 60 s"
stays not verified, so the expected exit code is 2.

## Disruptions

`core-api` opens an automatic disruption when a trip's delay exceeds 5 minutes, from 004's delay
feed, and lists active disruptions to passengers at `GET /api/v1/disruptions`; staff create, edit,
close and dismiss them under `/api/v1/admin/disruptions` (feature 005, `specs/005-disruptions/`).
Two settings, each a positive whole number of seconds; any other value stops `core-api` at start
with a message naming the variable:

| Variable | Default | Meaning |
| --- | --- | --- |
| `DISRUPTIONS_CLOSE_HOLD_SECONDS` | `300` | How long the delay must stay at 5 minutes or less, or the trip stay ended, before an automatic disruption closes (DIS-004). A new crossing within the hold keeps it open. |
| `DISRUPTIONS_LAG_THRESHOLD_SECONDS` | `60` | How long a delay-feed entry may wait unprocessed before automatic processing counts as behind, which sets `automatic_may_be_out_of_date` in the passenger list (DIS-027). |

The 5-minute threshold itself is fixed (D-07). End-to-end checks against a running stack; for a
separate stack, export its project name so the script's `docker compose` commands reach it:

```sh
python3 scripts/disruptions_e2e.py
COMPOSE_PROJECT_NAME=metro-005 IMAGE_TAG=005 python3 scripts/disruptions_e2e.py
```

It delays a bus by posting a stop event through the gateway, records the time to the passenger
list entry (SC-002), and stops NATS and notifications to check that disruptions are still created
and every event is published once NATS returns. Exit codes as for `live_e2e.py`. Until 008
consumes disruption events, the inbox check stays not verified, so the expected exit code is 2.

## Occupancy

`core-api` derives occupancy from door counts only (feature 012, `specs/012-occupancy/`). It
consumes `telemetry.v1.passenger_count.>` on its own durable, `core-api-occupancy` (deliver policy
`All`), so a failing count never holds back positions or stop events. Each count is stored once
and permanently, matched to its dated trip and stop, and each trip and bus is recomputed in
recorded order, so delivery order does not change the result. A bus's capacity defaults to 136,
of which 54 seated, until an administrator changes it; a trip uses the capacity in effect at its
bus's first count. Routes:

- `GET /api/v1/trips/{dated_trip_id}/occupancy` (public): `low`, `medium`, `full` or `null` for an
  active trip, never a count. `LiveTrip` carries the same `occupancy_level`, so the trip list, the
  trip detail and the `/api/v1/live` stream show it, and a `trip` event is sent when it changes.
- `GET /api/v1/admin/occupancy` and `GET /api/v1/admin/occupancy/trips/{dated_trip_id}`
  (operators and administrators): the exact count, capacity and sensor-anomaly flags of active
  trips, and any trip's per-bus history.
- `GET` and `PUT /api/v1/admin/devices/{id}/capacity` (administrators): the capacity and its
  history; a change is audited (`bus_capacity_changed`). Bus items of `GET /api/v1/admin/devices`
  also show `capacity` and `seated`.
- `GET /api/v1/admin/occupancy/report?date=YYYY-MM-DD[&line=]` (operators and administrators):
  boardings against validated journeys per trip, an indicator of fare evasion, not proof.

End-to-end checks against a running stack; for a separate stack, export its project name as for
`disruptions_e2e.py`:

```sh
python3 scripts/occupancy_e2e.py
```

It posts a stop event and counts through the gateway as `bus-03` (`OCC_E2E_VEHICLE`, with the key
in `OCC_E2E_BUS_KEY`, never printed), checks the level on the live stream and the passenger route
and records the time from a count to its `trip` event, stops `core-api` while counts are posted
and checks each is stored once, and validates a ticket on a full bus. It stops the simulator while
it runs and starts it again. Exit codes as for `live_e2e.py`. Do not demonstrate occupancy on a
stack without 003's #55: a simulator that restarts its sequence reuses count identities, which
are then taken as duplicates.

## Simulator

The simulator reads current and previous Lisbon service dates from the network API,
uses the active official/derived timetable and follows real directed shapes. It is
idle outside service hours; it never falls back to a placeholder route. Its own
`simulator` PostgreSQL database retains sequences, assigned trip snapshots, pending
operational messages and idempotent controls across restarts. Stop and door-count
fixtures are deterministic demo data; they do not depend on ticket validation.

Fleet inspection and fault controls require `X-Service-Token` using the shared
`AUTH_SERVICE_TOKEN`. `POST /api/v1/vehicles/{id}/faults` also requires a UUID
`Idempotency-Key`; supported kinds are delay, breakdown, offline (duration 1..3600
seconds), duplicate and reset. Never expose the simulator port publicly. Consult
`specs/003-telemetry-ingest/contracts/http-api.md` for retries and control semantics.
## Development credentials

`docker compose up` starts `core-api` with `SEED_DEV_IDENTITIES=true`, which creates these
**development fixtures** (they are not a statement about production; the passwords and keys
are public in this repository). Set `SEED_DEV_IDENTITIES=false` to skip them.

| Kind | Identifier | Secret |
| --- | --- | --- |
| passenger | `passenger@metro.test` | password `dev-passenger-pass` |
| operator | `operator@metro.test` | password `dev-operator-pass` |
| admin | `admin@metro.test` | password `dev-admin-pass` |
| bus device | `bus-01`, `bus-02`, `bus-03` | keys `dev-key-01`, `dev-key-02`, `dev-key-03` |
| validator device | `validator-01` (linked to `bus-01`) | key `dev-validator-key-01` |

Sign in with `POST /api/v1/auth/login` and send the token as `Authorization: Bearer <token>`;
devices send `X-Device-Key: <key>`. The session secret and the internal service token also
have committed development defaults (`compose.yaml`, `services/core-api/src/bootstrap.rs`).
With `APP_ENV=production`, `core-api` refuses to start if any of these defaults or the seed
is in use; production creates its first administrator from `INITIAL_ADMIN_EMAIL` and
`INITIAL_ADMIN_PASSWORD` instead. Contract: `specs/002-auth-roles-devices/contracts/`.

## Ticket purchase

`POST /api/v1/orders` buys a single ride (EUR 1.50, stored as 150 cents), a 3-day pass (EUR 6.00)
or a monthly pass (EUR 30.00; see "Passes and renewal" below). The client sends an
`Idempotency-Key` UUID header and reuses it on every retry of the same purchase; the key is the
order id and the payment charge key. `GET /api/v1/orders/{id}` shows an order's state,
`GET /api/v1/tickets` lists the caller's tickets and `GET /api/v1/ticket-types` the prices. A
background reconciler in `core-api` finishes orders whose payment was approved but that have no
ticket. Contracts: `specs/006-ticket-purchase/contracts/`. Settings of `core-api`:

| Variable | Default | Meaning |
| --- | --- | --- |
| `PAYMENT_MOCK_URL` | `http://127.0.0.1:8085` (Compose: `http://payment-mock:8080`) | payment provider base URL |
| `PAYMENT_TIMEOUT_MS` | `4000` | bound for one provider call |
| `ORDER_LEASE_SECS` | `15` | single-flight lease on an order; must exceed the timeout or `core-api` refuses to start |
| `PENDING_STUCK_SECS` | `120` | age after which "no charge recorded" fails a pending order |
| `RECONCILE_INTERVAL_SECS` | `15` | reconciler period |
| `PURCHASE_FINGERPRINT_SECRET` | committed development default | HMAC key of the order request fingerprint; at least 32 bytes, and the default is refused when `APP_ENV=production` |

`payment-mock` keeps its charges in PostgreSQL (database `payment_mock`), so an approval it had
recorded survives a restart and `core-api` finds it on the lookup. An order fails as
`payment_not_recorded` only on a `404`. `core-api` starts without `payment-mock`; purchases
answer `202` (outcome not yet known) until it is back.

## Ticket QR and validation

A passenger fetches the signed QR token of a ticket they own with
`GET /api/v1/tickets/{id}/qr`. A validator device submits it with
`POST /api/v1/validations` (an `Idempotency-Key` UUID header, reused on every retry) and gets
`accepted` or `rejected` with a reason (`expired`, `used`, `invalid`, `unknown`). A single ride
is valid for 60 minutes from its first validation; a later scan on another bus inside that
window is an accepted transfer, and a rescan on the same bus within 2 minutes is the same
validation. Validation is online only: when the database cannot decide, the answer is `503`
and the validator shows "cannot validate" and retries with the same key. Exactly one of any
number of concurrent scans is the first validation. Every decided request is recorded in an
append-only table (triggers refuse `UPDATE`, `DELETE` and `TRUNCATE`; as for the audit log this
is **not** tamper-proof against a database administrator), and staff read it with
`GET /api/v1/admin/validations` and `GET /api/v1/admin/validations/stats`. An administrator
links a validator to a bus when registering it (`bus_id` on `POST /api/v1/admin/devices`); a
validator with no bus is refused. A QR code can be photographed and shown by someone else: the
60 minute window and the rescan rule bound the damage, they do not stop a copied code being
shown first. There is no limit on rejected rows. A passenger reads the validations of a ticket they
own with `GET /api/v1/tickets/{id}/validations` (newest first, `limit` and `cursor`; FR-46): time,
kind, outcome, reason and bus, and nothing of the validator, an account or a token. Another
account's ticket, a missing one and a malformed id all answer `404`. Contracts:
`specs/007-qr-validation/contracts/`.

| Variable | Default | Meaning |
| --- | --- | --- |
| `QR_SIGNING_SECRET` | committed development default | HMAC key that signs the QR token of a ticket; at least 32 bytes, the default is refused when `APP_ENV=production`, and a changed secret makes every old token `invalid` until the passenger fetches a new one |

## Audit log

`core-api` keeps an append-only audit log (FR-41) of staff changes and security events: who,
what, when, and for changes the values before and after. Each entry is written in the same
database transaction as the change it describes, so a change that fails leaves no entry, and
an audited action is refused with `503` if its entry cannot be stored. Recorded: sign-in,
failed and rate-limited sign-in, password changes, account creation and disabling, staff
password resets, device registration and disabling, and device key issue and revoke. The first
administrator created at start-up is recorded with the system as the actor; the development
identities from `SEED_DEV_IDENTITIES` are fixtures and are not.

- Administrators read it with `GET /api/v1/admin/audit` (filters `actor`, `subject`, `kind`,
  `from`, `to`; paging `limit` and `cursor`; times in UTC and Europe/Lisbon). Operators,
  passengers and devices are refused. Contract: `specs/013-audit-and-history/contracts/`.
- A failed or rate-limited sign-in stores only a keyed fingerprint of the attempted email
  (`email#...`), never the text typed. Rotating `AUDIT_FINGERPRINT_SECRET` splits the grouping
  of attempts at the moment of rotation; entries are not rewritten.
- A network address is stored only on entries made by operators and administrators.
- Entries are never changed or deleted by the application: triggers on the table refuse
  `UPDATE`, `DELETE` and `TRUNCATE`. This is **not** tamper-proof: `core-api` connects as the
  table owner, and a database administrator can drop the triggers or the table.
- History visibility for operators and passengers (FR-46) is exposed by the features that
  produce it. `services/core-api/tests/history_visibility.rs` checks their access classes and
  lists the producers that are not built yet (disruptions 004 and 005, occupancy 012,
  notifications 008) as pending, not passed; the validation history of feature 007 is checked.

| Variable | Default | Meaning |
| --- | --- | --- |
| `AUDIT_FINGERPRINT_SECRET` | committed development default | HMAC key of the attempted-email fingerprint; at least 32 bytes, and the default is refused when `APP_ENV=production` |

## CI and delivery

The telemetry gateway verifies bus keys through `CORE_API_URL` using
`AUTH_SERVICE_TOKEN` and the shared 002 auth layer. Gateway `DEVICE_KEYS` no longer
grants access; that setting belongs to simulator credentials. A revoked or disabled
key is refused on the next reachable verification. Only a previously verified key
may be used for up to 120 seconds during a core outage. Run
`python3 scripts/telemetry_auth_e2e.py` against the seeded Compose stack to check
gateway roles, vehicle identity, retries, key rotation, revocation and device disable.

`.github/workflows/ci.yml` adapts the Actions/Docker structure from the neighboring
`lufas360.github.io` project into actual checks:

Feature PRs target `develop`; a release is a PR from `develop` to `main`
([ADR 0005](docs/adr/0005-develop-and-main-branches.md)).

1. All pull requests, pushes to `develop` or `main`, and manual runs execute security
   checks, formatting, Clippy, unit/doc tests, process integration tests, and
   documentation checks.
2. Container checks build all images, run the smoke checks (including live telemetry),
   stop NATS, notifications and telemetry to check core availability, then check recovery.
3. On pushes to `develop` only, the tested images, Compose file, deployment scripts,
   checksums, and source SHA become a `deployment-<sha>` Actions artifact (kept 7 days).
4. A push to `develop` deploys that bundle to staging (blue-green, ADR 0004) and runs the
   system tests against it.
5. A push to `main` promotes the bundle staging tested for the released `develop` commit to
   production after a team member approves the `production` environment; nothing is rebuilt.

GitHub Pages cannot host these backend processes. See [infrastructure setup](docs/infrastructure.md) and the
[DEI VM setup](docs/vm-setup.md) for the running staging deployment.

## Start the project work

Read [the startup plan](docs/project-start.md), refine
[requirements and open questions](docs/requirements.md), and record significant
agent-assisted tasks in [the evidence log](docs/evidence/README.md).

Milestones from the brief: requirements **October 27**, working basic pipeline and
development deployment **November 17**, final operational system **December 11**.

## Repository and team collaboration

The private [Lufas360/MetroIsJustABus repository](https://github.com/Lufas360/MetroIsJustABus)
has been created, and the local repository has been initialized with GitButler.
Invite teammates through GitHub Settings -> Collaborators. Each contributor should
read this README, the project brief, and `AGENTS.md` before starting work.

Keep foundation, CI/delivery, and documentation changes in focused dependent
branches. Use `but diff` for changes and `but status` for stack topology. Update
with `but pull --check` followed by `but pull`. Publish an authorized stack from
its top branch using `but pr new <top-branch> --draft -t`; do not use `gh pr create`
for stacked PRs.

The GitButler target is `origin/main` and the push remote is `origin`. GitHub
`main` contains only empty initialization commits; the bootstrap is available for
review as a dependent draft stack: [Rust foundation](https://github.com/Lufas360/MetroIsJustABus/pull/1),
[CI and delivery](https://github.com/Lufas360/MetroIsJustABus/pull/2), and
[project documentation](https://github.com/Lufas360/MetroIsJustABus/pull/3).
GitHub publication succeeded with approved access outside the sandbox.

## Verification in this session

After correcting the initial CI formatting failure, local formatting, Clippy,
three Rust unit tests, doc tests, debug builds, documentation with warnings denied,
and all seven process/deployment tests passed with approved sandbox access.
Compose configuration validation passed. Earlier release builds and syntax checks
are recorded in the evidence log. Local Docker runtime checks remain unverified
because the daemon is unavailable. GitHub Actions [CI/delivery run](https://github.com/Lufas360/MetroIsJustABus/actions/runs/37443093107)
and [documentation stack run](https://github.com/Lufas360/MetroIsJustABus/actions/runs/37443097413)
passed Rust checks and container build, smoke, outage/recovery, and artifact checks.
Development deployment was skipped on these PR runs. See `docs/evidence/ai-log.csv`.

## Passes and renewal

A 3-day pass (`3-day-pass`, 600 cents) is valid for 72 real hours from its purchase. A monthly
pass (`monthly-pass`, 3000 cents) is valid for one Europe/Lisbon calendar month from its
purchase and renews itself: when the period ends the renewal job in `core-api` charges the
payment mock for the next month and extends the pass from the old end, with no gap. A declined
charge keeps the pass valid for a grace period of 72 hours and is retried 24, 48 and 71 hours
after the first failure; if every retry fails the pass expires. A renewal is only started
within 24 hours after a period ended, so a long outage of the job expires the pass instead of
charging for a month long past. An unknown payment outcome (timeout, lost response, provider
down) grants nothing and is looked up by the charge's key later. `DELETE
/api/v1/tickets/{id}/renewal` switches renewal off: the pass stays valid until the end of what
was paid and nothing more is charged. Each outcome is one `core.v1.pass.renewal` event for
notifications. `GET /api/v1/tickets` shows `valid_until` and, for a monthly pass, the renewal
state. A validator accepts a valid pass for any number of journeys (the 007 rules, but no 60
minute window) and rejects it as `expired` after its end. Contracts and decisions:
`specs/011-passes-renewal/`.

| Variable | Default | Meaning |
| --- | --- | --- |
| `RENEWAL_INTERVAL_SECS` | `30` | period of the renewal job |
| `RENEWAL_LEASE_SECS` | `15` | single-flight lease on one pass; must exceed `PAYMENT_TIMEOUT_MS` or `core-api` refuses to start |

**Limit, stated plainly:** the payment mock accepts only a card number, so a monthly pass keeps
the card number of its purchase in its renewal row (and in the open order until the ticket is
issued). Only the published test card numbers exist here, so it is a public test value, it is
not encrypted, and no response, event or log ever carries it; it is erased when renewal is
cancelled, the pass expires or the purchase fails. With a real payment provider this design
would have to be replaced by a provider token. Nothing here claims the renewal works against a
deployed environment: it is checked by tests and by `scripts/passes_e2e.py` against a local
Compose stack only.
