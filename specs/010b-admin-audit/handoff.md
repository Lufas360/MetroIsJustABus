# Execution Brief: Administrator audit page

**Implementation authorization (2026-12-05)**: The Metro feature owner approved all three 010 scopes and directed implementation to start immediately, with teammate review on the implementation PRs. Source is the Orca dispatch supplied to this worker. Independent review remains pending. The local PowerShell prerequisite script could not run because `pwsh` was unavailable. The requirements checklist had seven unchecked items, including independent approval. Its markers were preserved. No Spec Kit workflow runs or responses to its formal gates were recorded.

## Worktree and review units

The shared integration plan was read in the companion `metro-admin-speckit` worktree at `specs/admin-console-integration.md`. This worktree is based on `origin/develop` at `3b7d41dfd5c999f65e2079174c66305d5ddf6211`. Its GitButler commands refuse the linked worktree with “Setup required: No GitButler project found at .”. The main workspace's experimental worktree management is disabled. Code and evidence are left in this worktree for the coordinator. The source #59 branch is preserved. Its original admin changes were read via GitButler and put forward on this base without its ancestors or historic manifest, Dockerfile and pipeline changes.

1. **Shared shell** (`010-admin-shell`). Take `web/src/admin/{AdminPage.tsx,AdminPage.test.tsx,api.ts,api.test.ts,admin.css}` and `web/src/admin/devices/{DevicesPage.tsx,api.ts}`. In `web/src/App.tsx`, replace the admin placeholder with `<Route path="/admin/*" element={<AdminPage sections={adminSections} />} />`, import the shell and `AdminSection` type, and start with `const adminSections: AdminSection[] = []`. The fleet is the index route and devices is an administrator-only child owned by the shell. The merged device API already accepts an optional validator `bus_id` and caps the trimmed name at 100 characters. The port retains unlinked registration and also exposes the optional active-bus association.
2. **Audit** (`010b-admin-audit`, above the shell). Take `web/src/admin/audit/` and this feature package. Add the audit import and its administrator-only array entry from the current `App.tsx`. Audit role checks run before mounting the page, and the page enriches no projected values. It keeps an applied filter set separate from the draft, uses the producer's opaque continuation, and discards late results after a new query or session loss.

## Route registration seam

The [shared local implementation handoff](../admin-console-integration.md#local-implementation-handoff) records the subsequent registration of 010a and 010c.

`web/src/admin/api.ts` exports `AdminRequest`, which is `<T>(path: string, options?: { method?: string; body?: unknown; signal?: AbortSignal; headers?: Readonly<Record<string, string>> }) => Promise<T>`. Feature pages take `{ request: AdminRequest }`. Paths are same-origin `/api/v1/` paths. The transport adds the bearer, permits caller-supplied `Idempotency-Key`, handles 204 and surfaces `AdminApiError.status`, `.code`, `.body` and `.detail`. A 401 aborts the shared session and returns to sign-in. A 403 reaches the active page for feature-specific handling. Pages should pass their abort signal and guard against late updates when they unmount.

The actual 010a and 010c exports belong in the same `adminSections` array in `web/src/App.tsx`. Each entry registers its guarded deep link and navigation item together:

| Slice | Relative `path` | `label` | `minimumRole` | Prerequisite |
| --- | --- | --- | --- | --- |
| 010a | `disruptions` | `Perturbações` | `staff` | Bring in the module, then use `import { DisruptionsPage } from './admin/disruptions/DisruptionsPage'` and `Page: DisruptionsPage`. |
| 010c | `network` | `Rede e horários` | `staff` | Bring in the module and reviewed staff search producer, then use `import { NetworkPage as AdminNetworkPage } from './admin/network/NetworkPage'` and `Page: AdminNetworkPage`. Verify that the five staff GET collections are available. |

After each registration, run web lint, type checking, tests and build. Verify the deep link signed out, then as operator and administrator, and check that its actual API results appear. Both routes require staff authorization. Passenger sign-in is refused before a feature mounts.
