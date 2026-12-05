# Existing HTTP v1 audit contract

Sources: [013 HTTP contract](../../013-audit-and-history/contracts/audit-api.md), [#68](https://github.com/Lufas360/MetroIsJustABus/pull/68), [access table](../../../services/core-api/src/access.rs), [query and serialization](../../../services/core-api/src/audit.rs), [DTOs](../../../crates/contracts/src/audit.rs), [event kinds](../../../crates/contracts/src/auth.rs). The live route registration at the planning base replaces the historical `501`.

`GET /api/v1/admin/audit` requires an administrator bearer session. Operator, passenger and device credentials get `403 forbidden`; invalid or absent session gets `401 unauthenticated`. There is no browser audit write or event subscription.

| Parameter | Semantics |
| --- | --- |
| `actor`, `subject` | Exact stored identifier, 1–64 bytes in the handler. UUID, device ID, fingerprint as appropriate for actor, or domain record ID for subject. No email text search or substring matching. |
| `kind` | One serialized `SecurityEventKind` from the merged enum. Include 005's four `disruption_*` and three `network_item_*` kinds as well as 013's security kinds. |
| `from`, `to` | RFC 3339 with offset. Inclusive lower and exclusive upper bound. When both present, `to` must be later. |
| `limit`, `cursor` | 1–200, default 50. Forward only with the opaque server cursor from the preceding response under the same applied filters. |

Response is `{items, next_cursor?}`, descending by numeric audit ID. End of list omits the cursor. An item has `id, occurred_at, occurred_at_local, kind, actor, subject?, before?, after?, address?`; actor has `kind, id?, role?, label?`; subject has `kind, id, label?`. Use the server-local timestamp with its Europe/Lisbon offset visible, even during the repeated DST hour. Render only returned values as text. Optional fields may be absent. Use opaque returned cursors and preserve order. The handler validates canonical cursor syntax, without signing it or checking that it was actually issued. The browser neither manufactures nor decodes cursors. Reset paging on apply/clear/refresh. This is a keyset traversal, without a frozen snapshot guarantee for late commits.

- Use actor kinds account, device, email_fingerprint and system. Staff email and device name labels can be joined at read time. Account role is the stored event-time role. Passenger identities have account IDs where returned and no email label. Fingerprints are returned as `email#…` for attempted sign-ins and cannot be expanded in this UI. Staff-only addresses are optional. No secrets or raw attempted emails should appear in fixtures, UI telemetry, query URLs in browser history, or evidence screenshots. Keep filters and results in memory and clear on loss of access. Preserve server privacy rules and avoid enrichment.
- Subject kinds include account, device, device_key and, after #93, disruption and the five network resource kinds. Disruptions carry permitted before/after fields. Network entries carry summaries including the edit reference, without a registered route to fetch full historical values. Show the data actually returned. FR-41 transactional persistence and FR-46 operator/passenger history stay with their owning features.
- Unknown/duplicate parameters, invalid kind/date/limit/cursor, and inverted dates receive `422 invalid_request`. Keep visible validation and retain filter draft. Never turn rejected filters into an unfiltered query. An empty successful result is `200` with empty items. SQL store failure returns `503 database_unavailable`; stored row decode failure returns `500`. Provide explicit read retry for the same query/cursor and ignore late responses after a filter change, route exit, or session loss. Clear restricted results immediately on `401` or `403`.

## Shared client integration

The shared #59 shell guards administrator access to the direct audit route before the module fetches data. Consume the [focused #59 forward-port](../handoff.md) transport seam for bearer requests, expiry and structured errors. Contract projections and permissions remain the responsibility of the core API.
