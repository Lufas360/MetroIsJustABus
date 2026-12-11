# Consumer data model

| Entity | Fields | Constraints |
| --- | --- | --- |
| Journey occurrence | plannedTripId, datedTripId, lineId, calls | Retain service date identity across midnight. A call records its stop and arrival time, falling back to expected time when arrival is absent. |
| Disruption candidate | id, kind, scopes, starts_at, ends_at | Deduplicate by id. Match trip and line periods to the run and stop periods to the relevant call. A null end is open-ended. |
| Validation item | id, occurred_at_local, kind, outcome, reason, bus_id | Scope rows to the selected ticket and active session. Use the producer Lisbon timestamp with its offset. Reason is optional. |
| Validation page | items, next_cursor | Keep producer order and append unique rows. An absent cursor ends pagination. A failed next page leaves loaded rows visible for retry. |
| Disruption feed | automatic_may_be_out_of_date | A true flag identifies stale automatic processing. |
