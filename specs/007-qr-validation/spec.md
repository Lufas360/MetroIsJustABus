# Feature Specification: QR Ticket Validation (API)

**Feature Branch**: `007-qr-validation`
**Created**: 2026-11-16
**Status**: Draft
**Input**: Team plan feature 007, API slice (owner Miguel); FR-04, FR-23, FR-25, FR-26, FR-27, FR-28 and the core side of FR-24; access matrix FR-43. The validator web application is Luís's separate slice.

## Context

A passenger with a ticket shows a QR code. A validator, a device registered to a bus, scans it and the core backend decides whether the ticket is acceptable for this use, records every successful validation, and tells the validator the result and, when rejected, the reason. The QR code carries a signed token (ticket id, issue time, signature) so a forged or altered code is refused without a lookup guess, and the backend is always the one that decides: validation is online only.

This feature is the API: the token a passenger's client displays, the validation call a validator makes, and the validation history staff read. The camera, the bus registration screen and the accepted/rejected display are the validator web application (FR-24, FR-28 display), owned by Luís, and the passenger QR display belongs to feature 009b. Tickets are created by [006 ticket-purchase](../006-ticket-purchase/spec.md); passes belong to feature 011.

"60 minute validity" in the request is read as FR-18 states it: a single ride is valid for 60 minutes **from its first validation**, with transfers allowed. It is not a 60 minute lifetime of the QR token itself.

## Relevant Requirements

- FR-04: decide whether a ticket is valid for the attempted use and record each successful validation. Tested at the validity boundaries and under duplicate and concurrent requests.
- FR-18 (single ride): valid 60 min from first validation, transfers allowed.
- FR-23: the QR code holds a signed token (ticket id, issued_at, signature); unsigned or tampered tokens are rejected.
- FR-24 (core side): the validator authenticates with a device API key and is registered to a bus. The camera and application are the validator slice.
- FR-25: validation is online only; when the backend is unreachable the validator shows "cannot validate" and retries with the same idempotency key.
- FR-26: a rescan of the same ticket on the same bus within 2 minutes is the same validation, not a new journey.
- FR-27: exactly one of several concurrent validations of the same unused single ride is accepted.
- FR-28: the result is accepted or rejected with a reason: expired, used, invalid or unknown.
- FR-39 and FR-43: staff read validation history and statistics; access follows the [002 access matrix](../002-auth-roles-devices/contracts/access-matrix.md), which already reserves `GET /api/v1/tickets/{id}/qr` (`Pa`), `POST /api/v1/validations` (`Dv(validator)`) and `GET /api/v1/admin/validations` (`Op`) for this feature.
- NFR-03, NFR-09, NFR-10: timeouts, retries, duplicates and recovery keep data consistent; events go through the transactional outbox; validation keeps working when the stream or notifications are down.
- Q4 target (illustrative): 95% of validations complete within 1 s.

## Clarifications

### Session 2026-11-16

- Q: How does the 60 minutes in the request relate to FR-18? → A: Read as FR-18 states it, 60 minutes from the first validation of a single ride. The signed token has no short lifetime of its own.
- Q: How is a validator tied to a bus? → A: An administrator links it to a bus when registering it (a new field in the 002 device registry); the key decides the bus, the request cannot.
- Q: What does a later scan on a different bus inside the 60 minutes do? → A: It is accepted as a transfer and recorded, the window does not move; exactly one first validation wins a race (FR-27 read as the first validation). `used` is for a voided ticket.
- Q: Does a rescan within 2 minutes still repeat an accepted answer after the 60 minute window ended? → A: Yes, the owner chose to keep it (analysis finding I2, option A); at most 2 minutes past the window, same bus only.
- Q: Which ticket types are in scope? → A: The single ride that 006 issues. The token and validation outcome are not specific to it, but pass validity (3-day, monthly) belongs to 011.

## User Scenarios & Testing

### User Story 1 - Validate a ticket on a bus (Priority: P1)

A passenger shows the QR code of an issued single ride; the validator on the bus submits it and gets an accepted result, and the validation is recorded.

**Why this priority**: This is the point of selling tickets and the critical path to the validator application and the passenger QR display.

**Independent Test**: With a seeded passenger, an issued single ride and the seeded validator device key, fetch the ticket's QR token as the passenger, submit it as the validator, and read the recorded validation.

**Acceptance Scenarios**:

