# Audit log read API v1 (AUD-007, 008, 009; FR-41, FR-46, FR-43)

One route, already reserved in the 002 access matrix and currently `501` naming FR-41. This
feature replaces the stub. Types go in `crates/contracts/src/audit.rs`.

## `GET /api/v1/admin/audit`

Access: `Ad` (administrator session only). Missing or invalid session: `401 unauthenticated`. An
operator, passenger or device: `403 forbidden`. Neither response says anything about the log
(AUD-008, 002 rule 1).

Query parameters, all optional, combinable:

| Name | Value | Rule |
| --- | --- | --- |
| `actor` | exact text | account uuid, device id or `email#...` fingerprint; at most 64 characters |
| `subject` | exact text | account uuid, device id or key uuid; at most 64 characters |
| `kind` | one kind name | must be a known kind, else `422` |
| `from` | RFC 3339 with offset | inclusive lower bound on `occurred_at` |
| `to` | RFC 3339 with offset | exclusive upper bound; must be later than `from`, else `422` |
| `limit` | integer 1 to 200 | default 50 |
| `cursor` | opaque text | the `next_cursor` of the previous page; a cursor that was not issued by the server is `422` |

An invalid filter is `422 invalid_request` and the message names the offending parameter, as the
006 list route does for `limit`. A parameter that is not in the table, or that is given twice, is
refused the same way: a typo must not look like an unfiltered answer. A `+` in an offset that
arrives as a space is read as the `+` it was. A filter that matches nothing is `200` with an empty `items`.

### `200 OK`

```json
{
  "items": [
    {
      "id": 1042,
      "occurred_at": "2026-11-12T09:31:07Z",
      "occurred_at_local": "2026-11-12T09:31:07+00:00",
      "kind": "account_disabled",
      "actor": { "kind": "account", "id": "6f0c1a52-27c1-4d5b-9a8e-0b6a0e7b5f11", "role": "admin", "label": "admin@metro.test" },
      "subject": { "kind": "account", "id": "b1f3c7de-0a52-4f6e-8d11-5c2e4a9b7701", "label": "operator@metro.test" },
      "before": { "disabled": false },
      "after": { "disabled": true },
      "address": "203.0.113.7"
    }
  ],
  "next_cursor": "MTA0MQ"
}
```

- Newest first. `next_cursor` is absent on the last page.
- `occurred_at` is UTC; `occurred_at_local` is the same instant to the second, with the
  Europe/Lisbon offset in force then, including across daylight saving changes (AUD-009, NFR-11).
- `actor.kind` is `account`, `device`, `email_fingerprint` or `system`; `role` appears for
  accounts. `label` is the email for staff accounts and the device name for devices; it is absent
  for passengers, fingerprints and `system`.
- `subject` is absent when the entry has none. Its `label` follows the same rule.
- `before`, `after` and `address` are absent when the entry has none. The address appears only on
  staff-made entries (AUD-015).
- Entries are returned exactly as stored. There is no route to create, change or delete one
  (AUD-005).

### Paging guarantee

For entries committed before a traversal starts, following `next_cursor` to the end returns each
exactly once, even while new entries are being added (research R5, with its stated caveat).

### Performance

With 100,000 stored entries the first page returns within 500 ms for 95% of requests (SC-002,
NFR-12). Measured by a test, not claimed from the design.

## Not in this contract

- No create, update or delete route.
- No search by typed email; copy the fingerprint from an entry.
- No export.
- No history routes for tickets, validations or notifications; their owners expose those
  (spec Story 4, clarification of 2026-11-12). 013 verifies their access classes in
  `tests/history_visibility.rs`.
- No change to the access matrix beyond confirming this row; the page itself is 010's task.
