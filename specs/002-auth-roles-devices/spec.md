# Feature Specification: Auth, Roles and Device Keys

**Feature Branch**: `002-auth-roles-devices`

**Created**: 2026-11-04

**Status**: Draft (awaiting `review-spec` approval)

**Owner**: Miguel Santos

**Requirements**: FR-42, FR-43, FR-40, FR-17 (core side); decision D-11. Supports FR-24
(validator authenticates with a device key), FR-03, FR-06 and FR-46 (passenger sees only
their own data). Audit persistence of security events (FR-41) belongs to feature 013.

**Input**: User description: "Email-and-password accounts for passengers (self-registration)
and staff (created by an administrator) with hashed passwords and session/JWT; enforce roles
(passenger, operator, admin, device: bus or validator) on every endpoint; per-device API keys
for buses and validators, issued and revoked by administrators; seeded test users and one
static bus/validator device key for integration work. Must freeze an auth contract (token
claims, role names, device-key header) so 003, 006, 007, 009b and 010 can code against it."

## Clarifications

### Session 2026-11-04

- Q: When an administrator disables a staff account, how quickly must its already-issued
  sessions stop working, and in which services? → A: Immediately in `core-api` (all staff
  endpoints); other services check only signature and expiry, so such a session can still
  be accepted there until it expires.
- Q: While the core backend is unreachable, should the telemetry gateway keep accepting
  position reports from buses whose device keys it has already verified? → A: Yes, for keys
  verified within a short bounded window (set in the plan); unknown or out-of-window keys
  are refused, and a revocation made during an outage may be missed until the window ends.
- Q: How does a newly created staff member get their first password, and can any user change
  their own password afterwards? → A: The administrator types the initial password; any
  signed-in user (passenger, operator or admin) can change their own password by giving the
  current one; no forced change at first sign-in.
- Q: In an environment without seeded test accounts (production), how is the very first
  administrator created, and may the last active administrator be disabled? → A: On first
  start with no administrator present, the core backend creates one from an email and
  password supplied as deployment secrets and never overwrites an existing account; the
  last active administrator cannot be disabled.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Passenger creates an account and signs in (Priority: P1)

A passenger registers with an email address and a password, signs in, and gets a session
that lets them use passenger features (tickets, subscriptions, notification inbox). They can
sign out by discarding the session on their device (there is no server-side sign-out in this release), and the session stops working when it expires.

**Why this priority**: Every account-bound passenger feature (purchase, QR tickets, inbox)
depends on knowing who the passenger is. Nothing else in the MVP purchase path can start
without it.

**Independent Test**: Register a new account, sign in, call a passenger-only endpoint
successfully, then call it with no session, an expired session and a tampered session and
see each refused.

**Acceptance Scenarios**:

1. **Given** no account for an email, **When** a passenger registers with a valid email and
   an acceptable password, **Then** an account with the passenger role exists and the
   passenger can sign in.
2. **Given** an existing account, **When** the passenger signs in with the right password,
   **Then** they receive a session that identifies them and their role.
3. **Given** an existing account, **When** someone signs in with a wrong password or an
   unknown email, **Then** sign-in is refused with the same response in both cases.
4. **Given** an email already registered, **When** someone registers again with it (any
   letter case), **Then** registration is refused and the existing account is unchanged.
5. **Given** a valid session, **When** it expires, **Then** passenger endpoints refuse it
   and the passenger must sign in again.
6. **Given** a signed-in user of any role, **When** they change their password giving the
   correct current password and an acceptable new one, **Then** the next sign-in needs the
   new password and the old one is refused.
7. **Given** a signed-in user, **When** they change their password giving a wrong current
   password, **Then** the change is refused and the password is unchanged.

---

### User Story 2 - Every endpoint enforces who may call it (Priority: P1)

Each endpoint of the core backend declares which roles may call it (anonymous, passenger,
operator, admin, device). Calls from anyone else are refused with a distinguishable
"not signed in" or "not allowed" answer, and a passenger can only ever reach their own data.

