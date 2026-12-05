# Execution Brief: Staff disruption console

**Authorization**: On 2026-12-05 the 010 owner authorized implementation now and directed teammate review on the implementation PRs. Independent review is pending. [Decision record](plan-review.md).

## Shared shell assembly

- Copy `web/src/admin/disruptions/` and `specs/010a-admin-disruptions/` from the worker worktree. Import the named `DisruptionsPage` from `./admin/disruptions/DisruptionsPage` in the shared app.
- Register `{ path: 'disruptions', label: 'Perturbações', minimumRole: 'staff', Page: DisruptionsPage }` in the shared admin section list. The public route constant is `DISRUPTIONS_PATH` (`/admin/disruptions`). A record is directly linkable at `/admin/disruptions?id=<UUID>`.
- Pass the shared session-bound `request: AdminRequest` prop after the guard permits an operator or administrator. Keep the request stable within the session and unmount the feature on logout, expiry or account replacement. The transport handles `401`; on `403` the slice purges its detail, list, previews, drafts and pending requests. Only same-origin `/api/v1/` calls are made. The shared request must preserve the structured JSON error body and pass through the `Idempotency-Key` header.
- No dependency on 010c staff search. Form suggestions use the public 001 line, stop and dated trip routes, with direct planned-trip identifiers as a fallback. Staff changes use the merged 005 routes.

## Worktree handoff

The worker branch `Lufas360/metro-admin-disruptions` starts at `3b7d41dfd5c999f65e2079174c66305d5ddf6211`, verified as live `develop` on 2026-12-05. GitButler reported “Setup required: No GitButler project found at .” for this linked worktree. The changes remain local and uncommitted in `metro-admin-disruptions`. Integrate them using GitButler in the assembly workspace after checking its target and unrelated changes.

The implementation paths are `api.ts`, `requests.ts`, `DisruptionsPage.tsx`, `DisruptionDetail.tsx`, `DisruptionForm.tsx`, `disruptions.css`, and `DisruptionsPage.test.tsx`, all under `web/src/admin/disruptions/`. The feature package contains `spec.md`, `plan.md`, `plan-review.md`, `research.md`, `data-model.md`, `contracts/backend.md`, `checklists/requirements.md`, `tasks.md`, `handoff.md`, `quickstart.md`, `validation.md` and `ai-log-row.csv`.

Run the [real-router acceptance checks](quickstart.md) after integration. The shell owner checks denied/passenger navigation before the module mounts, both staff roles, expiry, logout and deep links. Complete teammate review on the implementation PR. [Validation](validation.md).
