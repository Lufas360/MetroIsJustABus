# PR #118 remediation decisions

| Decision | Rationale | Alternatives considered |
|---|---|---|
| Integrate the scoped purchase and wallet commit on current develop. | #117 is merged. The old #118 ancestry shows unrelated changes and conflicts. | Keeping the old base would leave the PR blocked. |
| Require the pending intent to be stored before submitting an order. | Recovery needs the original key after reload. Report a recoverable error if storage fails. | Memory-only recovery would lose the key across reload. |
| Keep the existing order lookup and retry protocol. | The 006 contract allows status polling and same-key replay. Cover both a missing order and one already recorded by the producer. | Generating a fresh key could start a second purchase. |
| Accept local pagination of the latest 100 results for this increment and document the limit. | The 006 API exposes a bounded limit and no cursor. Earlier review also notes this restriction. | Server pagination needs a separate contract change. |

Sources: [PR #118](https://github.com/Lufas360/MetroIsJustABus/pull/118),
[006 API](../006-ticket-purchase/contracts/http-api.md) and
[006b test cards](../006b-payment-mock/contracts/test-cards.md).
