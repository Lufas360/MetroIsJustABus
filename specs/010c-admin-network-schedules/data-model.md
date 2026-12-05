# Consumer Data Model: Staff network and schedule editing

The [HTTP contract](contracts/backend.md) defines serialized producer records. The [search API](contracts/staff-search-proposal.md) defines summary and pagination DTOs. The design reads the existing schema.

- Resource has fixed kind/ID and current version. Draft uses complete editable fields. Variant owns ordered stop refs with directional positions plus shape; trip owns stop time rows keyed by variant position.
- Discovery state holds resource kind, text/filter draft, applied filters, current page and next cursor, plus request identity. Summaries contain the ID and service state plus kind-specific display context. Blank query browses the complete selected collection. Send the cursor only with its original filter set, clear it on mutation refresh, and ignore stale responses. Staff detail supplies authoritative editable values, service state and version. Replacement steps use independent transaction outcomes.

State is session-scoped, with access revoked on session loss and no retention in local storage. Map loading, empty, access, validation, conflict and availability states only where the relevant endpoint returns them. Preserve server-returned identifiers, time offsets and optional fields.
