# PR #118 contract mapping

The [006 HTTP API](../../006-ticket-purchase/contracts/http-api.md) remains
canonical. The checkout reads `GET /api/v1/ticket-types` and uses the
002 server-confirmed passenger session for order and ticket requests.

- `GET /api/v1/orders/{id}` uses the original intent key. A 404 allows
  `POST /api/v1/orders` with that same UUID in `Idempotency-Key` and the
  original single-ride purchase body.
- Treat pending and paid as unresolved, including a 202 purchase response.
  Treat an issued result or a failed order response, including 402, as terminal.
  Preserve the key when the result is uncertain.
- `GET /api/v1/tickets?limit=100` returns the authenticated passenger's
  newest tickets. Local page controls operate within that response.
- Use only the [006b demonstration scenarios](../../006b-payment-mock/contracts/test-cards.md)
  when validating the payment flow.
