# Quickstart: validating ticket purchase

Validation guide, not an implementation. Results go in `docs/evidence/ai-log.csv` as real
output; anything not run is recorded as unverified. Contracts:
[http-api.md](contracts/http-api.md), [purchase-flow.md](contracts/purchase-flow.md).

## Prerequisites

- Stack from the README: `docker compose up --build -d --wait` (core-api, payment-mock,
  postgres, nats). `SEED_DEV_IDENTITIES=true` gives the seeded passenger in the README.
- Passenger token: `POST /api/v1/auth/login` with the seeded passenger.
- Test cards from `contracts::payment` (006b): approved `4242424242424242`, declined
  `4000000000000002`, timeout `4000000000000119`, slow `4000000000003063`, response-lost
  `4000000000009995`.
- `PAYMENT_TIMEOUT_MS=4000`, `PENDING_STUCK_SECS=120`; use `PENDING_STUCK_SECS=5` and
  `RECONCILE_INTERVAL_SECS=2` in the Compose scenario to keep it short.

## Scenarios

| # | Scenario | Expected | Req |
| --- | --- | --- | --- |
| 1 | Buy with the approved card | `201`, state `issued`, amount 150 EUR; `GET /tickets` lists one ticket | FR-03, 18, 19 |
| 2 | Same request and key again | `200`, same order and ticket id; provider shows one charge; one ticket | FR-19 |
| 3 | Declined card, then same key again | `402` `card_declined` both times; no ticket; new key with the approved card then succeeds | FR-19, Q1 |
| 4 | Same key, different card, including one that shares the last 4 digits (a different ticket type only in the database tests, which insert a second type; v1 seeds just `single-ride`) | `409 idempotency_conflict`; order unchanged | FR-19 |
| 5 | Another passenger sends the first passenger's key; reads `GET /orders/{id}` | `409`; `404`; first passenger's data unchanged | FR-43, AUTH-009 |
| 6 | 20 identical requests in parallel (approved card) | exactly one order, one charge, one ticket; losers get `200`/`202` | FR-19 |
| 7 | Timeout card | `202` after about 4 s, state `pending`; replay is `202` again; after the stuck age the reconciler sets `failed(payment_not_recorded)`; zero charges | FR-19, 21 |
| 8 | Response-lost card | first call `202`; replay or the reconciler gets the recorded approval; exactly one ticket | FR-19, 21 |
| 9 | Slow card (5 s) | `202`, then `issued` via lookup or replay; one charge | FR-19, 21 |
| 10 | Kill core-api right after the charge (test seam or `docker kill` during the slow card), restart | order ends `issued` with one ticket; no second charge | FR-21 |
| 11 | Stop NATS, buy, restart NATS | purchase succeeds while NATS is down; the one event is published afterwards | NFR-09, 10 |
| 12 | Stop payment-mock, buy, restart it | `202` while down; the order is not issued on an unconfirmed payment; after the restart a same-key retry is issued once | NFR-10 |
| 13 | No token, operator token, device key | `401`, `403`, `403`; no order | FR-43 |
| 14 | Missing, malformed key; client-sent price field; unknown ticket type | `422 invalid_request`; no order | TP-015 |
| 15 | Search core-api logs and the `orders` table for the test card numbers | none found | TP-015 |
| 16 | Response-lost card, then stop and start payment-mock before the lookup | never `failed` while the provider is down; after the restart the same approved charge is found and the order ends `issued` with one ticket, one charge and one event | FR-19, 21, NFR-10 |

## Automated coverage map

- Unit and contract tests in `crates/contracts`: DTO round trips, error values.
- `services/core-api` database tests with a fake provider (`#[sqlx::test]`): scenarios 1 to 9
  and 13 to 15 (crash cases by seeding `pending` and `paid` rows and running `reconcile_once`),
  the state-machine guard, the unique ticket per order, outbox rollback, and the 2 instance
  reconciler race. The access-table test gains the new row.
- Compose scenario `scripts/purchase_e2e.py` with the real `payment-mock` for 1, 2, 3, 4, 7, 8,
  11, 12 and 16; scenario 10 may be recorded by hand. Scenario 11 is the only check that the
  outbox publishes after a NATS outage (the `cargo` tests have no NATS).

## Not claimed

- 95% of purchases within 3 s: `not measured` until feature 015 or a recorded run.
- Durable reconciliation across a `payment-mock` restart in CI: `scripts/purchase_e2e.py` (scenario 16) is not run by the workflow, so it is a local result until it is added there.
- CI, deployed environment, production readiness: only from real runs recorded as evidence.
