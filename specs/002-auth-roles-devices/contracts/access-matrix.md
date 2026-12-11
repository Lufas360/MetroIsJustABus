# Access matrix v1 (AUTH-008, FR-43)

Initial rules for every route that exists in the scaffold today (`services/core-api/src/routes.rs`,
the notifications service and the gateway), plus the routes this feature adds. This is the
mechanism's first table. Each later feature confirms or tightens the rules for the routes it
implements in its own plan; widening a rule needs review from the contract owners.

`P` public, `A` any signed-in account, `Pa` passenger, `Op` operator or admin, `Ad` admin
only, `Dv(bus)` / `Dv(validator)` device of that type, `Svc` internal service token.
Staff = operator or admin; admin includes everything operator may do.

## core-api, added by this feature

| Method and path | Access | Notes |
| --- | --- | --- |
| `POST /api/v1/auth/register` | P | creates a passenger only; a `role` field in the body is ignored |
| `POST /api/v1/auth/login` | P | rate-limited, uniform failure |
| `GET /api/v1/auth/me` | A | id, email, role |
| `POST /api/v1/auth/password` | A | change own password; needs the current one |
| `GET /api/v1/admin/staff` | Ad | list staff accounts |
| `POST /api/v1/admin/staff` | Ad | create operator or admin with initial password |
| `POST /api/v1/admin/staff/{id}/disable` | Ad | refused for the last active admin |
| `POST /api/v1/admin/staff/{id}/password` | Ad | set a new password for a staff account |
| `GET /api/v1/admin/devices` | Ad | devices with their keys' hints and states |
| `POST /api/v1/admin/devices` | Ad | register a bus or validator |
| `POST /api/v1/admin/devices/{id}/disable` | Ad | |
| `POST /api/v1/admin/devices/{id}/keys` | Ad | issues a key, returned once |
| `POST /api/v1/admin/device-keys/{key_id}/revoke` | Ad | |
| `POST /internal/v1/device-keys/verify` | Svc | not proxied by nginx |
| `GET /healthz`, `GET /readyz` | P | liveness and readiness only |

## core-api, existing scaffold routes (still `501` until their feature)

| Route | Access | Feature |
| --- | --- | --- |
| `GET /api/v1/lines`, `/lines/{id}`, `/stops`, `/stops/{id}`, `/trips`, `/trips/{id}`, `/network/sources`, `/disruptions`, `/vehicles`, `/ticket-types` | P | 001, 004, 005, 006 |
| `GET /api/v1/trips/{id}/occupancy` | P | 012 (coarse label only) |
| `POST /api/v1/orders`, `GET /api/v1/orders/{id}`, `GET /api/v1/tickets`, `GET /api/v1/tickets/{id}/qr` | Pa | 006; own tickets only (AUTH-009) |
| `GET /api/v1/tickets/{id}/validations` | Pa | 007 (FR-46, QRV-018); new row, needs the matrix owners' review; own tickets only, anything else is `404` (AUTH-009) |
| `DELETE /api/v1/tickets/{id}/renewal` | Pa | 011, implemented by 011 (FR-22, PAS-008); own tickets only, anything else is `404` (AUTH-009) |
| `POST /api/v1/validations` | Dv(validator) | 007 |
| `GET /api/v1/admin/lines` | Op | 010c staff search (FR-36, FR-43) |
| `GET /api/v1/admin/stops` | Op | 010c staff search (FR-36, FR-43) |
| `GET /api/v1/admin/variants` | Op | 010c staff search (FR-36, FR-43) |
| `GET /api/v1/admin/timetables` | Op | 010c staff search (FR-36, FR-43) |
| `GET /api/v1/admin/trips` | Op | 010c staff search (FR-36, FR-43) |
| `POST /api/v1/admin/lines` | Op | 001 / 010, implemented by 005 (FR-36, NED-001) |
| `GET`, `POST /api/v1/admin/disruptions` | Op | 005 (FR-37) |
| `POST /api/v1/admin/ticket-types` | Op | 006 / 010, implemented by 010f (FR-38) |
| `GET /api/v1/admin/validations` | Op | 007 (FR-39) |
| `GET /api/v1/admin/validations/stats` | Op | 007 (FR-39); added by 007, needs the matrix owners' review |
| `GET /api/v1/admin/occupancy` | Op | 012 (FR-29 exact view) |
| `GET /api/v1/admin/audit` | Ad | 013 (FR-46) |

## core-api, new routes of 004

Miguel approved the two trip rows on #65 (2026-11-14) and the `GET /api/v1/live` row on #65
(2026-11-16) (`specs/004-live-tracking-delays/contracts/http-api.md`, LIV-012).