**Why this priority**: Without enforcement on every endpoint, accounts and keys protect
nothing. It must exist before feature endpoints multiply, so each later feature is born
protected.

**Independent Test**: Take the list of all endpoints and, for each one, call it as each role
plus anonymous; the outcome must match the declared access table exactly.

**Acceptance Scenarios**:

1. **Given** an endpoint limited to administrators, **When** a passenger, an operator, a
   device and an anonymous caller each call it, **Then** all four are refused and an
   administrator is allowed.
2. **Given** an endpoint with no declared access rule, **When** it is called by anyone,
   **Then** it is refused (deny by default) and a test flags the missing rule.
3. **Given** two passengers A and B, **When** A requests B's tickets or notifications,
   **Then** the request is refused or returns nothing of B's.
4. **Given** read-only public information (lines, stops, schedules, health probes), **When**
   an anonymous caller requests it, **Then** it is served without an account.

---

### User Story 3 - Administrator registers a bus or validator and issues a device key (Priority: P1)

An administrator registers a bus or a validator as a device and issues it an API key. The key
is shown once. The device presents the key on each request and is accepted only for the
device role and only for endpoints open to devices.

**Why this priority**: Telemetry from buses (FR-17) and the validator app (FR-24) cannot
authenticate without it, and features 003 and 007 are blocked on the key contract.

**Independent Test**: Register a bus, issue a key, call a device endpoint with the key and
see it accepted; call a passenger or admin endpoint with the same key and see it refused;
call with a wrong key and see it refused.

**Acceptance Scenarios**:

1. **Given** an administrator session, **When** they register a device with a name and a type
   (bus or validator), **Then** the device appears in the device list.
2. **Given** a registered device, **When** the administrator issues a key, **Then** the full
   key is shown once and never again; only a non-reversible form is stored.
3. **Given** a valid device key, **When** the device calls an endpoint open to devices,
   **Then** the call is accepted and the caller is identified as that device and its type.
4. **Given** a valid device key, **When** it is used on an endpoint not open to devices,
   **Then** it is refused.
5. **Given** an unknown or malformed key, **When** presented, **Then** the call is refused
   with no information about which keys exist.

---

### User Story 4 - Administrator revokes a device key (Priority: P2)

An administrator revokes a key (lost validator, decommissioned bus). From the next request
after revocation, the key is refused.

**Why this priority**: Required by FR-40 and by the security story, but nothing blocks on it
for the MVP build; issuing comes first.

**Independent Test**: Use a key successfully, revoke it, use it again and see it refused;
check that other keys of the same device and other devices are unaffected.

**Acceptance Scenarios**:

1. **Given** an active key, **When** an administrator revokes it, **Then** every request
   presenting that key after the revocation is refused.
2. **Given** a request in flight at the moment of revocation, **When** it is evaluated,
   **Then** it is either accepted as before the revocation or refused as after it, never
   left in an inconsistent state.
3. **Given** a revoked key, **When** an administrator issues a new key for the same device,
   **Then** the new key works and the revoked key stays refused.

---

### User Story 5 - Administrator creates staff accounts (Priority: P2)

Staff (operators and administrators) cannot self-register. An administrator creates their
accounts with an email, a role and an initial password the staff member can then use to sign
in. An administrator can disable a staff account.

**Why this priority**: Needed by the admin console (010) and operator functions, but those
come after the MVP pipeline; seeded staff cover earlier integration.

**Independent Test**: As administrator create an operator, sign in as that operator, confirm
operator endpoints work and admin-only endpoints are refused; disable the account and confirm
sign-in and existing sessions stop working.

**Acceptance Scenarios**:

1. **Given** an administrator session, **When** they create a staff account with a role of
   operator or admin, **Then** that person can sign in with the role they were given.
2. **Given** a passenger or operator session, **When** they try to create a staff account,
   **Then** it is refused.
3. **Given** the public registration endpoint, **When** a caller asks for an operator or
   admin role, **Then** the role is ignored and only a passenger account can be
   created that way.
4. **Given** a disabled staff account, **When** its holder signs in or uses an existing
   session on the core backend, **Then** it is refused from the next request.
