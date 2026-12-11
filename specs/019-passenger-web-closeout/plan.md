# Implementation plan: Passenger web closeout

**Planned branch** `019-passenger-web-closeout` | **Date** 2026-12-11 | **Spec** [Passenger web closeout](spec.md)

## Summary

Close the remaining acceptance gates for the passenger web assignment. The initial implementation is present in five local commits above PR #161's recorded base. Work now focuses on unverified live disruption and accessibility cases, hosted CI evidence, two reproducible PostgreSQL process-test 503s, full candidate validation, the physical QR handoff and independent review. Do not mark the assignment complete while a shared dependency or human gate is unresolved.

## Technical Context

**Language/Version**: TypeScript with the repository-pinned Node toolchain; Rust toolchain from `rust-toolchain.toml` for workspace gates.
**Primary Dependencies**: React, Vite, Vitest, Testing Library, Playwright Chromium, Axum/Tokio services through `crates/platform`.
**Storage**: Existing PostgreSQL and service-owned stores; no schema change planned.
**Testing**: Web lint, typecheck, unit tests and build; Playwright on Compose; Rust format, Clippy, unit/doc/workspace tests, process integration tests and README container checks.
**Target Platform**: Passenger web in supported desktop browsers and narrow mobile viewport; CI Linux containers.
**Project Type**: Independently deployable web client integrated through existing versioned HTTP contracts.
**Performance Goals**: No new performance target; preserve existing product requirements and report unverified NFR-12/13 evidence rather than infer it.
**Constraints**: Preserve service boundaries and API contracts; use disposable data for failure injection; redact secrets; record candidate SHA and actual evidence; no backend ownership changes without confirming the responsible component owner.
**Scale/Scope**: Remaining SC-019-01–04 acceptance only; no new product scope.

## Constitution Check

- **Independent deployment**: Pass. Browser client continues to use documented service interfaces; process 503 triage must respect component ownership.
- **Traceability**: Pass with completion condition. Every remaining test maps to SC-019 and FR/NFR/PROC IDs; evidence must identify exact SHA, mode, result and reviewer.
- **Contract first**: Pass. No interface changes planned. If triage requires an API behavior change, establish the owner-approved contract and producer/consumer tests first.
- **Failure-aware correctness**: Pass with completion condition. Keep timeout, retry, duplicate purchase, account switch, notification outage and recovery evidence distinct; the two process 503s remain unresolved until cause and rerun are recorded.
- **Verified AI-assisted development**: Pass with completion condition. Update `docs/evidence/ai-log.csv` with actual outcomes; obtain human review before acceptance.
- **Gate**: No known design violation. Acceptance is blocked by unverified gates, not by a proposal to waive them.

## Project Structure

Planning artifacts live in `specs/019-passenger-web-closeout/`. Existing implementation and tests are in `web/`; CI is `.github/workflows/ci.yml`; requirements and service guidance are in `docs/requirements.md`, `README.md` and `docs/adr/`; evidence is `docs/evidence/ai-log.csv`. This closeout adds no service, storage or public contract.

## Remaining Work Sequence

| Order | Remaining work | Dependency | Exit evidence |
| --- | --- | --- | --- |
| 1 | Recheck `develop`, PR #161, the 017/018 acceptance records and the exact 019 candidate SHA using GitButler/GitHub. Confirm what is integrated and record the clean candidate diff. | Current PR states and branch topology | Requirement matrix and candidate SHA recorded; no duplicate implementation or accidental publication. |
| 2 | Finish US1 browser acceptance on real Compose fixtures: map data availability, delay/occupancy labels, cancellation and closure, affected versus skipped diversion variant and time window. Preserve a blocked result when the live map producer cannot provide the case. | Ready candidate stack and populated fixtures | T006 closed only with real scenario evidence or a named external blocker and owner. |
| 3 | Complete US4 keyboard and responsive audit across shared navigation, map, journey, wallet and inbox. Check focus order/visibility, names, contrast, overflow, loading/empty/error/offline/retry and no duplicate checkout after retry. Fix only reproducible passenger-web defects and rerun affected checks. | Candidate browser environment | T013/T014 evidence covers desktop and narrow viewport and records defects/corrections. |
| 4 | Run the committed Playwright Chromium job on the candidate through hosted CI after Compose smoke. Inspect logs/artifacts for credential or passenger-data leakage and replay any failure locally. | CI access and published candidate revision | A real passing workflow link tied to the exact SHA; T015 closed. |
| 5 | Reproduce both PostgreSQL process 503s with CI-built binaries, clean PostgreSQL, explicit migration/catalog readiness and the exact `tests/test_services.py` invocations: `test_live_routes_answer_without_nats` and `test_the_process_serves_the_configured_timetable`. Record config and seed counts, compare populated and unpopulated database paths, then assign the cause to the owning service/environment. Fix only an owned defect; otherwise obtain the owner's resolution and rerun. | CI-aligned image and service-owner availability | Cause, owner, readiness proof, before/after result and rerun recorded; no presumed fix. |
| 6 | Run the full README gates against the integrated candidate: web checks, Rust format/Clippy/unit/doc/workspace tests, process suite, Compose and browser smoke. Record failures as failed or unverified with command and environment; rerun after corrections. | Steps 2–5 and resolved shared blockers | T017 evidence maps each gate to candidate SHA and actual hosted CI result. |
| 7 | Rehearse the quickstart end to end with synthetic data, including physical QR scan by a registered validator, history and inbox recovery. If hardware is unavailable, record it as unverified with equipment owner and next action. | Stable candidate, validator and second device | T018 walkthrough and physical handoff result recorded without credentials or QR secrets. |
| 8 | Reconcile 017/018 task evidence, request independent review against SC-019-01–04, address review findings, and merge only after required checks and approvals. | Passing integrated gates and reviewer availability | T019 records reviewer, reviewed SHA, decisions, merge/PR status and requirement evidence. |

The sequence does not authorize publication or merging. Shared backend fixes require the owning team member; physical scanning and independent review require human participation.
