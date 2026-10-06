# Initial requirements inventory

Source: `Automated_Software_Development_Project_Complete.v1.0.pdf`, version 1.0.
These are initial summaries to refine with stakeholders before October 27.
No domain requirements are implemented by the health scaffold.

| ID | Requirement | Brief pages | Proposed verification |
| --- | --- | --- | --- |
| FR-01 | Consult lines, ordered stops, schedules and planned trips | 7 | Passenger browsing acceptance test |
| FR-02 | Reflect delays, cancellations and diversions in passenger information | 7 | Disruption API/UI integration |
| FR-03 | Acquire tickets and consult account tickets | 7 | Purchase retries and account authorization |
| FR-04 | Determine ticket validity and record successful validations | 7 | Validity boundaries, duplicate/concurrent requests |
| FR-05 | Monitor trip occupancy and available capacity | 7 | Capacity invariants under concurrency |
| FR-06 | Manage accounts, subscriptions and notification preferences | 7 | Preference and authorization tests |
| FR-07 | Notify affected subscribers when relevant information changes | 7 | Cross-service event and delivery test |
| FR-08 | Let operational staff maintain network, schedule, ticket and disruption data | 7 | Operator permissions and change propagation |
| NFR-01 | Independent core/supporting components and passenger web application | 8 | Independent deployment and interface tests |
| NFR-02 | Synchronous and asynchronous communication with explicit contracts | 8-9 | API/event contract tests |
| NFR-03 | Handle timeouts, outages, retries, duplicates and cross-component consistency | 8-9 | Crash/recovery, idempotency and isolation tests |
| NFR-04 | Unit, integration, end-to-end, static analysis and failure tests | 9 | Pipeline evidence |
| NFR-05 | Versioned artifacts, gates and deployment traceability | 9 | SHA -> artifact -> deployed version |
| NFR-06 | Separate dev/prod environments; self-hosted runner in development | 9 | Infrastructure review and live deployment |
| NFR-07 | Reproducible containers/configuration, secrets, persistence, monitoring and recovery | 10 | Reprovisioning and rollback exercise |
| PROC-01 | AI throughout SDLC, independently validated with human intervention evidence | 1-6, 10 | Evidence log linked to tasks and reviews |

## Questions requiring explicit decisions

- Are ticket prices/types given elsewhere? Which expiry boundaries, timezone,
  journey counts, refunds, and transfer rules apply?
- Does acquisition involve real payment, simulated payment, or no payment provider?
- What constitutes occupancy: boarding, validated tickets, alighting, or another
  signal? How does occupancy decrease? Is capacity advisory or enforced?
- Which changes trigger notifications, through which channels, and with what
  delivery latency/history expectations?
- How are passengers/operators authenticated and authorized?
- How are overlapping disruptions prioritized and historical schedule versions kept?
- Which latency/availability/load targets should tests enforce?
- Does polling a durable event outbox satisfy the expected asynchronous boundary?
- Which hosting resources, budgets, and runner facilities are available to the team?

Record each answer with its source, date, owner, and affected requirement IDs.
