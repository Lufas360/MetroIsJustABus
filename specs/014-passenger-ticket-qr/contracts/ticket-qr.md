# Passenger QR Consumer Contract

The [007 validation API](https://github.com/Lufas360/MetroIsJustABus/blob/develop/specs/007-qr-validation/contracts/validation-api.md)
is authoritative. This mapping adds no server endpoints or status codes.

| Producer outcome | Passenger web behavior |
| --- | --- |
| `GET /api/v1/tickets/{id}/qr` with the active passenger session. `200` with `ticket_id`, `token`, `issued_at` and `Cache-Control: no-store`. | Validate the expected shape and matching ticket ID. Encode the opaque token unchanged (007 maximum 256 bytes). Present ticket identity and a scannable QR. |
| `401` | Clear the code and use the existing sign-in flow. |
| `403` or privacy-preserving `404` | Clear the code and show generic unavailable/access feedback. Preserve the producer's distinction internally without disclosing whether another passenger owns the ticket. |
| `503`, timeout, transport failure, or invalid success body | Clear the code and offer accessible retry for the current selection. |
| Explicit presentation-ineligible result in an agreed future producer contract | Explain that presentation is unavailable and show no QR. The current GET has no separate outcome for a voided ticket. |

Use an authenticated, non-cached read. Keep credentials out of persistent
storage, diagnostic output and URLs. Closing or switching selection/session
invalidates pending results before they can render. The validator owns all
ticket mutations and scan outcomes. Validate the 200 shape and ownership in
producer and consumer tests and confirm a phone-screen scan with 007.