| Route | Access | Feature |
| --- | --- | --- |
| `GET /api/v1/live` | P (approved by Miguel, #65, 2026-11-16) | 004 (FR-15, Server-Sent Events) |
| `GET /api/v1/live/trips` | P (approved by Miguel, #65, 2026-11-14) | 004 (FR-15, LIV-013) |
| `GET /api/v1/live/trips/{dated_trip_id}` | P (approved by Miguel, #65, 2026-11-14) | 004 (FR-15, LIV-013) |

## core-api, new routes of 005

Proposed in `specs/005-disruptions/contracts/http-api.md` (DIS-022) and
`specs/005-disruptions/contracts/network-editing.md`; not yet reviewed by Miguel (005 task T001).
`POST /api/v1/admin/schedules`, a scaffold row of the table above, is removed: the trip and
timetable routes below replace it (005 research R13).

| Route | Access | Feature |
| --- | --- | --- |
| `GET /api/v1/admin/disruptions/{id}` | Op (proposed) | 005 (FR-37, DIS-021) |
| `PUT /api/v1/admin/disruptions/{id}` | Op (proposed) | 005 (FR-37, DIS-009) |
| `POST /api/v1/admin/disruptions/{id}/close` | Op (proposed) | 005 (FR-37, DIS-009) |
| `POST /api/v1/admin/disruptions/{id}/dismiss` | Op (proposed) | 005 (FR-37, DIS-009) |
| `POST /api/v1/admin/stops` | Op (proposed) | 005 (FR-36, NED-001) |
| `POST /api/v1/admin/variants` | Op (proposed) | 005 (FR-36, NED-001) |
| `POST /api/v1/admin/timetables` | Op (proposed) | 005 (FR-36, NED-001) |
| `POST /api/v1/admin/trips` | Op (proposed) | 005 (FR-36, NED-001) |
| `GET /api/v1/admin/lines/{id}` | Op (proposed) | 005 (FR-36) |
| `PUT /api/v1/admin/lines/{id}` | Op (proposed) | 005 (FR-36, FR-44, NED-005) |
| `POST /api/v1/admin/lines/{id}/retire` | Op (proposed) | 005 (FR-36, NED-002, NED-004) |
| `GET /api/v1/admin/stops/{id}` | Op (proposed) | 005 (FR-36) |
| `PUT /api/v1/admin/stops/{id}` | Op (proposed) | 005 (FR-36, FR-44, NED-005) |
| `POST /api/v1/admin/stops/{id}/retire` | Op (proposed) | 005 (FR-36, NED-002, NED-004) |
| `GET /api/v1/admin/variants/{id}` | Op (proposed) | 005 (FR-36) |
| `PUT /api/v1/admin/variants/{id}` | Op (proposed) | 005 (FR-36, FR-44, NED-005) |
| `POST /api/v1/admin/variants/{id}/retire` | Op (proposed) | 005 (FR-36, NED-002, NED-004) |
| `GET /api/v1/admin/timetables/{id}` | Op (proposed) | 005 (FR-36) |
| `PUT /api/v1/admin/timetables/{id}` | Op (proposed) | 005 (FR-36, FR-44, NED-005) |
| `POST /api/v1/admin/timetables/{id}/retire` | Op (proposed) | 005 (FR-36, NED-002, NED-004) |
| `GET /api/v1/admin/trips/{id}` | Op (proposed) | 005 (FR-36) |
| `PUT /api/v1/admin/trips/{id}` | Op (proposed) | 005 (FR-36, FR-44, NED-005) |
| `POST /api/v1/admin/trips/{id}/retire` | Op (proposed) | 005 (FR-36, NED-002, NED-004) |

## core-api, new routes of 010f

Proposed in `specs/010f-admin-tickets/contracts/http-api.md`, with the access the scaffold
`POST /api/v1/admin/ticket-types` already had. Approved by the one approving review of its PR (H4).

| Route | Access | Feature |
| --- | --- | --- |
| `GET /api/v1/admin/ticket-types` | Op (proposed) | 010f (FR-38) |
| `PUT /api/v1/admin/ticket-types/{id}` | Op (proposed) | 010f (FR-38) |
| `POST /api/v1/admin/tickets/search` | Op (proposed) | 010f (FR-38) |
| `POST /api/v1/admin/tickets/{id}/void` | Op (proposed) | 010f (FR-38) |

## core-api, new routes of 012

Specified in `specs/012-occupancy/contracts/http-api.md` (OCC-019). They are approved with the
012 Plan gate's one approving review (team plan H4, #88); Miguel, the owner of this matrix, is asked
to check them (012 task T001), and his own approval is not required. Until each route is
implemented it answers `501` naming its requirement.

| Route | Access | Feature |
| --- | --- | --- |
| `GET /api/v1/admin/occupancy/trips/{dated_trip_id}` | Op | 012 (FR-29, OCC-011: per-trip history, active or ended) |
| `GET /api/v1/admin/devices/{id}/capacity` | Ad | 012 (FR-47, OCC-012) |
| `PUT /api/v1/admin/devices/{id}/capacity` | Ad | 012 (FR-47, OCC-013, ASM-03) |
| `GET /api/v1/admin/occupancy/report` | Op | 012 (FR-31, OCC-018; stretch) |

## Other services

| Service and route | Access | Verified how |
| --- | --- | --- |
| `GET`, `POST /api/v1/subscriptions`; `DELETE /api/v1/subscriptions/{id}` | Pa; a passenger reaches only their own | session signature and expiry |
| `GET /api/v1/notifications`; `POST /api/v1/notifications/{id}/read`; `GET /api/v1/notifications/stream` | Pa; a passenger reaches only their own | session signature and expiry |
| notifications: `GET /healthz`, `GET /readyz` | P | none |
| telemetry-gateway: telemetry ingest | Dv(bus) | `POST /internal/v1/device-keys/verify`, 120 s cache, `device_id` equals `vehicle_id` |
| payment-mock: charge endpoint | not an end-user route | `core-api` is the intended caller; Compose's shared network does not enforce caller identity |
| bus-simulator: `GET /api/v1/vehicles`, `POST /api/v1/vehicles/{id}/faults` | Svc | 003/Luís: `X-Service-Token`, no nginx route; shared-auth review pending |

## Rules the table encodes

1. Missing or invalid credential: `401 unauthenticated`. Valid credential, wrong role or
   device type: `403 forbidden`.
2. A route not in the table is not served.
3. A device key used on a non-device route, or a bearer token used on a device-only route:
   `403 forbidden` (the credential is valid, the caller kind is not).
4. "Own data only" (AUTH-009) is enforced by each feature using the verified account id,
   never an id from the request body or path alone.