5. **Given** exactly one active administrator, **When** an administrator tries to disable
   that account, **Then** it is refused and the account stays active.
6. **Given** an environment with no administrator and initial-admin secrets supplied, **When**
   the core backend starts, **Then** one administrator exists with that email; **When** it
   restarts, **Then** no account is created, changed or overwritten.

---

### User Story 6 - Other teams build against the contract and seeded identities (Priority: P2)

Teams building telemetry, purchase, validation, the passenger web and the admin console get
a frozen description of how identity travels (role names, what a session carries, how a
device presents its key) and ready-made development identities: one test user per role and one
static bus key and validator key, usable in local and development environments only.

**Why this priority**: These are the unblockers U2 and U5 in `docs/team-plan.md`; the plan
approval is the point after which others may code against the contract.

**Independent Test**: A consumer written only from the contract (no access to the core
source) can authenticate as each seeded identity in a local Compose run and is refused on
endpoints outside that identity's role.

**Acceptance Scenarios**:

1. **Given** the local or development environment, **When** it starts, **Then** one seeded
   passenger, operator and admin account and one seeded bus key and validator key exist.
2. **Given** a production-like environment, **When** it starts, **Then** no seeded account or
   static key exists unless explicitly configured by the operator of that environment.
3. **Given** the frozen contract, **When** a later feature needs an extra role or claim,
   **Then** the change follows the contract versioning path in the constitution (III) and is
   reviewed by every affected owner.

---

### Edge Cases

- Two registrations with the same email arrive at the same moment: exactly one succeeds.
- Email with different letter case or surrounding spaces is treated as the same email.
- Password too short, too common or equal to the email: registration refused with a reason
  the user can act on. No maximum length that blocks passphrases up to a reasonable size.
- Repeated failed sign-ins for one account or from one source are slowed or temporarily
  blocked without revealing whether the email exists.
- Session of a disabled account: refused by the core backend at the next request, not only
  at expiry; other services check only signature and expiry, so they may still accept it
  until it expires.
- Role of an account is changed while it holds a session: the new role applies no later than
  the session's expiry (short-lived sessions); disabling applies immediately in the core
  backend.
- Session signed with the wrong key, with the wrong algorithm, with no signature or with a
  missing or unknown role: refused.
- Device key used by a different device type than registered (e.g. bus key on validator
  endpoint): refused.
- Authentication data unavailable (database down): protected endpoints fail closed (refuse),
  while public read-only endpoints keep serving schedule data (NFR-10).
- Core unreachable from the telemetry gateway: reports from buses whose key was verified
  within the contract's window are still accepted; all others are refused. A key revoked
  during the outage may still be accepted until its window ends; this gap is documented and
  tested, not hidden.
- A key or password appears in a log line, error message, audit-style record or response
  body after creation: never allowed (constitution V).
- Very large or malformed authentication headers or bodies are refused without crashing the
  service.
- Clock skew between services around session expiry: handled by a documented tolerance, not
  by accepting expired sessions.

## Requirements *(mandatory)*

### Functional Requirements

- **AUTH-001** (FR-42): Passengers MUST be able to self-register with an email and a password
  and sign in; only the passenger role can be obtained by self-registration.
- **AUTH-002** (FR-42): Passwords MUST be stored only in a non-reversible, salted form and
  MUST never appear in responses, logs or events.
- **AUTH-003** (FR-42): Sign-in MUST return a signed session that identifies the account and
  its role and has a bounded lifetime; sessions that are expired, altered or unsigned MUST be
  refused.
- **AUTH-004** (FR-42): Sign-in failures for unknown email and wrong password MUST be
  indistinguishable to the caller, and repeated failures MUST be rate-limited.
- **AUTH-005** (FR-42): Email addresses MUST be unique regardless of letter case, including
  under concurrent registration.
- **AUTH-006** (FR-42): Administrators MUST be able to create operator and admin accounts and
  to disable them, setting an initial password when creating the account and, later, a new
  password for a staff account whose holder has forgotten it; disabling MUST stop
  sign-in and MUST make the core backend refuse the
  account's existing sessions from the next request. Other services verify only the
  session's signature and expiry and are not required to know that an account is disabled.
