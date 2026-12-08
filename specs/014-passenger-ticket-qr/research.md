# Research Decisions

## R1. Integrate with 007 on develop

**Decision.** Base the work on a revision of develop with purchase and wallet
(PR #118), the 007 producer (PR #78) and validator UI (PR #134).

**Rationale.** The inspected local checkout still has scaffold handlers. Remote
develop contains the QR contract and working-route wiring. The wallet still
needs the presentation action. Record the exact integrated revision before
implementation and test the producer and consumer together.

**Alternatives considered.** Building on the local scaffold can exercise
fixtures but cannot prove integration. Creating separate signing or validation
logic in 009b would duplicate 007 ownership.

Sources: [007 contract](https://github.com/Lufas360/MetroIsJustABus/blob/develop/specs/007-qr-validation/contracts/validation-api.md),
[producer PR](https://github.com/Lufas360/MetroIsJustABus/pull/78),
[validator PR](https://github.com/Lufas360/MetroIsJustABus/pull/134),
[wallet PR](https://github.com/Lufas360/MetroIsJustABus/pull/118).

## R2. Encode locally and keep the credential selection-scoped

**Decision.** Use a browser-compatible QR encoder, selected and pinned during
implementation after checking project dependency constraints. Render the
service-supplied opaque token locally and preserve its exact value. Scope the
request and rendered state to a fresh view for each ticket and session. Reuse
the existing bounded request and accessible feedback patterns with typed
outcomes for QR retrieval.

**Rationale.** The project has no QR encoder dependency. Local encoding avoids
disclosing a credential to an image service. A keyed view or equivalent
state boundary prevents both a stale render and a late response from revealing
the previously selected ticket.

**Alternatives considered.** A remote QR image generator would receive the
credential. Eagerly fetching the whole wallet exposes more credentials and
unnecessarily couples wallet loading to QR availability.

## R3. Keep eligibility and scan outcomes authoritative in 007

**Decision.** Display a successfully retrieved QR according to 007. The
current contract can return a credential even for a voided ticket, which the
validator rejects as used. Reserve presentation ineligibility feedback for an
explicit producer outcome if introduced, using a fixture to cover that UI state.

**Rationale.** Issuance time does not establish validity. The first accepted
scan starts the 60-minute window. A same-bus rescan inside 120 seconds
reuses the validation. An eligible transfer can be accepted without starting
a second ride.

**Alternatives considered.** A client-side age cutoff or inferring ineligibility
from a privacy-preserving 404 would misstate the producer decision.
