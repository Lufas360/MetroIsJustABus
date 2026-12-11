# Feature Specification: Passenger Passes, Occupancy and Lisbon Time (009d)

**Created**: 2026-12-09

**Status**: Draft

**Input**: 009d in the team plan and the passenger web specification.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Buy a pass and manage monthly renewal (Priority: P1)

A signed-in passenger buys a three-day or monthly pass, sees it in the wallet and can stop the next renewal of a monthly pass.

**Why this priority**: Passengers need to buy the fare that suits their travel and control recurring charges.

**Independent Test**: Buy each pass type with a test passenger and reopen the wallet. Exercise a declined payment and a purchase whose confirmation is lost. Separately cancel monthly renewal with and without a payment already in flight, then reload the wallet.

**Acceptance Scenarios**

1. Given the fare choices, when the passenger selects a three-day or monthly pass, checkout shows the chosen product and price before payment (€6.00 or €30.00 respectively). The monthly pass is identified as auto-renewing.
2. Given a confirmed payment for either pass, reopening the wallet shows exactly one pass for that purchase, its validity end in Lisbon time and any applicable renewal status. Given a declined payment, checkout shows the refusal and the wallet gains no pass.
3. Given a purchase that was submitted twice or whose response was lost, retrying or reopening checkout resumes the original purchase for the original fare. While the result is uncertain, checkout shows it as unconfirmed. When a completed payment is recovered, the wallet contains exactly one pass and there is exactly one charge for that purchase.
4. Given an active monthly pass with renewal enabled and no payment in flight, confirmed cancellation disables future renewal and leaves the validity end unchanged after reload. If the cancellation response is lost, the wallet shows the result as unconfirmed until it can recover the authoritative status.
5. Given a monthly renewal payment already in flight, when the passenger cancels and that payment later settles successfully, the wallet shows the confirmed paid extension after reload and future automatic renewals remain disabled.
6. Given a ticket without monthly renewal, an expired pass or a pass whose renewal is already disabled, the wallet offers no cancellation action. Given another passenger's pass, a request to view or cancel it reveals no private details and leaves renewal unchanged. If the passenger switches accounts while a request is pending, the first account's late response does not update the second account's checkout or wallet.

### User Story 2 - See advisory occupancy (Priority: P2)

A passenger checking a live trip can see how crowded it is.

**Why this priority**: A coarse occupancy level helps passengers decide whether to wait for another service.

**Independent Test**: Open the passenger live map with trips showing each supported occupancy level and one with unavailable occupancy.

**Acceptance Scenarios**

1. Given a monitored trip with a known level, when the passenger views it, then the map shows low, medium or full as supplied by the occupancy service, including when a live update changes the level. The passenger view exposes neither exact counts nor capacity.
2. Given a trip with missing occupancy or a temporary occupancy failure, when the passenger views the live map, then the level is shown as unavailable or omitted and browsing remains usable. A subsequent valid update restores the label.
3. Given a trip marked full, when a passenger buys a fare, then the advisory label does not block the purchase.

### User Story 3 - Read times in Lisbon service context (Priority: P3)

A passenger browsing schedules, live trips or the wallet sees times in the Lisbon time zone regardless of their device settings.

**Why this priority**: Travel and pass validity need to be understandable around midnight and clock changes.

**Independent Test**: Use a device set to another time zone and compare schedule, live-trip and wallet values against Lisbon reference times.

**Acceptance Scenarios**

1. Given a time near midnight in Lisbon, when the passenger reads it or uses the default service date for a dated trip, then the displayed clock time and service-date choice follow Lisbon and the published service-date association is preserved.
2. Given two departures during the repeated autumn hour, when the passenger views them, then both remain distinguishable and are ordered by their actual instants.
3. Given a spring clock change, when the passenger sees a departure or validity time crossing the change, then its display follows the Lisbon offset at that instant and no nonexistent local time is shown.

### Edge Cases

- A duplicate checkout submission or a timeout after payment must preserve a single purchase outcome. When the result is uncertain, the passenger must be able to recover it before starting a replacement purchase.
- Three-day passes and monthly passes with renewal already disabled must not offer a renewal cancellation action.
- A missing occupancy level must never be shown as low, and an update for one dated trip must never change another trip's label.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001 (FR-18, FR-03)**: Offer the two pass products alongside the existing single ride, show the selected price before confirmation and show confirmed purchases in the signed-in passenger's wallet.
- **FR-002 (FR-22, FR-43)**: Show the passenger's monthly renewal status and allow the owner to cancel future renewals without shortening the current validity. Persist and recover the authoritative outcome after reload.
- **FR-003 (FR-03, FR-22, NFR-03)**: Show whether checkout or cancellation succeeded, failed or remains unconfirmed. Recover after a timeout and prevent duplicate charges or passes for a retried purchase.
- **FR-004 (FR-29, FR-30, NFR-03)**: Show only the advisory server-provided occupancy level for the corresponding live trip, handle unknown or unavailable data and update the label when data returns. Keep browsing and purchase available during occupancy failure.
- **FR-005 (NFR-11)**: Display passenger schedule, live-trip and wallet times in Europe/Lisbon. Use Lisbon for default service-date selection, preserve published service dates and distinguish repeated local times without changing the underlying instants.

### Key Entities *(include if feature involves data)*

- **Pass** — A passenger's purchased fare, with product, price and validity.
- **Monthly renewal** — The status of automatic renewal associated with a monthly pass.
- **Live-trip occupancy** — An advisory low, medium, full or unavailable level for a dated trip.
- **Service date and instant** — The published service day and the actual time of an event, which may fall on different calendar dates near midnight.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: Both pass types show the specified price and appear once in the wallet after purchase. A declined purchase adds zero passes. A controlled timeout followed by retry produces at most one charge and one pass for the original purchase.
- **SC-002**: After cancellation without an in-flight renewal payment, the wallet shows renewal disabled after reload and the same validity end. If an already in-flight payment subsequently settles successfully, the wallet shows the server-confirmed paid validity extension and still shows renewal disabled after reload. A second passenger cannot view or change the pass.
- **SC-003**: The map correctly presents all three known occupancy levels and the unavailable case, shows zero exact counts and capacity values, and restores the correct level after a simulated outage. A full label leaves checkout available.
- **SC-004**: A reference set covering Lisbon midnight, the spring gap and the autumn repeated hour displays the expected local values on devices set to Lisbon and a second time zone. Both repeated-hour departures are distinguishable and in chronological order.

## Assumptions

- The existing passenger sign-in, checkout and wallet provide the starting point. Features 011 and 012 own pass validity, renewal processing and occupancy calculation. The team plan identifies their plans as dependencies.
- For this draft, the occupancy surface is the existing passenger live map. Time coverage focuses on schedules, live trips and wallet validity.
- This increment covers passenger presentation and actions. Backend renewal scheduling, occupancy calculation, ticket QR and the 009c inbox have separate feature ownership.