1. **Given** a passenger who owns an issued, never-validated single ride, **When** they fetch its QR token, **Then** they receive a signed token naming only the ticket id, the issue time and the signature, and no personal data.
2. **Given** that token, **When** the registered validator submits it with an idempotency key, **Then** the result is accepted, the ticket's 60 minute window starts at that moment and the validation is recorded with the ticket, the validator, the bus and the time.
3. **Given** a ticket validated 59 minutes and 59 seconds ago, **When** it is submitted again, **Then** it is still inside its window; at exactly 60 minutes and after, the result is rejected as expired, except that a rescan on the same bus less than 2 minutes after its last accepted validation repeats that accepted answer (QRV-010).
4. **Given** a token whose signature is wrong, whose ticket id or issue time was altered, or that is not a token at all, **When** it is submitted, **Then** it is rejected as invalid and the rejection is recorded without a ticket link; no ticket changes.
5. **Given** a correctly signed token for a ticket that does not exist (or was removed), **When** it is submitted, **Then** it is rejected as unknown and the rejection is recorded without a ticket link; no ticket changes.
6. **Given** a request without a valid device key, from a passenger or staff session, or from a bus device, **When** it calls the validation route, **Then** it is refused as the access matrix defines and nothing is recorded.
7. **Given** a passenger, **When** they ask for the QR token of a ticket that belongs to someone else, **Then** it is indistinguishable from a missing ticket.

---

### User Story 2 - Retry and rescan safely (Priority: P1)

A validator repeats a request because the response was lost, or the passenger is scanned twice by accident; the result is the same and no second journey is recorded.

**Why this priority**: FR-25 and FR-26; without it every network glitch or double scan changes the ticket's state.

**Independent Test**: Submit the same validation repeatedly with one idempotency key, then rescan the same ticket on the same bus before and after 2 minutes, and count recorded validations.

**Acceptance Scenarios**:

1. **Given** a completed validation, **When** the identical request is repeated with the same idempotency key, **Then** the original result is returned and nothing new is recorded.
2. **Given** a key already used for a different ticket or token, **When** it is reused, **Then** the request is rejected as a conflict and nothing changes.
3. **Given** a ticket validated on a bus, **When** the same ticket is scanned again on the same bus within 2 minutes under a new key, **Then** the result is that same validation and no new journey is recorded.
4. **Given** the backend is unreachable, **When** the validator retries with the same key after recovery, **Then** it gets one result and at most one validation exists.
5. **Given** the database or core is down, **When** a validation is attempted, **Then** the caller gets a clear "cannot validate" style failure, no result is invented, and nothing is recorded.

---

### User Story 3 - Exactly one winner under concurrency (Priority: P1)

Several validators submit the same unused single ride at the same moment; exactly one is accepted as the first validation.

**Why this priority**: FR-27 and NFR-03; a single ride must not be used twice by racing scans.

**Independent Test**: Fire many simultaneous validations of one unused ticket from several validators and buses and count accepted first validations.

**Acceptance Scenarios**:

1. **Given** one unused single ride, **When** N validators submit it concurrently with different keys, **Then** exactly one first validation is recorded and the others are answered by the ordinary rules, none moving the window: a loser on a different bus is a transfer and a loser on the same bus as another accepted scan, less than 2 minutes apart, is a rescan (QRV-009, QRV-010).
2. **Given** concurrent submissions that share a key, **When** they are processed, **Then** they all get the same result and one validation exists.
3. **Given** the service stops after the winner is decided and before the response is sent, **When** the validator retries with the same key, **Then** it gets the original accepted result and the window has not moved.

---

### User Story 4 - Staff read validation history (Priority: P2)

An operator or admin lists validations and gets counts, so the admin console can show validation history and statistics.

**Why this priority**: FR-39 depends on it, but a passenger can be validated without it.

**Independent Test**: Record accepted and rejected validations, then list as an operator and as a passenger.

**Acceptance Scenarios**:

1. **Given** recorded validations, **When** staff list them, **Then** they see newest first, with time, ticket, bus, validator and outcome, in pages.
2. **Given** a passenger, a device or no session, **When** they call the history route, **Then** it is refused as the access matrix defines.
3. **Given** rejected attempts, **When** staff read statistics, **Then** accepted and each rejection reason are counted separately for a chosen period.

### Edge Cases

