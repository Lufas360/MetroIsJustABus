# Admin Console Integration and Draft Review

The [local implementation handoff](#local-implementation-handoff) records the current assembly and review units. The earlier planning record below preserves the scope decisions and its review status at the time.

Prepared 2026-12-05 in the isolated Orca worktree `metro-admin-speckit`. Branch `Lufas360/metro-admin-speckit`, HEAD and fetched/live `origin/develop` at `50914df41b4d05354372de08b7843a4a749dded9`. The [#93](https://github.com/Lufas360/MetroIsJustABus/pull/93) and [#68](https://github.com/Lufas360/MetroIsJustABus/pull/68) merge commits are ancestors of this base. Planning artifacts are local and uncommitted. GitButler status, diff and pull preflight all returned “Setup required” for this linked worktree. No update, setup or version-control write was made.

## User decisions

Recorded verbatim from the 2026-12-05 follow-up dispatch.

> Require complete staff search — Add and review a backend API so staff can find records omitted from the public listings without knowing the ID.

> Reuse the shell from draft #59 (Recommended) — Bring the relevant admin shell changes onto develop and preserve the existing fleet and device work.

These decisions set scope. Implementing contracts, route permissions and the shell Plan await independent review.

## Owner scope approvals — 2026-12-05

Luís Henriques (010 owner) approved all three specifications in the coordinator chat, as relayed in Orca dispatch `ctx_1e31b5552b61`.

> disruptions: operators and admins can list, create, edit, close, and dismiss disruptions using the merged API — Approve

> audit log: admins get a read-only audit log with filters and pagination, operators have no access — Approve

> network and schedule editor: operators and admins manage lines, stops, variants, timetables, and trips, and complete staff search is required for the first release — Approve

Scope approval is recorded in each spec. The [gate record](#gate-status-and-review-sequence) distinguishes that approval from the named Spec Kit review.

## Package handoffs

| Slice | Owned future web paths | Proposed entry | Minimum role | Decision brief and handoff |
| --- | --- | --- | --- | --- |
| 010a disruptions | `web/src/admin/disruptions/**` | `/admin/disruptions` | Operator or admin | [Plan brief](010a-admin-disruptions/plan-review.md) · [Execution brief](010a-admin-disruptions/handoff.md) |
| 010b audit | `web/src/admin/audit/**` | `/admin/audit` | Admin | [Plan brief](010b-admin-audit/plan-review.md) · [Execution brief](010b-admin-audit/handoff.md) |
| 010c network and schedules | `web/src/admin/network/**` | `/admin/network` | Operator or admin | [Plan brief](010c-admin-network-schedules/plan-review.md) · [Execution brief](010c-admin-network-schedules/handoff.md) |

## Focused #59 prerequisite

[#59](https://github.com/Lufas360/MetroIsJustABus/pull/59) was open, draft and review required on the initial inspection. Its lone PR delta is `27e36ebfe0742cc13a04afac56b64dc2dc9ca11b` on `010-admin-devices`, with base `014-local-delivery`. The head is outside the verified `develop` base. The initial comparison had 10 commits ahead and 46 behind, including telemetry and delivery ancestors. Preserve the original PR, branch, worktree and unrelated history. Review only the relevant diff for forward-porting to the current `develop` base. [Commit comparison](https://github.com/Lufas360/MetroIsJustABus/compare/develop...010-admin-devices).

One integration owner coordinates with the original #59 owner and web/access reviewers. Their proposed prerequisite branch `010-admin-shell` brings forward the relevant admin changes and adapts them in place.

- Preserve one server-verified sign-in via `/auth/login` → `/auth/me`, memory-only bearer session, logout, core authority on every API call, staff fleet with existing `MapPage`, admin-only device administration, device registration/disable and one-time key issue/revoke. Preserve the original feature tests and port the relevant coverage. Keep expired-session, denied-role and in-flight response handling coherent on all pages. Device issuance retains its existing recovery discipline and the full key stays in memory until dismissed or session ends.
- Adapt `AdminPage.tsx` from local fleet/device tabs to one shell with guarded child routes for deep links. Extend `api.ts` at the shared boundary to accept abort signals and allowed request headers, including the disruption idempotency key. Retain 204 handling and structured errors. Keep device-specific wording in the device feature path and resolve differing initial-read/mutation expiry handling. Keep existing fleet and device functionality visible alongside new components.
- Keep the port limited to shell/fleet/device code, related tests and integration files. Review each device test dependency or manifest/lock change against current web tooling. The old telemetry/delivery ancestors and historical pipeline/Dockerfile changes are outside this prerequisite unless a separately reviewed current-base need emerges. No branch replay of the old stack.
- On the verified `develop` base, `web/src/App.tsx` still renders an `/admin` placeholder. The merged feature APIs are independent of #59. The forward-ported shell is required for all three real SPA routes, while 010c also requires the [staff search producer](010c-admin-network-schedules/backend-dependency.md). [Base router](../web/src/App.tsx) · [Request client](../web/src/api/client.ts) · [002 auth contract](002-auth-roles-devices/contracts/identity-contract.md) · [002 access matrix](002-auth-roles-devices/contracts/access-matrix.md).

## Shared ownership and parallel execution

1. **Review and agree interfaces.** Review each feature spec and its Plan and contracts. The 010c producer review covers the five proposed collection access rows and contract. The integration review covers the focused #59 port and module boundary. Agree fixture payloads and transport before code. The proposed transport takes path, method, body, optional signal and allowed headers, attaches the current bearer on the same origin, opts out of cache, handles 204 and preserves structured errors. One shell owns login, role checks and session lifecycle, guards before rendering/fetching, and purges restricted data and suppresses late responses on session loss.
2. **Build the two independent prerequisites on current `develop` after reviews.** The integration owner owns the shell port and later real-router registration. Only this owner edits `web/src/App.tsx`, shared admin shell/auth/nav files directly in `web/src/admin/`, shared `web/src/api/client.ts` if needed, common/global styles, any justified web manifest/lockfile updates and shared router tests. The core-api owner separately owns the 010c producer's Rust, route table, access documentation and producer tests. Each prerequisite is independently reviewable. The core producer has no dependency on the shell.
3. **Run feature work in parallel after individual Spec Kit reviews and analysis.** Start disjoint page modules from the approved current base with the agreed injected transport. 010a and 010b consume existing producer contracts. 010c consumes the frozen staff search fixtures while the backend producer work is in flight, plus real merged 005 mutation shapes. Keep module tests within each assigned feature directory. Feature owners leave global/shared files to the integration owner and send evidence for one sequential append to `docs/evidence/ai-log.csv`. Use isolated development stacks or serialize mutations against shared fixtures.
4. **Integrate dependencies before wiring features.** Review and integrate the shared shell prerequisite first for route availability, and integrate the staff search producer independently before wiring 010c. Update feature integration from the reviewed `develop` base as prerequisites land. One integration owner registers the feature modules and navigation after their exports are available, with independent review of the final shared diff. 010a/010b may be wired and accepted as soon as the shell and their module are ready. 010c joins only after both reviewed prerequisites are present. There is no dependency between the three page modules. Use GitButler and the repository's focused-branch/stack workflow for future integration work.
5. **Verify real app and API behavior.** The integration owner verifies fleet and device parity, deep links, sign-in/sign-out, expiry, 401/403 and role-gated navigation with the real router. Each feature owner runs their quickstart in a disposable stack via normal proxy paths, including 010c comprehensive staff search and 005 edit/retire. Do not mark the first release accepted from fixture tests or partial public discovery. Record actual checks and independent reviews. This planning task authorizes no implementation, branch mutation or publication.

## Gate status and review sequence

| Gate | State on 2026-12-05 | Required evidence |
| --- | --- | --- |
| Owner scope approval and clarification | Approved for all three | The owner's exact responses above. No change to the previously confirmed search and shell scope. |
| Repository `review-spec` | Open for all three | The team plan progress tracker requires approval by the **named reviewer** at `review-spec`. No named reviewer for these three slices is recorded in the inspected repository or approval dispatch. The workflow YAML offers `approve` or `reject` before Plan, without encoding reviewer identity. The owner's response can satisfy this only if the team has named the owner as reviewer and records that decision at the gate. The evidence here establishes the owner's approval as scope owner. |
| Plan contract review and constitution check | Open for all three | One approving reviewer records the Plan and contract decision per the team workflow, including the constitution check. 010c includes five proposed 002 access rows, staff search contract and producer dependency. All three include the shared shell seam. Earlier producer merges do not review these consumer plans. |
| Workflow `review-plan` | Open for all three | After the recorded Plan and contract review, capture the workflow decision before formal tasks generation. Rejection aborts in the YAML. |
| Tasks, Analyze, implementation | Pending approval gates | Existing task lists and analysis are drafts. Generate or adopt the task lists through the reviewed workflow, run read-only consistency analysis and resolve findings before any implementation. |

The [team plan progress tracker and §1.2](../docs/team-plan.md) supply the named-reviewer requirement. H4 and the [CODEOWNERS rules](../.github/CODEOWNERS) govern PR approval separately. The [workflow YAML](../.specify/workflows/speckit/workflow.yml) requires Spec Kit 0.8.5 or later; the [checkout integration](../.specify/integration.json) uses Claude with PowerShell scripts. This session located Claude but did not find `specify` or `pwsh` on PATH. It did not start a workflow run, submit a gate response, configure a feature pointer or run setup scripts. This pass records owner clarifications, checks review readiness and prepares Phase 0/1 artifacts and decision briefs for review. Formal Plan advancement stops at the still-open named `review-spec`.

### Recommended dispatch order after recorded approvals

1. Name spec reviewers and record `review-spec` for all three. Suggested candidates are Simão for 010a and the 010c spec, and Miguel for 010b. See the Plan briefs for reviewer independence and subject expertise.
2. Obtain the Plan, contracts and constitution reviews. Review the focused #59 shell with a web reviewer (suggested André), access/session with the 002 owner (Miguel), and the staff search producer with the network/access reviewers (Simão and Miguel as relevant). The team workflow requires one approving review per Plan. Scope-specific checks can inform that review. Freeze the shared transport and producer contract for consumers and record `review-plan` decisions. Complete the tasks and analysis gates.
3. Dispatch the focused #59 shell to one integration owner and the 010c producer to a core owner in parallel. Independently cleared 010a and 010b modules can start against their merged contracts once the shared transport is agreed. The cleared 010c web module can start against reviewed search fixtures without waiting for producer code.
4. Wire and verify 010a/010b after the shell lands. Wire and verify 010c after both shell and staff search land. Use the existing [package handoffs](#package-handoffs) for boundaries and verification.

| Draft finding | Requirements and coverage | Status |
| --- | --- | --- |
| 010a needs three distinct retry paths for read, create and versioned writes | FR-37, F1–F3 → US1–US3 → T003–T005. The authoritative shapes include `current` or `newer_id` where supplied. | Covered in draft. Runtime and independent review pending. |
| 010b draft must follow merged response privacy and paging, including 005 additions | FR-41, FR-46, F1–F3 → US1–US2 → T003–T004. Administrator guard, omitted fields/cursor and exact identifier filters described. | Covered in draft. Runtime and independent review pending. |
| 010c requires complete staff search for its first release | FR-36, F1–F3 → US1–US3 → T003–T005. F1 also depends on producer tasks B001–B004 for registerable, paginated staff GETs. | Scope decided. Proposed contract and access rows await review. Producer implementation and integrated acceptance remain pending. |
| Shared shell is outside the current base | All slices depend on the focused #59 forward-port. One owner preserves shell/fleet/device behavior, adapts the seam and wires the three modules. | Scope decided. Prerequisite review, port and real-web validation remain pending. |

The owner-approval pass verifies each exact approval and date in the spec and corresponding Plan brief, distinguishes the named reviewer requirement from the YAML gate, and checks links, task and requirement traceability, reviewer state, proposed versus existing routes and file scope. Independent review, browser verification, build/test suites and deployment remain pending. See each package's quickstart for planned checks.

## Local implementation handoff

The 010 owner subsequently directed immediate implementation of all three approved slices and teammate review on the implementation PRs. Local integration was authorized while review remained pending. The assembly and both contributing implementation worktrees agree on `develop` base `3b7d41dfd5c999f65e2079174c66305d5ddf6211`. The combined changes are in `metro-admin-audit-shell`. GitButler reports “Setup required” in this linked worktree. The groups below are local review units. Independent review and formal Spec Kit gate responses remain pending.

The two completed worker handoffs and their owned file sets were transferred after checking the base, destination collisions and content equality with the source files. The original worktrees and draft #59 branch were preserved.

| Review unit | Paths and dependency |
| --- | --- |
| Shared shell (`010-admin-shell`) | `web/src/admin/{AdminPage.tsx,AdminPage.test.tsx,api.ts,api.test.ts,admin.css}`, `web/src/admin/devices/{DevicesPage.tsx,api.ts}`, and the shared `/admin/*` route in `web/src/App.tsx` with an initially empty `adminSections` array. The shell's own routes include fleet and administrator-only devices. |
| Staff search producer (`010c-staff-network-search`) | Independently based on `develop`. `services/core-api/src/access.rs`, `services/core-api/src/network/{mod.rs,staff_search.rs}`, `services/core-api/tests/network_staff_search.rs`, `specs/002-auth-roles-devices/contracts/access-matrix.md`, and `specs/010c-admin-network-schedules/contracts/staff-search-proposal.md`. [Worker handoff](010c-admin-network-schedules/handoff.md). |
| Audit (`010b-admin-audit`) | Depends on the shell. `web/src/admin/audit/`, `specs/010b-admin-audit/`, and the audit import/array entry in `web/src/App.tsx`. [Worker handoff](010b-admin-audit/handoff.md). |
| Disruptions (`010a-admin-disruptions`) | Depends on the shell. `web/src/admin/disruptions/`, `specs/010a-admin-disruptions/`, and the disruption import/array entry in `web/src/App.tsx`. [Worker handoff](010a-admin-disruptions/handoff.md). |
| Network UI (`010c-admin-network-schedules`) | Depends on both producer and shell. `web/src/admin/network/`, the 010c spec package aside from the producer contract, and the staff network import/array entry in `web/src/App.tsx`. The producer precedes this UI in review. [Worker handoff](010c-admin-network-schedules/handoff.md). |
| Integration evidence | This shared integration document and the relevant rows in `docs/evidence/ai-log.csv`. The log incorporates the single 010a row and both 010c rows once, preserving their source wording. The source CSVs remain with their feature packages. |

`App.tsx` now registers the named `DisruptionsPage` at `/admin/disruptions` and named `NetworkPage` (aliased to `AdminNetworkPage`) at `/admin/network`, both with `minimumRole: 'staff'`. `AuditPage` remains administrator-only at `/admin/audit`. All three consume the session-bound `{ request: AdminRequest }` prop. Transport-level 401 ends the session. A feature-level 403 remains available to the active page for its restricted state purge.

### Combined verification (2026-12-05)

- `npm ci`, lint, type checking, 125 Vitest tests across 17 files and the production web build passed. Vite emitted a chunk-size warning.
- Rust formatting, workspace Clippy with warnings denied, workspace build, documentation build with warnings denied and 867 workspace tests passed with disposable PostgreSQL 17. The first run initialized PostgreSQL without a locale, defaulting to SQL_ASCII. The accented, case-insensitive staff search assertion failed there. Reinitializing with UTF-8 and `en_US.UTF-8` made that test and the full suite pass without producer changes. The Python process and deployment suite collected 119 tests and passed 118, with the opt-in Docker payment process case skipped.
- Chromium used the real combined router through the normal Vite proxy and the real core API against a separate disposable UTF-8 database. Anonymous and passenger deep links issued no privileged reads. The operator reached both staff pages and could not see the administrator links. The admin reached all three routes. Sign-out and simulated 401 cleared restricted content. A feature-local simulated 403 purged the network workspace while retaining the shell.
- Network acceptance paged planned trips, retained loaded rows during a real database outage, retried the same cursor after restoration and appended a duplicate-free continuation. An admin created, edited and retired a stop, found it in staff search after public omission, and confirmed the three resulting audit events through the shared navigation.
- Disruption acceptance dropped a successful create reply and replayed the same body and key to the same ID with one history entry and a public listing. An administrator edited via a detail deep link. The operator reconciled a stale version with the draft retained, recovered a dropped close reply by reading detail, reactivated the record and dismissed it. Audit and devices passed the real route checks for filters, paging after a head insert, 422 recovery, an empty result, simulated 503 retry, 401 purge and validator/device-key lifecycle.
- Core-only smoke, the network consultation E2E through the Vite proxy and the direct-core audit E2E (35 assertions) passed. The first network consultation command used `CORE_URL` where that script expects `CORE_PORT`; the corrected command passed. The browser harness changed failure interception to cover both development StrictMode mounts.
- Compose configuration validated. Docker's daemon socket did not answer a ping. Startup of the dedicated `metro-admin-combined` project timed out without a runtime result, and the isolated cleanup command timed out too. Combined image startup, nginx verification, full-stack smoke and broker/disruption recovery remain unverified. These results establish local verification. Independent implementation PR review remains pending.

Combined browser harnesses and local logs are under `metro-admin-combined.EL28dH`. Contributor results remain in their original handoffs and do not stand in for combined results.
