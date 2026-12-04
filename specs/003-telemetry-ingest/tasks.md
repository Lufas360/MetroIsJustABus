# Tasks: telemetry ingestion and simulation

Local implementation status, 2026-11-11. Checked implementation tasks mean code and
local checks exist in the PR stack; they do not mean owner approval, merge or deployment. Requirements TEL-001..009 in [spec.md](spec.md).
Tests stay on the branch that introduces each behavior. Branches below are proposed,
not existing implementation branches. Stack simulator integration on gateway/contracts
when dependent; preserve separate reviewable slices.

## Gates and contracts

- [ ] T001 Record spec review and affected-owner Plan approvals per review-request.md.
- [ ] T002 Obtain Simão's final consumer-owner review of the implemented in-place
  retention policy/migration. Luís approved the retention decision; actual NATS tests pass.
- [ ] T003 Obtain Miguel's shared-auth review of the implemented simulator Svc access.
  Luís owns the 003 access decision; route/API tests enforce it and nginx does not proxy it.

## Gateway (`003-gateway-auth`, TEL-001..004)

- [x] T004 Add HTTP tests for every auth outcome, identity mismatch, revocation,
  dual credentials and cache boundaries (119/120/121 s, revoked then outage, cold start).
- [x] T005 Extract testable router/publisher; adopt shared guards/verifier and remove
  gateway static-key lookup. Wire CORE_API_URL and 002 auth settings in Compose.
- [x] T006 Test and implement malformed payload/size/identifier/sequence/coordinate/time
  bounds, deterministic envelope time and broker ack/error/lost-ack behavior.

## Simulator state (`003-simulator-state`, TEL-006/007/009)

- [x] T007 Test sequence allocation, journal/progress transaction rollback, concurrent
  controls, competing tick/claim ownership, stale acknowledgements and restart identity.
- [x] T008 Implement dedicated simulator DB/migration, lazy retrying initialization,
  per-vehicle tick coordination, row serialization and bounded pool/SQL waits.
- [x] T009 Add fresh-volume bootstrap and existing-volume provisioning to deployment;
  verify repeated provisioning preserves data and fails safely on ownership mismatch.
- [x] T010 Implement delivery worker, capped backoff, coalesced pending positions,
  immutable operational queue and backlog-full pause; verify unrelated vehicles continue.

## Real schedules and faults (`003-simulator-engine`, TEL-005..008)

- [x] T011 Add API-fixture tests for all five lines, timetable selection, no service,
  network errors, after-midnight service dates, DST and invalid shape/stop projection.
- [x] T012 Replace placeholder loop with schedule assignments and shape interpolation;
  persist progress, ordered stop/status/door events; label demo sensor fixtures.
- [x] T013 Test and implement Svc fleet/fault APIs, timed faults/reset/expiry and
  successful-key replay/conflict; simultaneous requests have one transactional effect.
- [x] T014 Test offline >30 s, delay, breakdown and exact duplicate injection, including
  restart during every fault and no message available to duplicate.

## Cross-service acceptance and evidence

- [x] T015 Build a process/Compose telemetry scenario using real 001 routes and 002
  keys; repeat after broker/core/DB outage and simulator recreation with retained data.
- [ ] T016 With 004/012, assert once-only historical effects after redelivery beyond
  broker dedup window; late operational events survive newer positions; stale position
  is unknown; ticket validations neither alter nor gate door counts.
- [x] T017 Exercise in-place retention migration, short-TTL position expiry and broker
  restart while existing operational messages remain. Domain-consumer effect/count
  verification is still required by T016 with 004/012.
- [x] T018 Update smoke/CI for Svc simulator inspection and real schedules (including
  deterministic no-service handling); remove placeholder-dependent success assumptions.
- [x] T019 Run README fmt, Clippy, workspace unit/doc tests/build, Python process tests
  and relevant container smoke/auth/network/telemetry checks; record failures/corrections.
- [ ] T020 Record independent code review, real check/run URLs and measured recovery;
  tick Built only after implementation merge and green CI. Dev requires real deployment.

Luís authorized his queued local implementation on 2026-11-11 and confirmed there is
no remote VM/runner. Tests were written alongside/after implementation, not claimed red-first.
T016 remains dependent on 004/012's actual history/occupancy consumers. T020 requires
independent review and merge; no feature-level Built/Dev tracker box is ticked here.
