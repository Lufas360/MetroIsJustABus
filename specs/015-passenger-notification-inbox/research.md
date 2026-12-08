# Research Decisions

## Recovery ordering and live delivery

**Decision.** Treat the 008 stream-ready barrier and immediate merge of live
notification payloads as the default. The current consumer opens the stream
and makes an eager HTTP pass, then treats ready and notification frames as
wake-ups for another serialized HTTP replay. Align before acceptance or obtain
documented 008 owner agreement on the behavior with equivalent failure tests.

**Rationale.** The contract establishes listener registration before catch-up
and specifies live merging. A happy-path delivery and one reconnect run
cannot prove behavior at the registration boundary or during an HTTP outage.

**Alternatives considered.** Using only SSE frame IDs as checkpoints can skip
persisted messages. Polling alone gives recovery but drops live immediacy.

## Readiness and retry limits

**Decision.** Use the 008 contract's 30-second reconciliation cadence for
HTTP fallback and its first tick as the client deadline for missing
`: ready`. Preserve the existing 009c 10-second HTTP request timeout and
5-second stream reconnect delay. See [the consumer policy](contracts/inbox.md).

**Rationale.** The contract defines reconciliation frequency but gives no
ready timeout. The first existing tick prevents indefinite waiting without
creating a separate timing requirement. The healthy demo criterion measures
delivery in the healthy path and remains independent.

**Alternatives considered.** Waiting indefinitely can suppress recovery.
Immediate HTTP retry loops would add traffic during outages. Applying the
healthy delivery target to stream failures would conflate two conditions.

## Recovery checkpoint and accounts

**Decision.** Store account identity, consumed HTTP cursor and materialized
items together in session storage. Use in-memory recovery when storage fails.
Clear the snapshot at session loss. If a valid session receives
`400 invalid_cursor`, discard that checkpoint and recover from the start with
a bounded retry. Verify this explicitly on the review revision.

**Rationale.** A cursor is exclusive and account-bound. Persisting a cursor
without corresponding items can hide prior notifications after reload.

**Alternatives considered.** Browser-wide storage extends private-data
retention. A server checkpoint changes the service contract. Full replay on
every refresh stays available as the fallback.

## Integration evidence

**Decision.** Reuse the observed evidence on `03ce78c` and repeat acceptance
after recovery changes. The previous run passed 230 web tests and full Compose
smoke. Chrome covered all three target kinds, real disruption delivery, three
missed notifications recovered once, read persistence and cancellation.
Exercise duplicate creation, expiry, account switch and a trailing dropped
frame on the review revision, then obtain independent review.

Sources: [008 contract](../008-notifications-inbox/contracts/http-api.md),
[project requirements](../../docs/requirements.md) and
[evidence log](../../docs/evidence/ai-log.csv).

## Dated trip routing

**Decision accepted for T004.** Preserve date-specific subscriptions as
specified by 009c. Agree an additive, optional dated trip scope identity
across 005 and 008 before implementing or accepting trip delivery. Retain the
existing planned trip scope and its legacy matching. Publish a dated identity
only when the producer knows the affected instance. A planned-only disruption
must not be claimed as a date-specific match without an agreed policy.

**Rationale.** The current UI submits `dated_trip_id`. The 005 event scope
carries the planned trip ID and 008 compares target identifiers exactly.
Creating and cancelling a dated subscription is verified. Trip-specific
delivery against that producer was not demonstrated.

**Alternatives considered.** Using the date only to find a planned trip
would change what passengers subscribe to. Making the producer replace its
existing trip identity would break consumers that expect planned IDs.
The requester authorized implementation before review on 2026-12-08. The
proposed policy keeps planned-only matching and does not infer a date. At least
one owner was required. Ivo (008) confirmed T004 on 2026-12-08 in PR #150.

Sources: [005 event contract](../005-disruptions/contracts/events.md) and
[008 event contract](../008-notifications-inbox/contracts/events.md).

## Subscription sequencing and repair (C1, U2)

**Decision.** Serialize subscription list requests with subscription mutations
for each session. Keep listing and its retry independent of inbox replay.

**Rationale.** A delayed GET can return a snapshot taken before a successful
POST or DELETE. An operation guard and disabled controls make that ordering
unreachable, while cancellation and a session guard prevent stale responses
after a switch. A confirmed list remains useful during a failed refresh.

**Alternatives considered.** Merging a late GET with the current array can
resurrect a cancelled entry. Tracking per-entry mutation versions would add
state for an ordering that can be prevented at the request boundary.

## Confirmed read state (U1)

**Decision.** Retain server-confirmed read state on failure and retry the same
item using the existing mark-read operation.

**Rationale.** The server owns the read timestamp and the operation is
idempotent. Explicitly exercising an unsuccessful request and a successful
retry verifies the interaction with replay.

**Alternatives considered.** Optimistic read updates require rollback and may
race with replay.
