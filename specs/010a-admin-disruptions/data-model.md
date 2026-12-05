# Consumer Data Model: Staff disruption console

The [HTTP contract](contracts/backend.md) defines serialized producer records.

- List state owns applied filters, page cursor and processing status. Detail owns server ID/version and history. Separate the operator's draft from authoritative detail.
- Track create attempt as account UUID, client UUID and frozen input bytes. Release it after confirmed success or explicit reconciliation. Treat unknown outcomes separately from input errors. Scope records use planned IDs; retain original scopes even when absent from candidate lists.

State is session-scoped, with access revoked on session loss and no retention in local storage. Map loading, empty, access, validation, conflict and availability states only where the relevant endpoint returns them. Preserve server-returned identifiers, time offsets and optional fields.
