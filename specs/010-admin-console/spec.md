# Admin console: first implemented slice

Owner: Luís. Authorized local implementation, 2026-11-11. Requirements FR-40,
FR-43 and account sign-in from FR-42. Uses the merged 002 HTTP/access contracts.
No new backend contract or approval on another owner's behalf is introduced.

## Delivered behavior

- Operators/admins sign in against core-api and verify `/auth/me`; passenger accounts
  cannot enter the console. Server authorization remains authoritative on every request.
- Admins list/register bus and validator devices, issue a key, revoke it and disable a
  device. Issue results show the full key only until explicitly hidden/unmounted/logout;
  list responses show hints. Tokens, passwords and full keys are not persisted by the app.
- A freshly issued key remains visible during a list refresh; another issue is blocked
  until the administrator acknowledges it. Mutations have no automatic network retry.
  Unknown outcomes instruct the user to refresh before repeating an action.
- Operators/admins may view the existing fleet map. This reuses the public map; it does
  not claim exact occupancy, delay, validation statistics or audit history.
- Times display in Europe/Lisbon, including summer midnight and repeated DST hours.

## Validation

API-client tests cover role verification, auth headers and credential scope, registration
shape, 204 revoke/disable responses, no automatic mutation retry, error/recovery messages
and Lisbon time boundaries. Run web lint/typecheck/tests/build; verify login, device
creation, one-time key display, revoke/disable, operator/passenger restrictions and narrow
layout against the real local stack before declaring this slice checked.

## Remaining areas

Network/schedule/disruption editing, ticket lookup/prices/void, occupancy/statistics,
audit history and validator camera workflows require the corresponding reviewed and
implemented APIs (001/005/006/007/012/013). Those areas are not replaced with fake success
screens. Full 010 Spec/Plan/Built/Dev gates remain open pending complete scope and review.
