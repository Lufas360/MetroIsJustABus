# HTTP v1 staff network search

**Status**: Implemented under 010c owner authorization on 2026-12-05. Independent contract and implementation review pending. [Implementation handoff](../handoff.md). The five staff detail/mutation families precede this change. [Merged 001 public contract](../../001-network-and-schedules/contracts/http-api.md) · [Merged 005 staff contract](../../005-disruptions/contracts/network-editing.md) · [PR #93](https://github.com/Lufas360/MetroIsJustABus/pull/93) · [Route registry](../../../services/core-api/src/access.rs) · [002 access matrix](../../002-auth-roles-devices/contracts/access-matrix.md).

## Routes and access

Use `GET /api/v1/admin/{kind}` with five explicit route registrations for `lines`, `stops`, `variants`, `timetables` and `trips`. Access `Op` admits operator and administrator bearer sessions, matching 005 detail. Use the existing middleware so authorization precedes validation/data reads. Missing/invalid/expired session returns `401 unauthenticated`; valid passenger and device credentials return `403 forbidden` under 002 rules. Denials reveal no rows, counts or cursor data. Read-only and additive to HTTP v1, the collection GETs share the existing collection POST paths. No change to public filtering, staff writes, authorization semantics, audit event kinds or stored history.

## Query

| Parameter | Semantics |
| --- | --- |
| `q` | Optional trimmed literal case-insensitive substring, 1–100 Unicode characters after trimming. Search the fields below using bound values and literal wildcard characters. Omitting `q` browses the entire selected resource collection. Matching is accent-sensitive. |
| `status` | `all` (default), `in_service`, `retired`. Tests `in_service` on the listed record, independently of parent status. |
| `timetable_kind` | Optional `official` or `derived`, for timetables and trips only. Omitted includes both regardless of active public timetable configuration. |
| `day_type` | Optional `working_day`, `saturday` or `sunday_holiday`, for timetables and trips only. Omitted includes all. |
| `limit` | Integer 1–100. Default 50. |
| `cursor` | Opaque server return value. Omit for a new traversal. Carry forward only with the same resource kind and normalized filters. |

Filters combine with AND. Search fields within `q` combine with OR. Search has no service-date input and no dependence on the public schedule currently served.

| Collection | Search fields |
| --- | --- |
| Lines | Item ID, code, name |
| Stops | Item ID and name |
| Variants | Item ID, direction, associated line ID/code/name |
| Timetables | Item ID, associated line ID/code/name, day type and timetable kind |
| Trips | Planned trip ID, variant ID, timetable ID, associated line ID/code/name |

## Response and paging

`200 {"items":[...],"next_cursor":null}`, where `next_cursor` is a string if another page exists. Empty matches return the same envelope with an empty list. Each item contains `id, in_service, origin` with the same meanings as 005 and the following summary fields. The client uses `id` to open the existing staff detail before editing. Search never supplies editable values or version tokens.

| Collection | Additional fields |
| --- | --- |
| Lines | `code, name` |
| Stops | `name` |
| Variants | `line_id, line_code, line_name, direction` |
| Timetables | `line_id, line_code, line_name, day_type, timetable_kind, valid_from` |
| Trips | `timetable_id, variant_id, line_id, line_code, line_name, timetable_kind, day_type` |

- Query canonical stored tables once per page and join relationship labels for context. List current records from all five tables, including retained retired records, empty timetables, inactive timetable kinds, future validity, and trips outside any selected public date. Preserve each stored record as one distinct result. Join across current service state and use the schema's foreign-key guarantees. Search concerns current records, with history still owned by 005/013.
- Ascending immutable `id` ordered according to PostgreSQL `C` collation. Keyset after the last returned ID, with a `limit + 1` probe. The cursor carries a format version, last ID and a digest of the collection, trimmed text and normalized filters. Omitted status and explicit `all` are equivalent. The limit can change during traversal. Encoded cursors are capped at 1024 bytes and validated against the new request. Server checks role on every call. Cursor is a continuation hint and carries no privilege.
- Traversal covers every match exactly once for a fixed dataset and filter set. There is no cross-page snapshot under concurrent edits. New matches at or before the paging position, and records that change status/filter membership, may require a first-page refresh. Immutable ordering prevents repeated IDs in a forward traversal. Reset cursor when filters or kind change and after mutation refresh. Deduplicate as a UI guard, discard late reads, and offer retry of the same cursor on transient failure.
- `400 invalid_query` for invalid, repeated, unknown, inapplicable or overlong parameters, or malformed, unsupported or mismatched cursors. `503 network_not_loaded` before the first snapshot and `503 database_unavailable` for storage failure, distinct from a successful empty search. Reuse shared error envelope `{error,message}` and the existing 001 network readiness check in a read-only transaction. Return `Cache-Control: no-store` on these staff routes. Search creates no audit entry or domain event. Avoid storing search queries, results or bearer tokens in browser persistence or logs.