- **AUTH-007** (FR-43): The roles MUST be exactly passenger, operator, admin and device
  (device has the subtypes bus and validator). An administrator MAY do everything an
  operator may.
- **AUTH-008** (FR-43): Every endpoint of the core backend MUST declare its allowed roles (or
  that it is public); an endpoint without a declaration MUST be refused, and a test MUST list
  all endpoints and verify the access decision per role.
- **AUTH-009** (FR-43, FR-46): A passenger MUST only be able to read or change their own
  account, tickets, subscriptions and notifications.
- **AUTH-010** (FR-43): "Not signed in" and "signed in but not allowed" MUST be distinct,
  machine-readable outcomes, with no detail that helps an attacker.
- **AUTH-011** (FR-40): Administrators MUST be able to register buses and validators as
  devices, list them, and disable a device.
- **AUTH-012** (FR-40, FR-17): Administrators MUST be able to issue device keys; a key MUST be
  shown in full only at issuance and stored only in non-reversible form.
- **AUTH-013** (FR-40): Administrators MUST be able to revoke a device key; a revoked key MUST
  be refused from the next request after the revocation completes.
- **AUTH-014** (FR-17, FR-24): A device key MUST authenticate the caller as the device role
  with its type, and MUST be accepted only on endpoints that list the device role (and that
  type).
- **AUTH-015**: The core backend MUST expose a way for other components (telemetry gateway,
  validator-facing endpoints) to verify a device key and learn the device identity and type,
  with the outcome "valid", "invalid" or "revoked" (shape defined in the plan contract). A
  consumer MUST ask the core on every request while the core is reachable (so a revocation
  takes effect at once), and MAY fall back to a remembered "valid" outcome only while the core
  is unreachable and only if it was obtained within the bounded window defined in the contract
  (stale-if-error); it MUST refuse any key not verified within that window.
- **AUTH-016**: Development and local environments MUST provide one seeded user per role and
  one static bus key and one static validator key; seeded identities MUST NOT exist in
  production unless explicitly configured. In an environment with no administrator, the core
  backend MUST create the first administrator at start from an email and password supplied
  as deployment secrets, MUST NOT create, change or overwrite an account when an
  administrator already exists. If no administrator exists and the secrets are missing, the
  core backend MUST log an error and report itself as not ready (it still starts, because
  components start without their database, NFR-10). Configuration that is unsafe for
  production (dev defaults or seeded identities in a production-marked environment) MUST
  stop the process at startup.
- **AUTH-017** (NFR-02, constitution III): The identity contract (role names, what a session
  carries, how a device presents its key, error outcomes) MUST be published in
  `crates/contracts`, versioned, and covered by contract tests on the producing and consuming
  sides before other features code against it.
- **AUTH-018** (constitution IV): Authentication data stores MUST tolerate duplicate and
  concurrent requests (registration, key issue, revoke) without corrupting state; failures to
  reach the store MUST refuse protected access rather than allow it.
- **AUTH-019** (FR-41 interface): Sign-ins, failed sign-ins, key issue and revoke, staff
  account creation and disable MUST be observable as security events with who, what and when
  and without secrets, in a form feature 013 can persist in the same transaction as the
  change. Password changes are included. Log output MUST NOT contain email addresses, passwords, tokens or keys; where an identifier is needed in logs it is hashed or replaced by the account id. Log output MUST NOT contain email addresses, passwords, tokens or keys; where an identifier is needed in logs it is hashed or replaced by the account id.
- **AUTH-020** (FR-42): Any signed-in user MUST be able to change their own password by
  giving the current one; the new password MUST meet the same rules as at registration, a
  wrong current password MUST be refused and rate-limited like a failed sign-in, and the
  change MUST be a security event.
- **AUTH-021** (FR-40, FR-42): The last active administrator MUST NOT be disable-able by any
  action, including concurrent ones.

### Key Entities

