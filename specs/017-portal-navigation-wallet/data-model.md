# Consumer Data Model

| Entity | Fields | Constraints |
| --- | --- | --- |
| Purchase outcome | ticket_id, state | A ticket link requires the producer-confirmed issued state and its ticket identifier. An uncertain purchase retains its existing account-scoped recovery intent. |
| Wallet selection | ticket_id | An optional route parameter. Resolve it before client pagination within the authenticated passenger's 100 most recently issued tickets, as returned by the producer. Older, missing and foreign selections share the «Bilhete indisponível» state. |
| Inbox notification | id, read_at | Read state is server-confirmed. Null read_at means unread. Views filter the existing owner-scoped collection. |
| Inbox view | filter | unread or all. Missing or unknown values default to unread. Returning from subscriptions restores the previous valid filter for that visit. |
| Subscription | id, target_kind, target_id | Retain producer ownership, target validation and duplicate handling. |
| Validator access | device credential | Required to submit a validation from either `/admin/validator` or `/validator`. Staff authorization permits access to the operations page. |

On account change or logout, invalidate pending responses and clear private view data. A failed mark-read keeps the item unread until confirmation. A successful operation changes the projection without deleting persisted history.
