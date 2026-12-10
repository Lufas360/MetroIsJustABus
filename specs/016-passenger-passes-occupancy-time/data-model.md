# Consumer Data Model

| Entity | Fields | Constraints |
| --- | --- | --- |
| Fare | `id`, `kind`, `price_cents`, `currency` | Server catalog is authoritative. Known kinds are `single_ride`, `pass_days` and `pass_monthly`. Tolerate unknown kinds without mislabelling them. |
| Purchase recovery | `owner`, `ticket_type_id`, `idempotency_key`, `order_id`, `status` | Scoped to the authenticated passenger. Retain the original key and intent on uncertain outcomes. Order ID is optional until known. Card input stays out of persistent recovery state and evidence. |
| Ticket | `ticket_id`, `ticket_type_id`, `issued_at`, `valid_until`, `renewal` | Wallet is passenger-owned. Time fields are absolute UTC instants. `valid_until` and `renewal` are optional for older ticket DTOs. Renewal belongs to monthly passes. |
| Renewal | `enabled`, `status`, `attempt`, `next_attempt_at`, `grace_ends_at`, `last_failure` | Status is active, grace or expired. Attempt is 0–4. Retry and grace instants can be null; failure is optional and is declined or unknown when present. Cancellation disables future renewal and by itself leaves the validity end unchanged. If an already in-flight renewal payment settles successfully, reflect the paid validity extension returned by the service and keep renewal disabled. |
| Live trip | `dated_trip_id`, `occupancy_level` | An optional level is low, medium, full or null. Unknown or absent means unavailable. Associate updates only with the matching dated trip; expose no staff counts or capacity. |
| Service time | `service_date`, `instant` | The published service date is a calendar value. Preserve it separately from the UTC instant. Display instants in Europe/Lisbon and distinguish repeated local times using their offsets. |

An uncertain purchase remains recoverable until an authoritative result. A cancellation is pending within the current session until confirmed; reconcile on ambiguous outcomes. Discard state updates from obsolete sessions. Occupancy changes from unavailable to known on a valid update for the same trip.

For legacy recovery records without a selected fare, interpret the intent as a single ride and keep its existing key. Set the fare before submitting a new intent and preserve it across retries and reloads. Keep cancellation in progress or unconfirmed until the current account receives an authoritative outcome. A failed wallet refresh leaves the previous confirmed details and the unresolved outcome visible.
