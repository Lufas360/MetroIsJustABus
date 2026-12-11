# Research decisions

## Baseline and ownership

**Decision**: Use the team plan for the passenger assignment and reconcile 009, 017 and 018 against a fresh develop-based candidate. At planning time PR #161 was open and ready for review at `4780bb3`, targeting `develop`. The 017 checkout still carries T013/T014. **Rationale**: root checkboxes and component health are weaker than committed evidence and PR metadata. **Alternatives**: starting from a backup stack, or treating the open PR as merged, would invalidate the comparison.

## Browser suite and accessibility

**Decision**: preserve Vitest for targeted timing and races, add Playwright Chromium for critical cross-service flows on Compose, and document a keyboard/narrow viewport pass. **Rationale**: existing CI web checks run npm tests, and Compose already runs API/network scripts. Neither establishes browser keyboard behavior or real browser session boundaries. **Alternatives**: manual-only coverage cannot fulfill the pipeline requirement. UI mocks alone cannot prove producer integration. Start with one browser and isolated data, expanding only for a demonstrated need.

## Recovery, environment and demo

**Decision**: use controlled fault injection for timing tests, a disposable Compose stack for dependency-down tests, and a fresh CI-aligned build for PostgreSQL 503 triage. **Rationale**: earlier smoke/browser passes and two process 503s came from different setups. Compare exact commands, revision and logs before changing code. **Alternatives**: skipping failed cases or changing expected statuses would hide defects. Rehearse a phone-to-camera QR validation with the validator owner and keep setup data and credentials out of evidence.

## Remaining closeout findings (2026-12-11)

**Decision**: Keep the two process-test 503s open until a clean, CI-aligned reproduction identifies the cause. The failures are `test_live_routes_answer_without_nats` and `test_the_process_serves_the_configured_timetable` in `tests/test_services.py`. Prior evidence shows the disposable PostgreSQL database had migrations but zero `stops` and `timetables`; one route returned `network_not_loaded`. A separate Compose database contained 36 stops and 30 timetables and passed smoke. A debug process also logged pool timeouts, while a release image used against a debug-initialized database reported migration checksum mismatch. These are distinct environment paths and do not establish a single root cause.

**Rationale**: Seed/readiness ordering, binary/config mismatch and resource pressure remain hypotheses. First record exact image/source SHA, command, configuration, migration state, seed counts, readiness and logs. Run the two tests serially against fresh PostgreSQL, compare populated and unpopulated paths, then ask the shared network/timetable owner (Simão, per `docs/team-plan.md`) to resolve any producer-owned failure. Do not edit shared backend behavior from the passenger-web closeout without ownership and contract review.

**Alternatives considered**: Treating the main Compose smoke as proof of the process tests would conflate databases. Changing expected statuses or skipping the two tests would conceal the failure. No alternative is accepted without evidence.

**Decision**: Treat the broad keyboard/responsive audit, hosted CI run, physical QR scan and independent review as separate acceptance evidence. The code already wires Playwright after Compose smoke, but hosted CI on the integrated candidate has not run. Earlier local checks only covered a 390px viewport, visible focus, keyboard entry and a forced retry; this is not the full T013 screen/state matrix. Browser QR rendering and validator handoff do not prove a camera can scan a physical display.

**Rationale**: SC-019-04 requires keyboard, narrow viewport and CI browser coverage, while constitution V requires actual checks and human review. Keep T014 conditional on defects observed during the audit. Record unavailable CI access or equipment as unverified, with an owner and next action.