- Two different buses scan the same ticket within the 60 minutes (a transfer): accepted and recorded as a transfer, the window does not move (QRV-009).
- A rescan on the same bus exactly at 2 minutes and just before it: boundary tests for FR-26.
- A ticket validated at 23:59 and checked after midnight: the window is 60 minutes of real time, not a calendar day.
- A token for a ticket that was voided by staff (FR-38, feature 010) is rejected as `used` once such a state exists; voiding itself belongs to 010.
- A validator whose key is revoked mid-service is refused on its next call.
- A validator with no linked bus is refused (QRV-008).
- A malformed, oversized or non-UTF-8 token is rejected as invalid before any lookup, and every rejection is recorded. There is no bound or retention rule on rejected records in this release; a validator that floods the history is disabled by an administrator (002), which is a stated limit, not a solved risk.
- A signing secret rotation: tokens signed under a retired secret are rejected as invalid; rotation is out of scope for the first release.
- Clock differences between validator and server: only the server clock decides validity.

## Requirements

### Functional Requirements

- **QRV-001** (FR-23, FR-43): A passenger MUST be able to obtain the QR token of a ticket they own; the token holds the ticket id, the issue time and a signature, and no personal data, card data or account id. Other roles and other accounts' tickets follow the access matrix.
- **QRV-002** (FR-23): The signature MUST be made with a secret held only by the backend; a token MUST be rejected as invalid when the signature does not verify, when any signed field was changed, or when it is not a well-formed token.
- **QRV-003** (FR-24, FR-43): A validator device MUST be able to submit a token for validation, authenticating with its device key; any other caller is refused as the access matrix defines, including bus devices.
- **QRV-004** (FR-04, FR-18): A single ride MUST be valid for 60 minutes from its first validation, with the window measured by the server clock and the boundary at exactly 60 minutes expired.
- **QRV-005** (FR-04): Each decided validation request MUST be recorded with the validator, the bus, the time, the kind and the outcome, and with the ticket when there is one, in the same transaction that changes the ticket's state. Only a `first` or `transfer` validation is a journey; a rescan and a rejection are recorded but are not journeys.
- **QRV-006** (FR-28): Every validation answer MUST be an accepted or rejected result; a rejection MUST carry one reason: `expired`, `used`, `invalid` or `unknown`.
- **QRV-007** (FR-25): Validation MUST be online only; when the backend or its database cannot decide, the caller MUST get a failure that is distinct from any accepted or rejected result, and nothing MUST be recorded.
- **QRV-008** (FR-24): Each validation MUST be attributed to the bus its validator is linked to. An administrator links a validator to a bus when registering it, so the bus comes from the device key and never from the request; a validator with no bus MUST be refused. This adds a bus link to the 002 device registry, which needs the 002 contract owners' review.
- **QRV-009** (FR-18, FR-27): Exactly one of any number of concurrent first validations of an unused single ride MUST be accepted and start its window. Every other scan of that ticket on a different bus inside the 60 minutes MUST be accepted as a transfer and recorded as one, without moving the window. The others of a concurrent race are answered by the same rules, so one on the same bus as an accepted scan less than 2 minutes earlier is a rescan (QRV-010), not a transfer. FR-27 is therefore read as exactly one first validation. The reason `used` is for a ticket staff voided (feature 010).
- **QRV-010** (FR-26): A rescan of the same ticket on the same bus less than 2 minutes after its last accepted `first` or `transfer` validation MUST be treated as the same validation: the same result, no new journey and no new record of a journey, even when the 60 minute window ended in between (the first answer was accepted; the extra time is at most 2 minutes and only on the same bus).
- **QRV-011** (FR-25, NFR-03): Every validation request MUST carry an idempotency key; repeating a request with the same key and identical content MUST return the original result, and reusing a key with different content MUST be rejected as a conflict.
- **QRV-012** (NFR-03): Concurrent requests that share a key MUST produce one result and at most one recorded validation.
- **QRV-013** (FR-04, FR-39, FR-43): Staff MUST be able to list recorded validations newest first in pages, and read counts of accepted validations and of each rejection reason for a period; other roles are refused.
- **QRV-014** (NFR-09, NFR-10): Accepted validations MUST be announced through the transactional outbox in the same transaction, and validation MUST keep working when the event stream or notifications are down. [The event's consumers are not in this feature's scope.]
- **QRV-015** (NFR-03): Responses and logs MUST NOT expose the signing secret, a full token on rejection, or personal data; a rejection reason MUST NOT reveal more than the reason.
- **QRV-016** (FR-43): The signing secret MUST be configuration, not code; a development default is allowed outside production and MUST be refused when the environment is production.
- **QRV-017** (Q4): The decision for a validation MUST complete within 1 s for 95% of requests under the normal load (illustrative target; verified by feature 015, otherwise recorded as `not measured`).
- **QRV-018** (FR-46, FR-43, AUTH-009; added 2026-12-09 by feature 013's visibility check, AUD-010): A passenger MUST be able to list, newest first and in pages, the validations recorded for a ticket they own, with the time (UTC and Europe/Lisbon), the kind, the outcome, the reason of a rejection and the bus. The list MUST NOT carry the validator, an account, a token or any other passenger's data. Another account's ticket, a missing one and a malformed id MUST all be `404`, so the answer does not tell a stranger's ticket from none. Only a passenger reaches the route; operators, administrators and devices are refused as the access matrix says. Rows with no ticket (`invalid`, `unknown`) belong to nobody and MUST NOT be listed.

### Key Entities

- **QR token**: the signed value a passenger shows. Holds the ticket id, the issue time and a signature. It proves a ticket was issued by the system; it does not by itself say the ticket is currently usable.
- **Ticket** (from 006): an issued single ride owned by one account. This feature adds its first-validation time and window.
- **Journey**: one use of a ticket that counts: a `first` or a `transfer` validation. A rescan repeats a journey and a rejection is not one.
- **Validation**: one decided request, with the ticket when there is one, the validator, the bus, the time, the kind (`first`, `transfer`, `rescan` or `rejected`), the outcome and the idempotency key it answered. Only `first` and `transfer` are journeys.
- **Validator device** (from 002): a registered device of type validator, authenticated by its key and attributed to one bus.
- **Validation outcome**: accepted, or rejected with one of `expired`, `used`, `invalid`, `unknown`.

## Success Criteria

### Measurable Outcomes

- **SC-001**: A passenger with an issued single ride can be validated once and the validation appears in staff history with the right ticket, validator and bus.
- **SC-002**: At the boundaries, a ticket is accepted at 59 min 59 s after its first validation and rejected as expired at 60 min 0 s, and a rescan on the same bus is the same validation at 1 min 59 s and an ordinary scan at 2 min 0 s; a rescan within 2 minutes of an accepted validation repeats that accepted answer even if the 60 minutes ended in between.
- **SC-003**: Across at least 20 concurrent submissions of one unused single ride, exactly one first validation is recorded; across repeated requests with one key, exactly one validation exists.
- **SC-004**: Every tampered, truncated, wrongly signed or unsigned token in a test set of at least 20 variants is rejected as invalid, each rejection is recorded without a ticket link, and none changes any ticket.
- **SC-005**: After the service is stopped between the decision and the response and restarted, a same-key retry returns the original result and the window is unchanged; with the database stopped, no validation is accepted or recorded.
- **SC-006**: No role other than the validator device can validate, and no passenger can obtain the QR token of another account's ticket; the access matrix rows for 007 are met.
- **SC-007**: In the normal case, 95% of validations complete within 1 s (illustrative target; verified by feature 015, otherwise `not measured`).

## Assumptions and Scope

- An issued single ride that has never been validated stays valid until it is used; the requirements give no time limit between purchase and first use. This is an assumption pending a stakeholder answer, not a decision, and it is covered by a test so the behaviour is stated rather than accidental.
- Single ride only; the 3-day and monthly passes (feature 011) validate under their own rules and are not specified here. The token and result shapes are not single-ride specific so passes can reuse them.
- Rotating, short-lived tokens (anti-screenshot) are a stretch goal in `requirements.md`, not in this feature; a screenshot of a QR can be shown by someone else, which the 2-minute and used-ticket rules mitigate but do not stop.
- The validator web application (camera, bus registration screen, result display), the passenger QR display and the admin validation pages are features owned by Luís (validator UI, admin console 010) and André (009b); this spec defines the API they use.
- Voiding a ticket and looking tickets up are FR-38 in feature 010; this feature only needs to reject a voided ticket once such a state exists.
- Audit entries for validations (feature 013) and occupancy (feature 012, validation never affects occupancy) are not added here.
- The access matrix rows for `GET /api/v1/tickets/{id}/qr`, `POST /api/v1/validations` and `GET /api/v1/admin/validations` already exist; this feature confirms or tightens them in its plan and any change needs the contract owners' review.
- Ticket data and the account and device checks come from 002 and 006 as built; this feature adds a first-validation time to the ticket and a validations table.
- The signing secret follows the existing fingerprint-secret pattern (`PURCHASE_FINGERPRINT_SECRET`, `AUDIT_FINGERPRINT_SECRET`); its name and minimum length are plan decisions.
