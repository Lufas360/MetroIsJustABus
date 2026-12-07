# 009b: registration, sign-in and session increment

Date: 2026-11-15. Branch: 009-passenger-web-auth, dependent on the public
browsing implementation. Draft for review; this does not complete 009b or FR-42.

002 Plan/Built and U2/U5 are ticked in the current main team plan. Consume its
existing HTTP/identity/access contracts. ADR 0003's older proposed status is not
rewritten here. Andre requested preparing sign-in; frontend choices below remain
subject to independent review. No backend, shared DTO, migration or role change.

## Behavior

- Public /login has labelled email/password inputs, native validation, one
  in-flight attempt, password-manager autocomplete and no automatic POST retry.
- POST /api/v1/auth/login sends email/password only. Then GET /api/v1/auth/me
  sends Authorization: Bearer. Show the account only after backend validation.
- /account shows the returned email and account role, plus local sign-out.
  Authenticated users can open the journey planner. Verified operator and admin
  roles also see the operations link. The login password is hidden by default
  and can be revealed before submission.
  Route anonymous users to sign-in. Public network browsing stays anonymous.
- Keep the token and a conservative expires_in deadline in memory and, when
  available, sessionStorage for reloads within this tab. Never store passwords,
  use localStorage, put tokens in URLs/DOM, or log credentials. Closing the tab
  ends browser persistence; the backend remains authoritative for token validity.
- On reload validate the stored session with /me before showing an account.
  A 401 clears it; a network/503 failure is an unavailable validation with manual
  retry, not a confirmed sign-in or credential rejection. Invalid/expired browser
  data is discarded. Unavailable browser storage still permits an in-memory login.
- Bound auth requests to 10 seconds, abort on replacement/unmount/sign-out, and
  ignore obsolete responses. A late login or /me response cannot restore a session
  after logout. Clear password input after submission.
- Uniform 401 credential feedback. Distinguish 422 input, 429 rate limiting and
  transport/storage failure. Honor a valid Retry-After seconds value by preventing
  further attempts until its deadline. No silent resubmission of passwords.
- Expire locally at the session deadline, also recheck after focus/visibility
  changes. No refresh endpoint exists. Sign-out clears browser state; it does
  not claim server-side token revocation or sign-out of other tabs/devices.
- Accept passenger/operator/admin profiles as returned by /me; frontend labels
  do not grant permissions. Authorization remains the backend's responsibility.

Password change, tickets, QR, admin and validator implementation are separate
increments. Existing placeholders remain placeholders.

## Passenger registration follow-up (2026-11-15)

Andre authorized adding registration to the prepared sign-in increment.

- /register uses POST /api/v1/auth/register with email/password only, no role or
  confirmation field. Only a valid 201 passenger profile confirms success.
- Label email, password and confirmation; use password-manager new-password
  autocomplete. Validate matching passwords and 10..128 Unicode code points,
  matching the existing backend length rule, without extra composition rules.
  The backend remains authoritative for common-password and email-related rules.
- Translate only allowlisted weak_password messages. Never echo arbitrary server
  error bodies or credentials. A 409 explains email_taken and links to sign-in;
  a 422 explains validation. Respect Retry-After if a 429 is returned.
- On 201 clear password fields and navigate to sign-in with a confirmation and
  prefilled email. Do not log in automatically or retain the password/token.
- One in-flight request, 10-second timeout, cancellation on leaving and no
  automatic POST retry. Failure/timeout is an uncertain creation outcome: offer
  sign-in to check rather than claiming the account was not created.
  Cancellation does not claim to roll back a server-side account creation.
- Already authenticated users go to their account; stored-session validation
  keeps its existing unavailable/retry behavior. Public browsing remains public.

Validation covers 201 success, exact request shape, password mismatch/Unicode
boundaries, weak passwords, duplicate email, uncertain failures, unexpected role
or success status, rate limiting, double submit and leaving during an attempt.
Existing sign-in/session tests must continue to pass. No backend changes.

## Validation

Test successful login plus /me, refresh restore, missing/invalid storage, 401,
503 recovery, expiration, rate limits, double submission, timeout, cancellation,
logout during an outstanding response, and token-free public requests. Browser
check with existing development fixtures must not print passwords or tokens.
Run README-required checks; keep known environment limitations explicit in
the evidence log. Do not modify teammates' code to make those checks pass.

## Local progress

- [x] A001 Confirm 002 Plan/Built/U2/U5 and read existing contracts/ADRs.
- [x] A002 Implement auth client, shared provider and labelled login/account routes.
- [x] A003 Validate 20 new auth scenarios and 78 existing frontend tests: 98 pass.
- [x] A004 Check actual Chrome login, /me, reload, sign-out and mobile layout with
  the existing development passenger fixture, without printing credentials.
- [x] A005 Finish required workspace/process checks: formatting, Clippy, 395 Rust
  unit/integration/doc tests and 12 process integration tests passed with disposable
  PostgreSQL 17. Frontend lint/typecheck/build, 98 tests, Docker build/restart and
  smoke passed. Chrome checked actual login/profile/reload/sign-out and 390px
  layout; screenshots inspected. Full Python discovery/deployment was not repeated;
  the previously recorded Windows/Bash harness limitation remains unverified here.
- [ ] A006 Obtain independent review of the frontend/session choices and publish
  separately from #69 when authorized. No complete 009b/Dev tick.
- [x] A007 Add passenger registration against the existing 002 endpoint, without
  backend changes or automatic login. Add 19 scenarios: all 117 frontend tests,
  lint, typecheck and production build passed.
- [x] A008 Validate real local Chrome registration (201), manual login, reload,
  logout, duplicate email (409), common password (422), local mismatch and 390px
  layout. One synthetic local passenger account was created through the public API;
  credentials were not printed. Screenshot inspected. Docker web build/restart
  and smoke passed; formatting, Clippy, 395 Rust tests and 12 process tests passed
  using disposable PostgreSQL. Existing bundle-size and Python ResourceWarnings
  remain; full Python discovery/deployment was not repeated.
