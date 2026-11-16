# Feature Specification: Audit Log and History Views

**Feature Branch**: `013-audit-and-history`

**Created**: 2026-11-12

**Status**: Draft (awaiting `review-spec` approval)

**Owner**: Miguel Santos

**Requirements**: FR-41, FR-46; decision D-13, assumption A-05. Touches FR-43 (access rules),
FR-44 and FR-45 (history that other features produce). Persists the security events that
feature 002 emits (its R10 hand-over) and gives administrators the audit page reserved in the
002 access matrix (`GET /api/v1/admin/audit`, admin only).

**Input**: User description: "013 audit-and-history"

## Clarifications

### Session 2026-11-12

- Q: Does 013 build operator and passenger history views, or only the audit log? → A: Audit
  log only. Each producing feature (006, 007, 008, 004, 005) exposes its own history; 013
  verifies the cross-role visibility of FR-46 as those features land.
- Q: How is the attempted email of a failed sign-in stored? → A: As a keyed one-way
  fingerprint only, never as typed, so attempts can be grouped but the email cannot be read.
- Q: Is a sign-in refused by the rate limit (password never checked) written to the audit log?
  → A: The first throttled attempt per email fingerprint in each throttling window is
  recorded; further throttled refusals in that window are not recorded one by one. Every
  attempt whose password was actually checked is recorded.
- Q: Does an audit entry record the network address of the request? → A: Only entries made by
  staff accounts (operators and administrators) do. Passenger entries and failed or throttled
  sign-in entries carry no address.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Every staff change and security event is recorded (Priority: P1)

Whenever staff change something that matters (create or disable an account, register or
disable a device, issue or revoke a device key, change a password) or a security event happens
(sign-in, failed sign-in), the system keeps a permanent record of who did it, what happened,
when, and, for changes, the values before and after. The record is made together with the change:
if the change does not happen, no record exists, and if the change happens, the record exists.

**Why this priority**: Without the record there is nothing for an administrator to review,
and a record that can disagree with reality (a change with no entry, or an entry for a change
that rolled back) is worse than none. Everything else in this feature reads what this story
writes.

**Independent Test**: Perform each audited action once through the public interface, then read
the stored entries and compare them with what was done. Repeat with an action that is forced to
fail midway and confirm no entry remains.

**Acceptance Scenarios**:

1. **Given** an administrator, **When** they disable a staff account, **Then** one entry exists
   naming that administrator, the action, the affected account, the time, and the account's state
   before and after.
2. **Given** an action that fails and is rolled back, **When** the system settles, **Then** no
   entry for it exists.
3. **Given** a person who types a wrong password, **When** the sign-in is refused, **Then** a
   failed-sign-in entry exists and the person still receives the same indistinguishable refusal
   as before.
4. **Given** a successful action, **When** the entry cannot be stored, **Then** the action does
   not take effect and the caller is told the system is unavailable.
5. **Given** any entry, **When** it is inspected, **Then** it contains no password, password
   hash, session or device key, in any field including before and after values.

---

### User Story 2 - Administrator reviews the audit log (Priority: P2)

An administrator opens the audit log, sees the newest entries first, and narrows them by who
acted, what kind of action it was, what was affected, and a time range, so they can answer
"who disabled this device?" or "what happened around 14:00 yesterday?".

**Why this priority**: The log has value only if it can be read. It is P2 because it depends on
story 1 having something to show.

**Independent Test**: Seed a known set of entries from several actors, kinds and times, then
query with each filter alone and in combination and compare the result with the expected set.

**Acceptance Scenarios**:

1. **Given** entries from three actors, **When** the administrator filters by one actor, **Then**
   only that actor's entries appear, newest first.
2. **Given** entries across several days, **When** the administrator gives a time range,
   **Then** entries inside the range appear and those outside it do not, with times shown in
   Europe/Lisbon time (NFR-11).
3. **Given** thousands of entries, **When** the administrator opens the log, **Then** the first
   page appears quickly and later pages can be reached without missing or repeating an entry,
   even while new entries are being added.
4. **Given** an operator, a passenger, a device or no session, **When** they ask for the audit
   log, **Then** they are refused (FR-43) and nothing about its contents is revealed.
5. **Given** a filter that matches nothing, **When** it is applied, **Then** an empty result is
   shown, not an error.

---

