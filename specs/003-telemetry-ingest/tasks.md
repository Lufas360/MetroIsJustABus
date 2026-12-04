# Tasks: telemetry ingestion and simulation

Draft ordering; all unchecked. Requirements TEL-001..009 in [spec.md](spec.md).
Tests stay on the branch that introduces each behavior. Branches below are proposed,
not existing implementation branches. Stack simulator integration on gateway/contracts
when dependent; preserve separate reviewable slices.

## Gates and contracts

- [ ] T001 Record spec review and affected-owner Plan approvals per review-request.md.
- [ ] T002 Close operational retention and existing-stream migration with Simão; update
  delivery contract, tasks and migration/recovery tests before final Plan approval.
- [ ] T003 Agree simulator Svc access with Miguel; update both 002 access matrix and
  producer/consumer contract tests. Confirm no hidden nginx route exposes controls.

## Gateway (`003-gateway-auth`, TEL-001..004)

- [ ] T004 Add failing HTTP tests for every auth outcome, identity mismatch, revocation,
  dual credentials and cache boundaries (119/120/121 s, revoked then outage, cold start).
- [ ] T005 Extract testable router/publisher; adopt shared guards/verifier and remove
  gateway static-key lookup. Wire CORE_API_URL and 002 auth settings in Compose.
- [ ] T006 Test and implement malformed payload/size/identifier/sequence/coordinate/time
  bounds, deterministic envelope time and broker ack/error/lost-ack behavior.

## Simulator state (`003-simulator-state`, TEL-006/007/009)

- [ ] T007 Test sequence allocation, journal/progress transaction rollback, concurrent
  controls, leader handover, old-leader in-flight send and restart without identity reuse.
- [ ] T008 Implement dedicated simulator DB/migration, lazy retrying initialization,
  single leadership lock, row serialization and bounded pool/SQL waits.
- [ ] T009 Add fresh-volume bootstrap and existing-volume provisioning to deployment;
  verify repeated provisioning preserves data and fails safely on ownership mismatch.
- [ ] T010 Implement delivery worker, capped backoff, coalesced pending positions,
  immutable operational queue and backlog-full pause; verify unrelated vehicles continue.

## Real schedules and faults (`003-simulator-engine`, TEL-005..008)

- [ ] T011 Add API-fixture tests for all five lines, timetable selection, no service,
  network errors, after-midnight service dates, DST and invalid shape/stop projection.
- [ ] T012 Replace placeholder loop with schedule assignments and shape interpolation;
  persist progress, ordered stop/status/door events; label demo sensor fixtures.
- [ ] T013 Test and implement Svc fleet/fault APIs, timed faults/reset/expiry and
  successful-key replay/conflict; simultaneous requests have one transactional effect.
- [ ] T014 Test offline >30 s, delay, breakdown and exact duplicate injection, including
  restart during every fault and no message available to duplicate.

## Cross-service acceptance and evidence

- [ ] T015 Build a process/Compose telemetry scenario using real 001 routes and 002
  keys; repeat after broker/core/DB outage and simulator recreation with retained data.
- [ ] T016 With 004/012, assert once-only historical effects after redelivery beyond
  broker dedup window; late operational events survive newer positions; stale position
  is unknown; ticket validations neither alter nor gate door counts.
- [ ] T017 Exercise the approved retention migration and consumer outage beyond raw
  position retention without lost operational events; record source/consumer event counts.
- [ ] T018 Update smoke/CI for Svc simulator inspection and real schedules (including
  deterministic no-service handling); remove placeholder-dependent success assumptions.
- [ ] T019 Run README fmt, Clippy, workspace unit/doc tests/build, Python process tests
  and relevant container smoke/auth/network/telemetry checks; record failures/corrections.
- [ ] T020 Record independent code review, real check/run URLs and measured recovery;
  tick Built only after implementation merge and green CI. Dev requires real deployment.

Luís authorized beginning gateway auth against the existing 002 contract on 2026-11-11.
T004-T006 are being implemented on `003-gateway-auth`; this does not tick the complete
feature gates. New simulator/retention contract work still awaits affected-owner review.
Actual test outcomes belong in the evidence log, not this prospective task list.
