# Luís: local implementation status

2026-11-11. Luís requested implementation/testing/PRs and confirmed that everything is
local. This records local implementation and validation; stakeholder and independent review remain open.

| Work | Local result | Review scope |
| --- | --- | --- |
| 003 gateway | Core-owned bus auth, identity matching, revoke/disable, bounded outage cache, stable retry envelopes and input validation | FR-09/12/17/43; PR #54 |
| 003 durable state | Transactional progress/sequence/queue, retry claims, idempotent controls and legacy-counter upgrade safety | `003-simulator-state` / `003-simulator-engine` |
| 003 schedule/faults | Real 001 shapes and dated trips, stop/door/status events, delay/breakdown/offline/duplicate/reset, restart recovery | `003-simulator-engine` |
| 003 retention | Existing stream upgraded in place; no operational age expiry, one-day position TTL and legacy position cleanup | `003-telemetry-retention` |
| 014 local delivery | Source/checksum package, existing-volume provisioning, archived mounts/probes and verified rollback logic | `014-local-delivery` |
| 010 first UI slice | Role-checked sign-in, admin device/key lifecycle, in-memory secrets and existing fleet map reuse | `010-admin-devices` |

## Checks

Actual check outcomes, corrections and the tested source version are appended to
[the evidence log](evidence/ai-log.csv). Required Rust formatting/Clippy/unit/doc/build
and process checks run locally; separate PostgreSQL/NATS and Compose scenarios exercise
real storage, authentication, faults, restart and outage/recovery. Web checks include
interactive DOM tests and the Node 22 container build.

Tested application source: `393c9a1de28bf3cb8c02b2d1a699413b5d1d18ff`.
The packaged release is running locally at <http://127.0.0.1:19082/admin>, in the
isolated `metro-local-delivery-check` Compose project. The real rollback exercise
injected a failing candidate smoke script, restored this tested release and passed
its archived smoke checks. The synthetic candidate tag is only a failure fixture.

Validation: 311 Rust tests passed; the separately enabled NATS retention integration
passed including broker restart. All 86 Python tests passed across the suite and
an explicit database-backed rerun of its one environment-skipped timetable test.
All 11 web tests, formatting, Clippy, documentation, build and local container checks
passed. No GitHub Actions result is inferred from these local runs.

Native visual/browser QA is unverified: the browser host was unavailable and Arc use
was not approved. API and DOM checks do not establish visual correctness in a real browser.
Existing moderate ESLint/typescript-eslint audit findings are recorded without forcing
unrelated dependency downgrades.

## Remaining gates and dependencies

- Independent owner/code review and PR merge remain open. Full feature Built/Dev boxes
  are not ticked just because a local implementation or draft PR exists.
- 004/012 own transactional operational history, durable consumer inboxes, delay,
  occupancy and role-specific statistics. Retaining broker messages is not those features.
- 007 validator UI awaits the reviewed validation API/token/result contract; none is in
  main. No camera workflow is wired to an invented request/response shape.
- Remaining 010 network/disruption editing, ticket administration and audit/statistics
  pages need their owning 001/005/006/012/013 APIs. Current scaffold 501 responses are not
  domain behavior.
- U6, a real development runner/deployment, production/TLS/backups/monitoring and a
  production rollback exercise remain pending; no remote infrastructure was supplied.
- 015 performance/failure targets need their own measured runs. No load target or
  availability percentage is inferred from these checks.

## Published review stack

GitButler published the dependent draft implementation PRs on 2026-11-11:
[durable state #55](https://github.com/Lufas360/MetroIsJustABus/pull/55),
[simulator #56](https://github.com/Lufas360/MetroIsJustABus/pull/56),
[retention #57](https://github.com/Lufas360/MetroIsJustABus/pull/57),
[local delivery #58](https://github.com/Lufas360/MetroIsJustABus/pull/58),
[admin devices #59](https://github.com/Lufas360/MetroIsJustABus/pull/59), and
[evidence #60](https://github.com/Lufas360/MetroIsJustABus/pull/60).
They build on existing specification/plan PRs #51/#52 and gateway PR #54.
Publication does not establish CI success or reviewer approval.
