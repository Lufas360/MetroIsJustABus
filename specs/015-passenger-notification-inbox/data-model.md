# Consumer Data Model

| Entity | Fields | Rules |
| --- | --- | --- |
| Subscription | `id`, `target_kind`, `target_id` | Server-owned for the active passenger. Kind is line, stop or trip. The trip ID identifies a dated trip. One entry per passenger and target. |
| Notification | `id`, `title`, `body`, `created_at`, `read_at` | Merge by ID. Display message text as text. Null `read_at` means unread. An acknowledged read keeps its server timestamp across replay. |
| Recovery checkpoint | `owner`, `cursor`, `items` | One snapshot scoped to the passenger. The cursor is opaque, exclusive and advances only on a fully applied non-empty HTTP page. Retain the cursor on an empty page. |
| Catalog selection | `kind`, `line`, `date`, `target` | The trip date is the Lisbon service date. A catalog change clears the pending target. Submit only a target from the current catalog. |

A connection moves from connecting to ready, recovering or unavailable. A live
frame can update visible items, while HTTP recovery alone advances the
checkpoint. A session transition aborts work and removes the private view.
A failed subscription or read mutation retains the last confirmed state.

### Subscription list state

Each passenger session has a subscription list state and an optional last
confirmed list. The request moves from loading to ready or failed. Only a
confirmed empty result shows the empty state. A refresh or failed retry
retains a previously confirmed list. A session transition discards both
state and data. A list request and a subscription mutation never run
concurrently in the same session.
