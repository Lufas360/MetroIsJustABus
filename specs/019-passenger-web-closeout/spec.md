# Feature specification: Passenger web closeout

**Scope source**: [Team plan, André](../../docs/team-plan.md#andré-passenger-web), [requirements](../../docs/requirements.md), and the [017](https://github.com/Lufas360/MetroIsJustABus/blob/fb62be588b60305a0eb7899adeea2493d31fcf6f/specs/017-portal-navigation-wallet/spec.md) and [018](../018-passenger-journey-and-validation/spec.md) acceptance scopes.

- **SC-019-01** A passenger can browse the network, map and schedules, interpret live position, delay, occupancy and Lisbon time, and see an applicable cancellation or diversion. A disrupted feed times out without losing scheduled journeys. A confirmed empty refresh clears previous alerts. FR-01, FR-02, FR-15, FR-29, NFR-11.
- **SC-019-02** A passenger can register, sign in, buy a ticket or pass, recover a purchase without issuing a duplicate, present the QR, inspect only their own history and cancel eligible renewals. A late history response cannot populate another ticket or account. FR-03, FR-18–24, FR-42, FR-46, NFR-03, NFR-11.
- **SC-019-03** A passenger can subscribe to lines, stops and trips and receive, read and recover inbox notifications independently of ticketing. FR-32, FR-33, FR-46, NFR-03, NFR-10.
- **SC-019-04** The passenger journeys work with keyboard and narrow viewport and expose clear loading, empty, error and retry states. Critical browser scenarios run in CI against Compose. Each accepted result records the candidate SHA, evidence and independent review. NFR-04, NFR-07, PROC-01.

Scope includes the passenger side of the validator handoff and a repeatable demonstration. Admin workflows, validator/device changes, deployment infrastructure and disputed stakeholder requirements belong to their respective owners. Report shared defects with reproduction and ownership. Verify acceptance against an integrated candidate before declaring completion.
