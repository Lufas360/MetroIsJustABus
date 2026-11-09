# Payment Mock Test Cards

These are deterministic mock inputs only. They are never sent to a payment network.

| Card number | Outcome |
| --- | --- |
| `4242424242424242` | Record and return approval immediately |
| `4000000000000002` | Record and return decline with `card_declined` |
| `4000000000000119` | Reserve the request key, never respond, and never create a charge; same-body retries also time out |
| `4000000000003063` | Record approval, then delay the first response by five seconds; lookup and same-key retries return the stored result immediately |
| `4000000000009995` | Record approval, then never respond to the first request; lookup and same-key retries return the stored result immediately |

Any other card number returns `422 invalid_request` and creates no request reservation or charge. Amount must be positive and currency must be `EUR`; invalid values also return `422 invalid_request`.

For all accepted requests, reusing a key with a different request body returns `409 idempotency_conflict`, including keys reserved by the timeout card.