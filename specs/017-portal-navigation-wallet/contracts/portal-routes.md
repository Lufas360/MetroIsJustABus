# Portal Route Contract

| Entry | Destination and behavior |
| --- | --- |
| /tickets | Existing passenger checkout. Link to /wallet and show an issued-ticket link after confirmation. |
| `/wallet` | Authorized passenger wallet. Request `GET /api/v1/tickets?limit=100` for the 100 most recently issued tickets. Show existing fare details and applicable actions, with a link back to checkout. |
| `/wallet/:ticketId` | Select the matching ticket within the same authorized response before paginating the rendered wallet. Older tickets outside the list, missing tickets and tickets from another account all show «Bilhete indisponível». |
| /notifications | Bell destination. Default to Por ler. Use filter=all for Todas and preserve the filter when returning from subscription management. |
| /notifications/subscriptions | Authorized passenger subscription list and form. Provide a return link to the validated inbox filter. |
| `/admin/validator` | The **Validador** entry for authorized staff. Keep the operations navigation available and require a valid device credential to submit a validation. |
| `/validator` | Direct entry for registered validator devices. Require the same valid device credential to submit a validation. |

Producer sources are the 002 access matrix and the existing 006 purchase, 007 validation, 008 notifications and 011 passes contracts on the implementation base. Wallet ownership, device authentication, subscription mutation and read confirmation remain server-enforced.
