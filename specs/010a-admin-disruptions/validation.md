# 010a implementation evidence

## Authorization and contract verification

The 010 owner approved the slice's scope and authorized implementation on 2026-12-05, with teammate review on the implementation PR. [Decision record](plan-review.md).

Compared the 010a draft and shared integration plan from the `metro-admin-speckit` worktree to [005 PR #93](https://github.com/Lufas360/MetroIsJustABus/pull/93), its merge commit `035ab970c01b2b129a6e6142f0cf2203d742d3da`, the current route table, handlers, mutation logic, DTOs and 002 credentials on live `develop` at `3b7d41dfd5c999f65e2079174c66305d5ddf6211`. All six 005 staff routes are registered for both staff roles. The current implementation sends full `/api/v1/` paths and consumes the shared `AdminRequest` options and structured errors. The material corrections were to preserve UTC fractional precision when seeding an edit with the Lisbon offset and to guide staff to extend or clear the end when reopening. [HTTP reconciliation](contracts/backend.md) · [Assembly](handoff.md#shared-shell-assembly).

Read the checked-in Spec Kit implement/checklist instructions and manually reviewed the bundle and its requirements checklist. The checklist has seven items, zero checked, and remains in its original reviewer-owned state. The explicit owner authorization allowed implementation to start. PowerShell was unavailable for both prerequisite attempts. No extension hooks file was present. A formal workflow run, gate submission, independent approval or project tracker advancement remains unrecorded.

## Actual local checks

| Check | Result |
| --- | --- |
| `npm ci`, lint, typecheck, `npm test`, build | Passed on the worker checkout. Vitest passed 95 tests, including 13 010a tests. Vite emitted its bundle-size warning. The base app build typechecks the slice. The shared router still has to import it in assembly. |
| Consumer fixtures | Passed list filtering and opaque pagination, worker lag versus failed reads, stale response suppression and 401/403 purge. Passed duplicate submit handling, lost create reply with frozen key/body, key conflict, scope and period validation, planned versus dated ID lookup, version conflict and draft retention, automatic takeover, newer record links, uncertain closure, explicit reopening, final dismissal and unmount cleanup. |
| Rust formatting, Clippy, workspace build and Rustdoc | Passed formatting, `cargo clippy --workspace --all-targets --locked -- -D warnings`, workspace build and Rustdoc with warnings denied. |
| Rust workspace tests | 863 passed, including 87 in the `disruptions` integration binary. Unit, integration and doc targets exited 0 with a disposable PostgreSQL 17 cluster. The first debug-symbol build hit host disk limits and did not run tests. After cleaning this worktree's generated Cargo output, the reduced debug-info test build and complete suite passed. |
| `python3 -m unittest discover -s tests -v` | 119 collected, 118 passed and 1 skipped against the disposable PostgreSQL cluster. The opt-in payment-mock Docker process suite was skipped. The earlier no-database baseline skipped three. |
| Disposable Compose configuration, build, health and smoke | Passed `docker compose config -q`, full image build/health startup and `python3 scripts/smoke.py` on project `metro-010a-disruptions`, image tag `010a-disruptions` and isolated ports. This initial build used the base web router. The final feature was exercised through the separate browser assembly below. |
| `scripts/disruptions_e2e.py` | Started against the Compose project. The Docker endpoint became unresponsive and the completed run and its exit code were unavailable after the interrupted turn. Telemetry-to-inbox and broker outage/recovery via this script remain unverified. |
| Browser with a disposable router assembly | Passed typecheck, production bundling and Playwright Chromium checks against a Vite same-origin proxy and real `core-api` with isolated PostgreSQL. The harness directly registered the slice with the 010b shell and reused the shell's real request transport. Anonymous and passenger navigation made zero staff disruption requests. Operator creation returned 201, its intercepted response was dropped, and the same key/body replay returned 200 and the original ID. The record had one create history entry, one create audit entry and appeared in the public list. An independent admin session edited via a detail deep link. The operator's stale edit kept its draft and required review of the current version before resubmission. Dropped close response recovery used a detail read, and a new explicit reopening with a cleared end, permanent dismissal and sign-out all passed. |

During fixture bring-up, role queries used an unsupported `exact` option and Vitest lacked a DOM. Removing the option on role queries and opting in to jsdom resolved both. The first real browser attempt kept the elapsed end set by closure and exposed the need for reopening guidance. The passing lifecycle run cleared the end on explicit reactivation.

## Remaining verification

The shared assembly owner registers the feature in the app router and runs the integrated quickstart. Independent implementation PR review is pending. Local results are separate from CI, publication and deployment. The [evidence row](ai-log-row.csv) is ready for the single owner consolidating `docs/evidence/ai-log.csv`.

The worker stopped its disposable native browser proxy, core API and PostgreSQL. The Compose project became unreachable when the Docker socket stopped responding. Both cleanup attempts against `docker compose -p metro-010a-disruptions down --timeout 12` timed out after 30 seconds. Project cleanup remains unverified until the Docker endpoint is responsive. Shared Docker settings and other projects were left alone.
