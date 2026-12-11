# Data model

No schema changes. The implementation uses existing public and passenger API entities and creates only synthetic test fixtures.

| Entity | Fields and relationship | Acceptance rules |
| --- | --- | --- |
| Journey occurrence | Planned ID, dated ID, line, ordered stop calls and Lisbon timestamps | Match scope and period before rendering. Keep schedule available during stale/failed response and clear notices on confirmed empty response. |
| Passenger session and ticket selection | Account identity, ticket ID, purchase idempotency key and selected route | Keep requests and state account-scoped and ticket-scoped. Discard old responses on switch. Retry one purchase under the original key. |
| Validation page | Rows, opaque next cursor, outcome, bus and Lisbon timestamp | Preserve order, offset and loaded rows on later failure, de-duplicate by ID and hide foreign records. |
| Subscription and inbox entry | Target type/ID, notification ID, read timestamp | Preserve persisted read state and resume delivery after recovery without duplicate entries. |
| Acceptance evidence | Requirement, scenario, revision, dependency mode, observed result, human reviewer | Record exact conditions and distinguish passed, failed and unverified. Redact session data, tokens, QR secrets and credentials. |