### User Story 3 - The log cannot be altered (Priority: P2)

Entries can be added but never changed or removed through the system, not even by an
administrator, so the log can be trusted as evidence.

**Why this priority**: FR-41 requires an append-only log; an editable log is not an audit log.

**Independent Test**: Attempt to edit and to delete an entry through every interface the
system offers, and through a direct attempt at the data store with the application's own
credentials, and confirm each fails.

**Acceptance Scenarios**:

1. **Given** an existing entry, **When** any application interface or the application's data
   access attempts to change or delete it, **Then** the attempt fails and the entry is unchanged.
2. **Given** a deleted or disabled account or device that appears in entries, **When** the log
   is read, **Then** the entries remain and still identify who or what was involved.

---

### User Story 4 - History visibility follows the role (Priority: P3)

The features that produce history expose it themselves: tickets (006), validations (007),
notifications (008), delays and disruptions (004, 005). This feature does not add history
routes of its own. It owns the cross-role check of FR-46: an operator can reach operational
history and not the audit log, and a passenger reaches only their own tickets, validations and
notifications and never anyone else's. The check runs as each producing feature becomes
available, and a gap it finds is reported to that feature's owner.

**Why this priority**: It completes FR-46 but depends on features that are not built yet, so it
follows the audit log and is completed incrementally.

**Independent Test**: With two passengers who each hold tickets, validations and notifications,
sign in as each and confirm each sees only their own; sign in as an operator and confirm the
operational history is visible and the audit log is not.

**Acceptance Scenarios**:

1. **Given** two passengers with their own history, **When** one asks for their tickets,
   validations and notifications, **Then** only that passenger's items are returned, and an
   identifier belonging to the other passenger is refused as not found.
2. **Given** an operator, **When** they ask for operational history, **Then** they see it, and
   they cannot reach the audit log.
3. **Given** history older than any period (nothing is ever deleted, A-05), **When** it is
   requested, **Then** it is still there.
4. **Given** a producing feature that is not built yet, **When** the check runs, **Then** that
   feature's part is reported as pending, not as passed.

---

### Edge Cases

- Two staff actions happen at the same instant: both are recorded, each once, and neither
  entry is lost or merged.
- The same request is retried by a client after a timeout: the change happens once and exactly
  one entry exists.
- The audit store is unavailable: audited actions are refused rather than done unrecorded
  (fail closed); public read-only schedule browsing keeps working (NFR-10).
- The service restarts between the change and the response: the entry and the change are both
  present or both absent, never one without the other.
- A failed sign-in names an email that has no account: the entry is still made with the
  fingerprint only, and the caller still cannot tell whether the email exists.
- An attacker sends thousands of attempts at one email in a minute: the log gains one
  throttled entry per window plus one per attempt that reached the password check, and sign-in
  stays responsive for everyone else.
- A person pastes their password into the email field: the typed text is never stored, only
  the fingerprint.
- A very long or malformed value (such as an email of thousands of characters) is
  fingerprinted or stored in a bounded form without breaking the log or the page.
- An actor is later disabled or removed: their past entries still show who they were.
- Entries from a later feature (for example a ticket price change) must fit the same record
  without changing the log's shape.
- Filters with an end time before the start time, an unknown kind, or a malformed id are refused
  with a message that says which filter is wrong.
- Daylight-saving changeover hours in Europe/Lisbon: time filters and displayed times stay
  correct on both sides of the change.

## Requirements *(mandatory)*

### Functional Requirements

- **AUD-001** (FR-41): The system MUST keep a permanent audit entry for every staff change and
  every security event listed in AUD-002, recording who acted, what was done, what it affected,
  when, and for changes the values before and after.
- **AUD-002** (FR-41): Audited actions MUST include at least: sign-in and failed sign-in,
  password change, account creation, account disable, staff password set, device registration,
  device disable, device key issue and device key revoke. Features that add staff changes
  later (schedules, lines, disruptions, ticket types and prices) MUST be able to record theirs
  in the same log without changing its shape.
- **AUD-003** (FR-41): An audit entry MUST be stored in the same all-or-nothing step as the
  change it describes: a change that does not happen leaves no entry, and a change that happens
  always has one.
- **AUD-004** (FR-41): If an entry cannot be stored, the audited action MUST NOT take effect and
  the caller MUST be told the service is unavailable.
