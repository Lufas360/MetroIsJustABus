# Passenger web validation

## PR #116 authentication validation

Run on the integrated #116 worktree and record the full SHA and base SHA. Use
only disposable local passenger fixtures for write scenarios. Keep credentials,
tokens and sensitive account data out of output and evidence.

1. Inspect the worktree using GitButler and compare the prospective PR diff
   against its actual develop base. Verify the authentication scope in the plan,
   the 002 contract links, and the A001–A008 references.
2. Run `npm.cmd --prefix web run lint`, `npm.cmd --prefix web run typecheck`,
   `npm.cmd --prefix web test -- --maxWorkers 3` and
   `npm.cmd --prefix web run build`. Confirm the relevant consumer tests in
   `web/src/auth/AuthProvider.test.tsx` and `web/src/pages/RegisterPage.test.tsx`
   execute. Cover duplicate submission, 10-second timeout, cancellation, retry
   after a recoverable /me outage, 401, 429 with Retry-After, expiry and a late
   response after logout. An uncertain registration outcome must permit manual
   recovery without automatically submitting the password again.
3. Run the README backend, process and container checks, including
   `cargo test -p contracts --locked --test auth_contract` and the 002
   `core-api` access-matrix test with its required test database. Record any
   environment blockers. In a disposable Compose stack, use the browser through
   nginx to register a synthetic passenger, sign in, reload, sign out, and
   confirm anonymous browsing and rejection of an invalid session. Verify that
   role controls reflect /me and that the backend remains authoritative.
4. After the updated head is published, confirm the PR points to that SHA,
   has the intended base and scope, and check required CI. Review the
   evidence and constitution checklist independently under A006.
