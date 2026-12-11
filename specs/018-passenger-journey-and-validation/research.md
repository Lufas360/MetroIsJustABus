# Research

## Disruption applicability

**Decision** — Consume the 005 public candidate feed and apply the documented dated-trip, line and stop rules in the consumer.

**Rationale** — The producer's filter widens across network variants. It cannot certify that each result affects the trip shown. Use existing live tracking for delay figures.

**Alternative** — Treating every returned candidate as applicable marks unrelated journeys. Moving applicability to the server would change the published contract.

## Passenger validation history

**Decision** — Add history to the selected wallet detail and page the 007 passenger endpoint introduced by PR #152.

**Rationale** — The endpoint enforces ticket ownership and returns the passenger-specific DTO. Reuse its cursor and Lisbon timestamp.

**Alternative** — The staff validation endpoint uses a different role and includes information outside the passenger view.