- **AUD-005** (FR-41): Entries MUST be append-only: no interface of the system, including those
  available to administrators and the application's own data access, can modify or delete an
  entry.
- **AUD-006** (constitution V): Entries MUST NOT contain passwords, password hashes, sessions or
  device keys, in any field.
- **AUD-007** (FR-46): Administrators MUST be able to list audit entries newest first, filtered
  by actor, kind of action, affected subject and time range (any combination), with stable
  paging that neither skips nor repeats entries while new ones arrive.
- **AUD-008** (FR-43, FR-46): Only administrators MUST be able to read the audit log; every
  other caller kind is refused, and the refusal reveals nothing about the log.
- **AUD-009** (NFR-11): Times MUST be stored in UTC and shown in Europe/Lisbon time.
- **AUD-010** (FR-46): This feature MUST verify, for each producing feature that exists, that
  operators can see operational history, that passengers see only their own tickets,
  validations and notifications, and that neither can read the audit log. It MUST NOT add
  history routes that duplicate those of the producing features. The producing features restrict
  by the identity in the verified session, never by a value in the request.
- **AUD-011** (A-05): The system MUST NOT delete audit entries or business history; retention
  policy beyond the project is documented, not implemented.
- **AUD-012** (feature 002 R10): The security events that feature 002 emits MUST start being
  persisted without changing the code paths that emit them.
- **AUD-013** (FR-41, constitution V): A failed sign-in MUST record only a keyed one-way
  fingerprint of the attempted email, never the text as typed. Attempts against the same email
  MUST produce the same fingerprint so administrators can group them, and the fingerprint MUST
  NOT let anyone read or recover the email. When the email belongs to an account, the entry
  also names that account.

- **AUD-014** (FR-41): A sign-in refused by the rate limit MUST be recorded once per email
  fingerprint per throttling window, as a distinct kind from a failed password check, and
  further throttled refusals in the same window MUST NOT each add an entry. Every attempt whose
  password was checked MUST be recorded.

- **AUD-015** (FR-41, constitution V): An entry made by a staff account MUST record the network
  address the request came from. An entry made by a passenger, or for a failed or throttled
  sign-in, MUST NOT record any network address. Addresses are shown to administrators only, as
  part of the audit log.

### Key Entities

- **Audit entry**: one permanent record. Who acted (an account, a device, or an attempted email),
  what kind of action, what it affected, when (UTC), for changes the values before and
  after, and, for staff-made entries only, the network address. Never holds a secret. Never
  changed after creation.
- **Actor**: the account or device that did something. May be disabled later; entries keep
  identifying them.
- **History item**: a read-only view of something another feature owns (ticket, validation,
  notification, delay, disruption), shown according to the viewer's role.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: For every audited action in AUD-002, a test that performs it finds exactly one
  matching entry, and a test that forces the action to fail finds none, in 100% of the listed
  actions.
- **SC-002**: An administrator can find a specific past action using the filters in under
  1 minute, and the first page of results appears within 500 ms for 95% of requests with
  100,000 entries stored (NFR-12 read target).
- **SC-003**: In a scan of every stored entry created by the test suite, zero contain a
  password, hash, session or device key.
- **SC-004**: 100% of attempts to edit or delete an entry through any interface of the system
  fail and leave it unchanged.
- **SC-005**: 100% of requests for the audit log by operators, passengers, devices and
  unauthenticated callers are refused, and 0 passenger history requests return another
  passenger's data in a two-passenger isolation test.
- **SC-006**: With 20 staff actions running at the same time, the log ends with exactly 20
  entries, none lost or duplicated.

## Assumptions

- Feature 002 (account and device actions, event emission) is merged and available; its event
  points are the first producers of entries.
- Entries for schedules, lines, disruptions and ticket prices are produced when those features
  adopt the shared record (001, 005, 006, 010); this feature provides the way to do so and does
  not edit those features.
- Purchases are not audited here: the 006 spec leaves purchase audit entries to 013 only if
  this feature's plan chooses to add them, and this spec does not.
- Business history is never deleted during the project (A-05); a real retention and
  data-protection policy is out of scope and documented only.
- Administrators are trusted to read the whole log; there is no per-administrator redaction.
- The administrator audit page in the admin console (010) consumes the read interface defined
  here; building the page is 010's task.
- One timezone applies throughout (Europe/Lisbon, A-02); the log is not exported in this release.
