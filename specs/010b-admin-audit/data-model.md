# Consumer Data Model: Administrator audit page

Draft. The [HTTP contract](contracts/backend.md) defines serialized producer records. No schema change.

- Page owns filter draft, applied filter values, cursor, results and request identity. Applied filter change drops cursor. Failed next-page read retains current valid page until retry succeeds.
- An audit entry has optional actor ID, role and label and optional subject, before, after and address. The response is the display authority. Track cursor by string and use the same applied filters for continuation.

State is session-scoped, with access revoked on session loss and no retention in local storage. Map loading, empty, access, validation, conflict and availability states only where the relevant endpoint returns them. Preserve server-returned identifiers, time offsets and optional fields.