- **Account**: a person's login identity: email (unique, case-insensitive), role (passenger,
  operator or admin), state (active or disabled), credentials in non-reversible form,
  creation time.
- **Session**: proof of a successful sign-in: who, which role, issued and expiry times,
  integrity protection. Short lived; not an entity the passenger manages.
- **Device**: a registered bus or validator: name or identifier, type, state (active or
  disabled), registration time. A validator is later linked to a bus by feature 007.
- **Device Key**: a secret issued for one device: non-reversible stored form, issued time,
  issuer, state (active or revoked), revoked time and revoker.
- **Access Rule**: for each endpoint, the set of roles allowed (or "public").
- **Security Event**: a record that a sign-in, failure, key issue or revocation, or staff
  account change happened (who, what, when), consumed by feature 013.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A new passenger can register and reach a signed-in state in under 1 minute
  using the passenger web (feature 009b), without staff help. (Verified by feature 009b; this feature supplies the API.) (Verified by feature 009b; this feature supplies the API.)
- **SC-002**: 100% of core-backend endpoints are covered by an automated access test for each
  of the five caller kinds (anonymous, passenger, operator, admin, device); an endpoint with
  no declared rule fails the test run.
- **SC-003**: 0 requests with a revoked, expired, tampered or unknown credential are served in
  the failure tests, including requests racing a revocation; the only accepted exception is
  a key revoked during a core outage, within the contract's cache window, and it is covered
  by a test that shows the window is respected.
- **SC-004**: 100 concurrent registrations for one email create exactly 1 account.
- **SC-005**: A consumer built only from the published contract authenticates as each seeded
  identity and is refused outside its role in an end-to-end Compose run.
- **SC-006**: Device and session checks keep validations within the NFR-12 target (95% within
  1 second) at the load defined in NFR-12. (Measured by feature 015's load test; until then it is reported as not measured.) (Measured by feature 015's load test; until then it is reported as not measured.)
- **SC-007**: Searching logs, responses and stored data after the test suite finds 0
  plaintext passwords and 0 plaintext device keys (other than the one-time issuance
  response).

## Assumptions

- Anonymous browsing of lines, stops and schedules stays allowed (FR-01, NFR-10); everything
  that creates, buys or reads personal data requires an account.
- An administrator inherits every operator permission; operator-only functions are therefore
  also open to admins.
- Password reset for forgotten passwords, email verification, multi-factor authentication,
  social sign-in and account deletion by the passenger are out of scope (not in D-11). No
  email is sent by the system (D-08), so a forgotten passenger password has no recovery in
  this release. A forgotten staff password is recovered by another administrator setting a
  new password for that account (AUTH-006); this recovery path was not part of the
  clarification answers and is proposed here for the reviewer to confirm. A sole
  administrator who forgets their password is not recoverable except by redeployment.
- A device may hold several active keys at once so a key can be rotated without downtime;
  each key is revocable on its own.
- Session lifetime, password rules (minimum length), sign-in rate limits and clock-skew
  tolerance are chosen in the plan and recorded in the contract; the plan must state them
  with a reason, not leave them implicit. Proposed starting point for the team to confirm in
  `/speckit-clarify`: short-lived session (about 1 hour, no refresh in the MVP), minimum
  password length 10.
- Other services verify sessions by signature and expiry alone (see Clarifications), so they
  need only the means to verify signatures, never a call to the core per request. How they
  verify device keys (a verification call with a bounded-window cache, per Clarifications)
  and how session signatures are verified (shared secret or key pair) is a plan decision that must be agreed
  with the owners of 003 (telemetry gateway), 007 (validator) and 008 (notifications) and
  recorded in `crates/contracts`; the device-key header name is part of that contract.
- Persistence of security events is feature 013; this feature only guarantees the events
  exist in a form 013 can store (AUTH-019).
- Seeded identities and static keys are for local and development environments only and are
  recorded as such; they are not a statement about production readiness (constitution II).
- Roles are not temporal: no scheduled or expiring role grants.
- Depends on: no other feature. Needed by: 003 (device keys), 006, 007, 010, 011, 013,
  009b.
