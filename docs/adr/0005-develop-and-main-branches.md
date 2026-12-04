# ADR 0005: `develop` for staging, `main` for production releases

Status: **proposed**, 2026-12-04. Accepted when the team approves this PR; the team agreed on
4 Dec to add a `develop` branch once the delivery pipeline (#95, #99, #100, #102) was merged.

## Context

Until now the repository was trunk-based: every PR merged into `main`, a push to `main` deployed
staging automatically and then offered the same build to production behind an approval
(ADR 0004, `docs/vm-setup.md`). The team wants a branch that collects integrated work on staging,
separate from the branch that represents what runs in production.

Constraints:

- **Build once (T03).** Production must deploy the exact bundle that staging deployed and
  tested, never a rebuild from another commit.
- **GitHub cannot fast-forward a PR merge.** A release PR from `develop` to `main` always creates
  a new merge commit on `main` (or rewritten commits with "rebase and merge").
- Self-hosted runners must only run deploy jobs for pushes to their own branch (PR #100's
  review): a same-repo PR could otherwise edit the workflow and target a VM.

## Decision

- **`develop`** receives feature PRs. A push to `develop` runs all checks, builds the
  `deployment-<sha>` bundle once, deploys staging with blue-green and runs the system tests
  against it (*Deploy development*).
- **`main`** receives only release PRs from `develop`, merged with a merge commit. A push to `main`
  reruns the checks and then, after an approval of the `production` environment, runs
  `deploy/promote/resolve-tested-build.py`, which
  1. takes the released `develop` commit: the merge commit's second parent (or the commit itself
     after a fast-forward);
  2. refuses unless `main` and that commit have the same tree, so production never gets
     anything staging did not test;
  3. finds that commit's successful `develop` CI run whose *Deploy development* job succeeded
     and whose `deployment-<sha>` artifact still exists.
  The job downloads that run's artifact and deploys it with `IMAGE_TAG` set to the `develop`
  SHA. Traceability: `main` merge → second parent → artifact → images → `current-sha`.
- **Runner guard:** `deploy/runner/job-started.sh` reads `METRO_RUNNER_ALLOWED_REF` from each
  runner's root-owned systemd drop-in: `refs/heads/develop` on staging, `refs/heads/main`
  (default) on production. Any other value is refused.
- **GitHub settings:** `develop` gets the same protection as `main` (PR, code-owner review,
  required checks, no force-push); the `development` environment accepts only `develop`; the
  `production` environment keeps accepting only `main`.

## Consequences

- A release is: merge features into `develop` → check staging → open a PR `develop` → `main` →
  approve production. Anything merged straight into `main` (or added to the release PR) is
  refused by the production job; release it through `develop`.
- Releases must happen within 7 days of the `develop` build, the artifact retention. Older
  builds are refused; push `develop` again to rebuild and re-test.
- Hotfixes go through `develop` too (fix, staging, release PR), which keeps one tested path.
- Open PRs that target `main` must be retargeted to `develop`.
- The checks run twice per release (on `develop` and on `main`): about 15 extra minutes before
  the production approval, accepted for the extra safety.

## Alternatives considered

- **Keep trunk-based `main` only:** simplest and already working, but the team wants a separate
  integration branch for staging.
- **Rebuild on `main`:** breaks build once; production would run a binary staging never saw.
- **Deploy production from `develop` runs and use `main` as a record:** keeps build once without
  cross-run artifacts, but `main` would no longer mean "what is in production" at the time of the
  approval, and the GitHub `production` environment could not be restricted to `main`.
- **Release tags:** clean, but adds a tagging step the team does not use yet.
